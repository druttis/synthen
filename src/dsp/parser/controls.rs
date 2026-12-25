use super::*;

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
        let kind = if normalized {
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
        Ok(Control { label, kind })
    }
}
