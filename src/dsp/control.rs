//! Display metadata and conversion between editor units and DSP values.
#[derive(Clone, Debug, PartialEq)]
pub struct Control {
    pub label: String,
    pub kind: ControlKind,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ControlKind {
    Integer { min: i32, max: i32 },
    Choices(Vec<String>),
    Normalized { max: f32, bipolar: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Storage {
    I8,
    U16,
}

use ControlKind::*;

impl Control {
    pub fn is_integer(&self) -> bool {
        !matches!(self.kind, Normalized { .. })
    }

    /// Inclusive limits in DSP units, including the last representable step.
    pub fn range(&self) -> (f32, f32) {
        match &self.kind {
            Integer { min, max } => (*min as f32, *max as f32),
            Choices(items) => (0., items.len().saturating_sub(1) as f32),
            Normalized { bipolar, .. } => (if *bipolar { -1. } else { 0. }, 127. / 128.),
        }
    }

    pub fn storage(&self) -> Result<Storage, String> {
        let (min, max) = self.range();
        if min > max {
            Err("Reversed parameter range".into())
        } else if min >= -128. && max <= 127. {
            Ok(Storage::I8)
        } else if min >= 0. && max <= 65535. {
            Ok(Storage::U16)
        } else {
            Err("Parameter range must fit i8 or u16".into())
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
        Ok(self.quantize(if self.is_integer() { x } else { x / max }))
    }

    /// Runtime writes are already in DSP units.
    pub fn quantize(&self, x: f32) -> f32 {
        let (min, max) = self.range();
        let scale = if self.is_integer() { 1. } else { 128. };
        (x.max(min).min(max) * scale).round() as i32 as f32 / scale
    }

    pub fn display(&self, x: f32) -> String {
        let x = self.quantize(x);
        match &self.kind {
            Choices(items) => items[x as usize].clone(),
            Integer { .. } => (x as i32).to_string(),
            Normalized { max, .. } => (x * max).to_string(),
        }
    }
}
