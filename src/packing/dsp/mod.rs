//! Additional sources for the final link pass, before section splitting.
mod base;
mod loops;
mod remap;

fn combined(src: &str) -> String {
    base::transform(&loops::transform(src))
}

pub(super) fn variants(src: &str, cancelled: &dyn Fn() -> bool) -> Vec<(&'static str, String)> {
    if cancelled() || !src.lines().any(|line| line == "_synthen_render:") {
        return Vec::new();
    }
    // include_str! may embed CRLF templates inside LF-generated assembly.
    // Normalize only the derived candidates and compare like with like.
    let normalized = src.replace("\r\n", "\n");
    let src = normalized.as_str();
    let mut result = Vec::new();
    let mut add = |name, asm: String| {
        if asm != src && !result.iter().any(|(_, old)| *old == asm) {
            result.push((name, asm));
        }
    };
    add("affine", combined(src));
    if let Some(mapped) = remap::transform(src, cancelled)
        && mapped != src
        && !cancelled()
    {
        let both = combined(&mapped);
        add("remap", mapped);
        add("remap-affine", both);
    }
    result
}

#[cfg(test)]
mod tests {
    // SPEC.md §47.1 – Generera alternativ
    #[test]
    fn line_endings_alone_do_not_create_candidates() {
        assert!(
            super::variants("section .text\n_synthen_render:\r\n    ret\r\n", &|| false).is_empty()
        );
    }
}
