use super::*;
use crate::dsp::control::DisplayFormat;

impl Parser<'_> {
    fn negative_sign(&mut self) -> bool {
        let negative = self.take("-");
        if !negative {
            self.take("+");
        }
        negative
    }

    pub(super) fn signed_integer(&mut self) -> Result<i32, Error> {
        let negative = self.negative_sign();
        self.advance().integer(negative)
    }

    pub(super) fn signed_number(&mut self) -> Result<f32, Error> {
        let negative = self.negative_sign();
        let token = self.advance();
        let number = token
            .number()
            .ok_or_else(|| token.error("expected numeric literal"))?;
        Ok(if negative { -number } else { number })
    }

    pub(super) fn label(&mut self) -> Result<String, Error> {
        let token = self.advance();
        token
            .text
            .strip_prefix('"')
            .and_then(|s| s.strip_suffix('"'))
            .map(String::from)
            .ok_or_else(|| token.error("expected quoted label"))
    }

    pub(super) fn control(&mut self, normalized: bool) -> Result<Control, Error> {
        let label = self.label()?;
        self.expect("[")?;
        let mut kind = if normalized {
            let start = self.peek();
            let min = self.signed_number()?;
            self.expect(",")?;
            let max = self.signed_number()?;
            if min != 0. && min != -max {
                return Err(start.error("expected [0, M] or [-M, M]"));
            }
            ControlKind::Normalized {
                max,
                bipolar: min != 0.,
            }
        } else if self.take("float") {
            let min = self.signed_number()?;
            self.expect(",")?;
            let max = self.signed_number()?;
            ControlKind::Float {
                min,
                max,
                log: false,
            }
        } else if self.peek().text.starts_with('"') {
            let mut labels = vec![self.label()?];
            while self.take(",") {
                labels.push(self.label()?);
            }
            ControlKind::Choices(labels)
        } else {
            let min = self.signed_integer()?;
            self.expect(",")?;
            let max = self.signed_integer()?;
            ControlKind::Integer { min, max }
        };
        self.expect("]")?;
        if let ControlKind::Float { log, .. } = &mut kind
            && self.peek().text == "["
            && self.tokens[1].text == "log"
        {
            self.advance();
            self.advance();
            self.expect("]")?;
            *log = true;
        }
        let format = if !matches!(kind, ControlKind::Choices(_)) && self.take("[") {
            self.expect("display")?;
            let token = self.peek();
            let factor = self.signed_number()?;
            if factor <= 0. {
                return Err(token.error("expected a positive display scale"));
            }
            self.expect(",")?;
            let token = self.peek();
            let decimals = self.signed_integer()?;
            if !(0..=6).contains(&decimals) {
                return Err(token.error("expected 0 to 6 decimal places"));
            }
            self.expect(",")?;
            let suffix = self.label()?;
            self.expect("]")?;
            Some(DisplayFormat {
                factor,
                decimals: decimals as usize,
                suffix,
            })
        } else {
            None
        };
        Ok(Control {
            label,
            kind,
            format,
            storage: None,
            template: None,
            cases: Vec::new(),
            base_default: None,
        })
    }
}
