use super::Error;

#[derive(Clone, Copy, Debug)]
pub(super) struct Token<'a> {
    pub start: usize,
    pub text: &'a str,
    pub line: usize,
    pub column: usize,
}

pub(super) fn lex(source: &str) -> Result<Vec<Token<'_>>, Error> {
    let mut tokens = Vec::new();
    let bytes = source.as_bytes();
    let (mut pos, mut line, mut line_start, mut extra_bytes) = (0, 1, 0, 0);
    while let Some(&first) = bytes.get(pos) {
        let start = pos;
        let column = start - line_start - extra_bytes + 1;
        let error = |message| Error {
            line,
            column,
            message,
        };
        match first {
            b'\n' => {
                pos += 1;
                line += 1;
                line_start = pos;
                extra_bytes = 0;
                continue;
            }
            b'"' => {
                pos += 1;
                while !matches!(bytes.get(pos), None | Some(b'"' | b'\r' | b'\n')) {
                    pos += 1;
                }
                if bytes.get(pos) != Some(&b'"') {
                    return Err(error("unterminated control label".into()));
                }
                pos += 1;
                extra_bytes += pos - start - source[start..pos].chars().count();
            }
            c if c.is_ascii_whitespace() => {
                pos += 1;
                continue;
            }
            b'/' if bytes.get(pos + 1) == Some(&b'/') => {
                pos += source[pos..].find('\n').unwrap_or(bytes.len() - pos);
                continue;
            }
            b'a'..=b'z' | b'A'..=b'Z' | b'_' | b'$' => {
                pos += 1;
                while bytes
                    .get(pos)
                    .is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'_')
                {
                    pos += 1;
                }
            }
            b'.' if bytes.get(pos + 1) == Some(&b'.') => pos += 2,
            b'.' if !bytes.get(pos + 1).is_some_and(u8::is_ascii_digit) => pos += 1,
            b'0'..=b'9' | b'.' => {
                while bytes.get(pos).is_some_and(u8::is_ascii_digit) {
                    pos += 1;
                }
                if bytes.get(pos) == Some(&b'.') && bytes.get(pos + 1) != Some(&b'.') {
                    pos += 1;
                    while bytes.get(pos).is_some_and(u8::is_ascii_digit) {
                        pos += 1;
                    }
                }
                if matches!(bytes.get(pos), Some(b'e' | b'E')) {
                    pos += 1;
                    if matches!(bytes.get(pos), Some(b'+' | b'-')) {
                        pos += 1;
                    }
                    while bytes.get(pos).is_some_and(u8::is_ascii_digit) {
                        pos += 1;
                    }
                }
                if !source[start..pos].parse::<f32>().is_ok_and(f32::is_finite)
                    || bytes.get(pos).is_some_and(|c| {
                        c.is_ascii_alphabetic()
                            || *c == b'_'
                            || (*c == b'.' && bytes.get(pos + 1) != Some(&b'.'))
                    })
                {
                    return Err(error("invalid or out-of-range number".into()));
                }
            }
            b'+' | b'-' | b'*' | b'/' | b'=' | b'<' | b'>' | b'!' => {
                pos += 1;
                if bytes.get(pos) == Some(&b'=') {
                    pos += 1;
                }
            }
            b'&' | b'|' if bytes.get(pos + 1) == Some(&first) => pos += 2,
            b'(' | b')' | b'{' | b'}' | b',' | b';' | b'[' | b']' => pos += 1,
            _ => {
                return Err(error(format!(
                    "unexpected character {:?}",
                    source[pos..].chars().next().unwrap()
                )));
            }
        }
        tokens.push(Token {
            start,
            text: &source[start..pos],
            line,
            column,
        });
    }
    tokens.push(Token {
        start: source.len(),
        text: "",
        line,
        column: source[line_start..].chars().count() + 1,
    });
    Ok(tokens)
}
