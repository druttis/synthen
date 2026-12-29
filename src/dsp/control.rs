//! Display metadata and conversion between editor units and DSP values.
#[derive(Clone, Debug, PartialEq)]
pub struct Control {
    pub label: String,
    pub kind: ControlKind,
    pub(super) format: Option<DisplayFormat>,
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
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Storage {
    I8,
    U8,
    U16,
    F32,
}

use ControlKind::*;

impl Control {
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
            _ => self.range(),
        };
        let x = value.unwrap_or(if (min..=max).contains(&0.) { 0. } else { min });
        if !(min..=max).contains(&x) || (self.is_integer() && x.fract() != 0.) {
            return Err("Invalid parameter default".into());
        }
        Ok(self.quantize(if matches!(self.kind, Normalized { .. }) {
            x / max
        } else {
            x
        }))
    }

    /// Runtime writes are already in DSP units.
    pub fn quantize(&self, x: f32) -> f32 {
        let (min, max) = self.range();
        if matches!(self.kind, Float { .. }) {
            return if x.is_nan() { min } else { x.clamp(min, max) };
        }
        let scale = if self.is_integer() { 1. } else { 128. };
        (x.max(min).min(max) * scale).round() as i32 as f32 / scale
    }

    pub fn has_display_format(&self) -> bool {
        self.format.is_some()
    }

    pub fn display(&self, x: f32) -> String {
        let x = self.quantize(x);
        let value = match &self.kind {
            Choices(items) => return items[x as usize].clone(),
            Normalized { max, .. } => x * max,
            _ => x,
        };
        if let Some(format) = &self.format {
            let scaled = f64::from(value) * f64::from(format.factor);
            format!("{:.*}{}", format.decimals, scaled, format.suffix)
        } else {
            value.to_string()
        }
    }
}
