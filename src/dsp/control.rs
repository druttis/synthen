//! Display metadata and conversion between editor units and DSP values.
mod template;
pub(super) use template::Template;

#[derive(Clone, Debug, PartialEq)]
pub struct Control {
    pub label: String,
    pub kind: ControlKind,
    pub(super) format: Option<DisplayFormat>,
    pub(super) storage: Option<Storage>,
    pub(super) template: Option<Template>,
    pub(super) cases: Vec<Case>,
    pub(super) base_default: Option<f32>,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Case {
    pub selector: String,
    pub value: u8,
    pub negated: bool,
    pub control: Control,
    pub default: f32,
    pub visible: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct DisplayFormat {
    pub factor: f32,
    pub decimals: usize,
    pub suffix: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ControlKind {
    Integer { min: i32, max: i32 },
    Float { min: f32, max: f32, log: bool },
    Choices(Vec<String>),
    Normalized { max: f32, bipolar: bool },
    Percent { min: i32, max: i32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Storage {
    I8,
    U8,
    I16,
    U16,
    F32,
}

use ControlKind::*;

impl Control {
    // An export-only operand. It has no editable label or display cases.
    pub(crate) fn table_offset() -> Self {
        Self {
            label: String::new(),
            kind: Integer { min: 0, max: 65535 },
            storage: Some(Storage::U16),
            format: None,
            template: None,
            cases: Vec::new(),
            base_default: None,
        }
    }

    pub fn base_default(&self) -> Option<f32> {
        self.base_default
    }

    /// Resolve editor presentation using this instance's selector.
    pub fn resolve(&self, lookup: impl Fn(&str) -> f32) -> Option<(&Control, f32, bool)> {
        let value = lookup(&self.cases.first()?.selector);
        self.cases
            .iter()
            .find(|case| (f32::from(case.value) == value) != case.negated)
            .map(|case| (&case.control, case.default, case.visible))
    }

    pub fn is_integer(&self) -> bool {
        matches!(self.kind, Integer { .. } | Choices(_))
    }

    /// Inclusive limits in DSP units, including the last representable step.
    pub fn range(&self) -> (f32, f32) {
        match &self.kind {
            Integer { min, max } => (*min as f32, *max as f32),
            Float { min, max, .. } => (*min, *max),
            Choices(items) => (0., items.len().saturating_sub(1) as f32),
            Normalized { bipolar, .. } => (if *bipolar { -1. } else { 0. }, 127. / 128.),
            Percent { min, max } => (*min as f32 / 100., *max as f32 / 100.),
        }
    }

    pub fn storage(&self) -> Result<Storage, String> {
        let (min, max) = self.range();
        if let Float { log, .. } = self.kind {
            if !min.is_finite() || !max.is_finite() || min >= max {
                Err("Expected increasing finite float limits".into())
            } else if log && min <= 0. {
                Err("Logarithmic controls require positive limits".into())
            } else {
                Ok(Storage::F32)
            }
        } else if min > max {
            Err("Reversed parameter range".into())
        } else if let Some(storage) = self.storage {
            let valid = match (&self.kind, storage) {
                (Percent { min, max }, Storage::I8) => *min >= -100 && *max <= 100,
                (Percent { min, max }, Storage::U8) => *min >= 0 && *max <= 100,
                (Integer { .. }, Storage::I8) => min >= -128. && max <= 127.,
                (Integer { .. } | Choices(_), Storage::U8) => min >= 0. && max <= 255.,
                (Integer { .. }, Storage::I16) => min >= -32768. && max <= 32767.,
                (Integer { .. }, Storage::U16) => min >= 0. && max <= 65535.,
                _ => false,
            };
            valid
                .then_some(storage)
                .ok_or_else(|| "Parameter range outside declared type".into())
        } else if min >= -128. && max <= 127. {
            Ok(Storage::I8)
        } else if min >= 0. && max <= 255. {
            Ok(Storage::U8)
        } else if min >= 0. && max <= 65535. {
            Ok(Storage::U16)
        } else {
            Err("Parameter range must fit i8, u8 or u16".into())
        }
    }

    /// Validate the declaration and convert its default from display units once.
    pub fn initial(&self, value: Option<f32>) -> Result<f32, String> {
        if self.label.trim().is_empty() {
            return Err("Missing parameter label".into());
        }
        self.storage()?;
        let (min, max) = match &self.kind {
            Choices(items) if items.is_empty() || items.iter().any(|s| s.trim().is_empty()) => {
                return Err("Expected non-empty choices".into());
            }
            Normalized { max, bipolar } => {
                if !max.is_finite() || *max <= 0. {
                    return Err("Expected positive finite scale".into());
                }
                (if *bipolar { -*max } else { 0. }, *max)
            }
            Percent { min, max } => (*min as f32, *max as f32),
            _ => self.range(),
        };
        let x = value.unwrap_or(if self.storage.is_some() || (min..=max).contains(&0.) {
            0.
        } else {
            min
        });
        if !(min..=max).contains(&x)
            || ((self.is_integer() || matches!(self.kind, Percent { .. })) && x.fract() != 0.)
        {
            return Err("Invalid parameter default".into());
        }
        Ok(self.quantize(match self.kind {
            Normalized { .. } => x / max,
            Percent { .. } => x / 100.,
            _ => x,
        }))
    }

    /// Runtime writes are already in DSP units.
    pub fn quantize(&self, x: f32) -> f32 {
        let (min, max) = self.range();
        if matches!(self.kind, Float { .. }) {
            return if x.is_nan() { min } else { x.clamp(min, max) };
        }
        let x = x.max(min).min(max);
        if matches!(self.kind, Percent { .. }) {
            // Compare against the Float32 midpoint itself. Multiplication by
            // 100 can move a representable half-step below the rounding line.
            let lo = (x.abs() * 100.).floor();
            let raw = if x.abs() >= (lo + 0.5) / 100. {
                lo + 1.
            } else {
                lo
            };
            return raw.copysign(x) as i32 as f32 / 100.;
        }
        let scale = if self.is_integer() { 1. } else { 128. };
        (x * scale).round() as i32 as f32 / scale
    }

    pub fn has_display_format(&self) -> bool {
        self.format.is_some() || self.template.is_some()
    }

    pub fn display(&self, x: f32) -> String {
        let x = self.quantize(x);
        let value = match &self.kind {
            Choices(items) => return items[x as usize].clone(),
            Normalized { max, .. } => x * max,
            Percent { .. } => (x * 100.).round(),
            _ => x,
        };
        if let Some(template) = &self.template {
            template.render(value, x)
        } else if let Some(format) = &self.format {
            let scaled = f64::from(value) * f64::from(format.factor);
            format!("{:.*}{}", format.decimals, scaled, format.suffix)
        } else {
            value.to_string()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn percent(min: i32, max: i32, storage: Storage) -> Control {
        Control {
            label: "Amount".into(),
            kind: Percent { min, max },
            format: None,
            storage: Some(storage),
            template: None,
            cases: Vec::new(),
            base_default: None,
        }
    }

    // SPEC.md §73.1 – Deklarationer i nodens DSP
    #[test]
    fn every_percent_step_round_trips_and_half_steps_round_away_from_zero() {
        let c = percent(-100, 100, Storage::I8);
        for raw in -100..=100 {
            let dsp = raw as f32 / 100.;
            assert_eq!(c.initial(Some(raw as f32)), Ok(dsp));
            assert_eq!(c.quantize(dsp), dsp);
            assert_eq!(c.display(dsp), raw.to_string());
        }
        for n in 0..100 {
            let half = (n as f32 + 0.5) / 100.;
            for sign in [-1., 1.] {
                assert_eq!(c.quantize(sign * half), sign * (n + 1) as f32 / 100.);
                assert_eq!(c.quantize(sign * half.next_down()), sign * n as f32 / 100.);
            }
        }
    }

    // SPEC.md §73.1 – Deklarationer i nodens DSP
    #[test]
    fn narrower_ranges_clamp_writes_without_rescaling() {
        let c = percent(1, 16, Storage::U8);
        assert_eq!(c.range(), (0.01, 0.16));
        assert_eq!(c.quantize(-1.), 0.01);
        assert_eq!(c.quantize(1.), 0.16);
        assert_eq!(c.initial(Some(4.)), Ok(0.04));
        assert!(c.initial(None).is_err());
        assert!(c.initial(Some(4.5)).is_err());
        assert!(percent(-1, 100, Storage::U8).storage().is_err());
        assert!(percent(-101, 100, Storage::I8).storage().is_err());
        assert!(percent(0, 101, Storage::I8).storage().is_err());
    }

    // SPEC.md §73.2 – Format
    #[test]
    fn templates_distinguish_raw_and_quantized_values() {
        let mut c = percent(-99, 99, Storage::I8);
        c.template =
            Some(Template::parse("Δ {raw} / {val:.2} / {val * 1000:.1} ms / {raw / 2}").unwrap());
        assert_eq!(c.display(-0.253), "Δ -25 / -0.25 / -250.0 ms / -12.5");
        assert_eq!(
            Template::parse("{val:.6}{raw:.0}")
                .unwrap()
                .render(3., 0.03),
            "0.0300003"
        );
    }

    // SPEC.md §73.2 – Format
    #[test]
    fn invalid_templates_are_rejected_before_rendering() {
        for s in [
            "",
            "text",
            "{}",
            "{foo}",
            "{val:.7}",
            "{raw:2}",
            "{raw",
            "{raw}}",
            "}{val}",
            "{{val}}",
            "{val+.5}",
            "{raw / -0}",
            "{val * NaN}",
            "{raw / 1e99}",
            "{raw *}",
            "{val / 2 * 4}",
            "{val *²}",
        ] {
            assert!(Template::parse(s).is_err(), "{s}");
        }
    }
}
