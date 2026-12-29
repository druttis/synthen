//! Compile presentation strings once. Rendering uses only literal text and
//! values supplied by the editor, never DSP expressions.
use std::fmt::Write;

#[derive(Clone, Debug, PartialEq)]
pub(in crate::dsp) struct Template(Vec<Part>);

#[derive(Clone, Debug, PartialEq)]
enum Part {
    Text(String),
    Field {
        raw: bool,
        scale: Scale,
        decimals: Option<usize>,
    },
}

#[derive(Clone, Debug, PartialEq)]
enum Scale {
    Identity,
    Multiply(f32),
    Divide(f32),
}

impl Template {
    pub(in crate::dsp) fn parse(mut text: &str) -> Result<Self, String> {
        let mut parts = Vec::new();
        while let Some((literal, rest)) = text.split_once('{') {
            if literal.contains('}') {
                return Err("Unexpected '}' in format".into());
            }
            if !literal.is_empty() {
                parts.push(Part::Text(literal.into()));
            }
            let (field, rest) = rest.split_once('}').ok_or("Missing '}' in format")?;
            parts.push(field_part(field.trim())?);
            text = rest;
        }
        if parts.is_empty() || text.contains('}') {
            return Err("Expected format with raw or val fields".into());
        }
        if !text.is_empty() {
            parts.push(Part::Text(text.into()));
        }
        Ok(Self(parts))
    }

    pub(super) fn render(&self, raw: f32, val: f32) -> String {
        let mut output = String::new();
        for part in &self.0 {
            match part {
                Part::Text(text) => output.push_str(text),
                Part::Field {
                    raw: use_raw,
                    scale,
                    decimals,
                } => {
                    let value = if *use_raw { raw } else { val };
                    let scaled = match scale {
                        Scale::Identity => value,
                        Scale::Multiply(factor) => value * factor,
                        Scale::Divide(divisor) => value / divisor,
                    };
                    if let Some(n) = *decimals {
                        write!(output, "{scaled:.n$}").unwrap();
                    } else {
                        write!(output, "{scaled}").unwrap();
                    }
                }
            }
        }
        output
    }
}

fn field_part(field: &str) -> Result<Part, String> {
    let (expr, decimals) = match field.split_once(':') {
        None => (field, None),
        Some((expr, precision)) => match precision.as_bytes() {
            [b'.', digit @ b'0'..=b'6'] => (expr, Some(usize::from(digit - b'0'))),
            _ => return Err("Expected format precision .0 to .6".into()),
        },
    };
    let (raw, tail) = if let Some(tail) = expr.strip_prefix("raw") {
        (true, tail.trim())
    } else if let Some(tail) = expr.strip_prefix("val") {
        (false, tail.trim())
    } else {
        return Err("Expected raw or val in format".into());
    };
    let scale = if tail.is_empty() {
        Scale::Identity
    } else {
        let number = tail
            .strip_prefix(['*', '/'])
            .and_then(|s| s.trim().parse::<f32>().ok())
            .filter(|n| n.is_finite())
            .ok_or("Expected multiplication or division by finite constant")?;
        if tail.starts_with('*') {
            Scale::Multiply(number)
        } else if number == 0. {
            return Err("Division by zero in format".into());
        } else {
            Scale::Divide(number)
        }
    };
    Ok(Part::Field {
        raw,
        scale,
        decimals,
    })
}
