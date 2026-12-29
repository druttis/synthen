//! Additional sources for the final link pass, before section splitting.
mod base;
mod loops;
mod remap;

fn combined(src: &str) -> String {
    base::transform(&loops::transform(src))
}

pub(super) fn variants(src: &str, cancelled: &dyn Fn() -> bool) -> Vec<(&'static str, String)> {
    if !src.contains("\n_synthen_render:\n") || cancelled() {
        return Vec::new();
    }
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
