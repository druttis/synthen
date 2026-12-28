//! Source migration only. The compiler does not accept modulation declarations.
use super::lexer::lex;

/// Convert legacy signal declarations without reformatting the rest of the
/// node. The caller validates the resulting DSP with its project symbols
/// and routes the saved depths through explicit gain nodes.
pub fn migrate_modin(source: &str) -> Result<(String, Vec<String>), String> {
    if !source.contains("modin") {
        return Ok((source.to_owned(), Vec::new()));
    }
    let tokens = lex(source).map_err(|e| e.to_string())?;
    let mut names = Vec::new();
    let mut result = String::new();
    let mut copied = 0;
    let mut braces = 0usize;
    for (i, token) in tokens.iter().enumerate() {
        match token.text {
            "{" => {
                braces += 1;
                continue;
            }
            "}" => {
                braces = braces.saturating_sub(1);
                continue;
            }
            "modin" if braces == 0 && (i == 0 || matches!(tokens[i - 1].text, ";" | "}")) => {}
            _ => continue,
        }
        let invalid = || {
            format!(
                "{}:{}: invalid legacy modin declaration",
                token.line, token.column
            )
        };
        let name = tokens[i + 1].text;
        if !name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') {
            return Err(invalid());
        }
        let mut j = i + 2;
        if tokens[j].text.starts_with('"') {
            if tokens[j].text.trim_matches('"').trim().is_empty() {
                return Err(invalid());
            }
            j += 1;
        }
        result.push_str(&source[copied..token.start]);
        result.push_str("in");
        copied = token.start + token.text.len();
        if tokens[j].text == "=" {
            let first = j;
            j += 1;
            if matches!(tokens[j].text, "+" | "-") {
                j += 1;
            }
            if !tokens[j]
                .text
                .parse::<f32>()
                .is_ok_and(|x| (0.0..=1.0).contains(&x))
            {
                return Err(invalid());
            }
            // Drop the assignment tokens, retaining comments even between
            // the sign and the literal. Keep original CRLF/LF boundaries.
            let previous = tokens[first - 1];
            copied = {
                let end = previous.start + previous.text.len();
                result.push_str(&source[copied..end]);
                end
            };
            for part in &tokens[first..=j] {
                let gap = &source[copied..part.start];
                if !gap.trim_matches([' ', '\t']).is_empty() {
                    result.push_str(gap);
                }
                copied = part.start + part.text.len();
            }
            j += 1;
        }
        if tokens[j].text != ";" {
            return Err(invalid());
        }
        names.push(name.to_owned());
    }
    result.push_str(&source[copied..]);
    Ok((result, names))
}
