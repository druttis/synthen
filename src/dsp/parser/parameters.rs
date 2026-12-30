use super::*;
use crate::dsp::control::{Case, Template};
use std::collections::HashSet;

#[cfg(test)]
mod tests;

pub(super) struct Member<'a> {
    name: &'a str,
    label: String,
}

fn storage(name: &str) -> Option<Storage> {
    Some(match name {
        "i8" => Storage::I8,
        "u8" => Storage::U8,
        "i16" => Storage::I16,
        "u16" => Storage::U16,
        "f32" => Storage::F32,
        _ => return None,
    })
}

fn identifier_start(text: &str) -> bool {
    text.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
}

impl<'a> Parser<'a> {
    fn define_enum(&mut self) -> Result<(), Error> {
        let name = self.identifier()?;
        if storage(name.text).is_some() || self.enums.contains_key(name.text) {
            return Err(name.error("duplicate parameter type"));
        }
        self.expect("{")?;
        let mut members: Vec<Member> = Vec::new();
        loop {
            let item = self.advance();
            // Qualified names are unambiguous even for waveforms like sin.
            if !identifier_start(item.text) {
                return Err(item.error("expected enum member"));
            }
            if members.len() == 256 || members.iter().any(|m| m.name == item.text) {
                return Err(item.error("expected 1 to 256 unique enum members"));
            }
            let label = if self.take("label") {
                let label = self.label()?;
                if label.trim().is_empty() {
                    return Err(item.error("expected a non-empty member label"));
                }
                label
            } else {
                item.text.to_owned()
            };
            members.push(Member {
                name: item.text,
                label,
            });
            if !self.take(",") || self.peek().text == "}" {
                break;
            }
        }
        self.expect("}")?;
        self.enums.insert(name.text, members);
        Ok(())
    }

    pub(super) fn enum_member(&mut self, ty: Token) -> Result<u8, Error> {
        self.expect(".")?;
        let item = self.advance();
        self.enums
            .get(ty.text)
            .ok_or_else(|| ty.error("unknown enum"))?
            .iter()
            .position(|m| m.name == item.text)
            .map(|n| n as u8)
            .ok_or_else(|| item.error("unknown enum member"))
    }

    pub(super) fn choice(&mut self, expected: &str) -> Result<u8, Error> {
        let ty = self.advance();
        if ty.text != expected {
            return Err(ty.error(&format!("expected enum {expected}")));
        }
        self.enum_member(ty)
    }

    // Only claim the new forms, leaving bare param, quoted controls and
    // assignments to variables named enum or uparam to the existing parser.
    pub(super) fn typed_declaration(&mut self, keyword: &str) -> Result<bool, Error> {
        let next = self.tokens[1].text;
        let after = self.tokens.get(2).map_or("", |t| t.text);
        if !identifier_start(next)
            || (keyword == "param" && !identifier_start(after))
            || (keyword == "nparam" && after.starts_with('"'))
        {
            return Ok(false);
        }
        self.advance();
        if keyword == "enum" {
            self.define_enum()?;
            return Ok(true);
        }
        let mut enum_name = None;
        use ControlKind::*;
        let (storage, kind) = match keyword {
            "nparam" => (
                Storage::I8,
                Percent {
                    min: -100,
                    max: 100,
                },
            ),
            "uparam" => (Storage::U8, Percent { min: 0, max: 100 }),
            _ => {
                let ty = self.advance();
                if let Some(s) = storage(ty.text) {
                    let kind = match s {
                        Storage::I8 => Integer {
                            min: -128,
                            max: 127,
                        },
                        Storage::U8 => Integer { min: 0, max: 255 },
                        Storage::I16 => Integer {
                            min: -32768,
                            max: 32767,
                        },
                        Storage::U16 => Integer { min: 0, max: 65535 },
                        Storage::F32 => Float {
                            min: 0.,
                            max: 1.,
                            log: false,
                        },
                    };
                    (s, kind)
                } else {
                    let items = self
                        .enums
                        .get(ty.text)
                        .ok_or_else(|| ty.error("unknown parameter type"))?;
                    enum_name = Some(ty.text);
                    (
                        Storage::U8,
                        Choices(items.iter().map(|m| m.label.clone()).collect()),
                    )
                }
            }
        };
        let name = self.binding_name()?;
        let mut base = Control {
            label: name.text.to_owned(),
            kind,
            storage: Some(storage),
            format: None,
            template: None,
            cases: Vec::new(),
            base_default: None,
        };
        let (raw, _) = self.fields(&mut base, enum_name, 0., false)?;
        let initial = base.initial(Some(raw)).map_err(|e| name.error(&e))?;
        if let Some(ty) = enum_name {
            self.selectors.insert(name.text, (ty, initial));
        } else if self.take("{") {
            base.base_default = Some(initial);
            base.cases = self.cases(&base, raw)?;
        }
        self.program.bindings.push(Binding {
            name: name.text.to_owned(),
            port_label: None,
            kind: Kind::Parameter,
            initial,
            integer: base.is_integer().then_some(initial as i32),
            table: None,
            control: Some(base),
            length: None,
        });
        Ok(true)
    }

    // Enum parameters cannot themselves depend on a selector. A single
    // pass after declarations therefore suffices even for forward references.
    pub(super) fn resolve_controls(&mut self) -> Result<(), Error> {
        for (slot, selector, expected) in self.pending_controls.drain(..) {
            let &(ty, value) = self
                .selectors
                .get(selector.text)
                .ok_or_else(|| selector.error("expected an enum parameter"))?;
            if ty != expected {
                return Err(selector.error(&format!("expected selector of type {expected}")));
            }
            let binding = &mut self.program.bindings[slot.0];
            if let Some(control) = &binding.control
                && let Some((_, default, _)) = control.resolve(|_| value)
            {
                binding.initial = default;
                binding.integer = control.is_integer().then_some(default as i32);
            }
        }
        Ok(())
    }

    fn fields(
        &mut self,
        control: &mut Control,
        enum_name: Option<&str>,
        mut raw: f32,
        branch: bool,
    ) -> Result<(f32, bool), Error> {
        let mut seen = HashSet::new();
        let mut visible = true;
        while identifier_start(self.peek().text) {
            let token = self.advance();
            if !seen.insert(token.text) {
                return Err(token.error("duplicate parameter field"));
            }
            match token.text {
                "label" => control.label = self.label()?,
                "default" => {
                    raw = if let Some(ty) = enum_name {
                        f32::from(self.choice(ty)?)
                    } else if matches!(control.kind, ControlKind::Float { .. }) {
                        self.signed_number()?
                    } else {
                        self.signed_integer()? as f32
                    };
                }
                "range" if enum_name.is_none() => match &mut control.kind {
                    ControlKind::Integer { min, max } | ControlKind::Percent { min, max } => {
                        *min = self.signed_integer()?;
                        self.expect(",")?;
                        *max = self.signed_integer()?;
                    }
                    ControlKind::Float { min, max, .. } => {
                        *min = self.signed_number()?;
                        self.expect(",")?;
                        *max = self.signed_number()?;
                    }
                    _ => unreachable!(),
                },
                "format" if enum_name.is_none() => {
                    control.template =
                        Some(Template::parse(&self.label()?).map_err(|e| token.error(&e))?);
                }
                "log" if !branch => {
                    let ControlKind::Float { log, .. } = &mut control.kind else {
                        return Err(token.error("log requires f32"));
                    };
                    *log = true;
                }
                "visible" if branch => {
                    let flag = self.advance();
                    visible = match flag.text {
                        "true" => true,
                        "false" => false,
                        _ => return Err(flag.error("expected true or false")),
                    };
                }
                _ => return Err(token.error("invalid parameter field")),
            }
        }
        Ok((raw, visible))
    }

    fn cases(&mut self, base: &Control, raw: f32) -> Result<Vec<Case>, Error> {
        let mut cases: Vec<Case> = Vec::new();
        let mut expected = None;
        loop {
            self.expect("when")?;
            let selector = self.identifier()?;
            let negated = self.take("!=");
            if !negated {
                self.expect("==")?;
            }
            if cases.first().is_some_and(|c| c.negated || negated) {
                return Err(selector.error("!= requires a single when branch"));
            }
            let ty = expected.get_or_insert_with(|| {
                let ty = self.peek().text;
                self.pending_controls
                    .push((Slot(self.program.bindings.len()), selector, ty));
                ty
            });
            let value = self.choice(ty)?;
            if cases
                .iter()
                .any(|c| c.selector != selector.text || c.value == value)
            {
                return Err(selector.error("expected unique values of one selector"));
            }
            self.expect("{")?;
            let mut control = base.clone();
            control.base_default = None;
            let (default, visible) = self.fields(&mut control, None, raw, true)?;
            self.expect("}")?;
            let default = control
                .initial(Some(default))
                .map_err(|e| selector.error(&e))?;
            let (min, max) = control.range();
            if min < base.range().0 || max > base.range().1 {
                return Err(selector.error("conditional range exceeds base range"));
            }
            cases.push(Case {
                selector: selector.text.to_owned(),
                value,
                negated,
                control,
                default,
                visible,
            });
            if self.take("}") {
                return Ok(cases);
            }
        }
    }
}
