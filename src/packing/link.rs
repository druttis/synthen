//! Link settings are part of the assembly cache key and travel with saved
//! assembly. Only this fixed vocabulary may cross the command-line boundary.
const PREFIX: &str = "; synthen-link:";
pub(super) const TRIALS: &[&str] = &[
    "INSTANT 4 0",
    "INSTANT 64 0",
    "FAST 4 0",
    "FAST 48 100",
    "FAST 64 0",
    "FAST 64 100",
    "FAST 64 1000",
    "SLOW 64 0",
];

pub(super) fn marked(src: &str) -> bool {
    src.lines().any(|l| l.starts_with(PREFIX))
}
pub(super) fn unannotated(src: &str) -> &str {
    src.strip_prefix(PREFIX)
        .and_then(|s| s.split_once('\n'))
        .map_or(src, |(_, body)| body)
}

pub(super) fn annotate(src: &str, layout: &str, settings: &str) -> String {
    format!("{PREFIX} {layout} {settings}\n{src}")
}

pub(super) fn read(src: &str) -> Result<(&str, Vec<String>), String> {
    let mut lines = src.lines().filter_map(|s| s.strip_prefix(PREFIX));
    let bad = "Invalid synthen-link metadata";
    let Some(line) = lines.next() else {
        return Ok((
            "native",
            vec![
                "/COMPMODE:INSTANT".into(),
                "/HASHTRIES:1".into(),
                "/HASHSIZE:4".into(),
            ],
        ));
    };
    let (layout, values) = line
        .strip_prefix(' ')
        .and_then(|s| s.split_once(' '))
        .ok_or(bad)?;
    if lines.next().is_some()
        || !matches!(layout, "native" | "data" | "code" | "both")
        || !TRIALS.contains(&values)
    {
        return Err(bad.into());
    }
    let mut parts = values.split(' ');
    let (mode, size, order) = (
        parts.next().unwrap(),
        parts.next().unwrap(),
        parts.next().unwrap(),
    );
    Ok((
        layout,
        vec![
            format!("/COMPMODE:{mode}"),
            "/HASHTRIES:1".into(),
            format!("/HASHSIZE:{size}"),
            format!("/ORDERTRIES:{order}"),
        ],
    ))
}

pub(super) fn image_size(exe: &[u8]) -> Option<u32> {
    let pe = u32::from_le_bytes(exe.get(60..64)?.try_into().ok()?) as usize;
    let image = exe.get(pe..)?;
    if !image.starts_with(b"PE\0\0") {
        return None;
    }
    Some(u32::from_le_bytes(image.get(80..84)?.try_into().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;
    // SPEC.md §46.3 – Verifiering, publicering och återbygge
    #[test]
    fn metadata_is_bounded_and_unambiguous() {
        assert_eq!(
            read("old").unwrap().1,
            ["/COMPMODE:INSTANT", "/HASHTRIES:1", "/HASHSIZE:4"]
        );
        for value in TRIALS {
            let asm = annotate("song", "both", value);
            assert_eq!(read(&asm).unwrap().0, "both");
            assert!(read(&format!("{asm}\n{asm}")).is_err());
        }
        for value in [
            "FAST 64 1000 /OUT:x",
            "FAST 1024 0",
            "FAST 4 -1",
            "UNKNOWN 4 0",
        ] {
            assert!(read(&annotate("song", "code", value)).is_err());
        }
        assert!(read(&annotate("song", "other", "FAST 4 0")).is_err());
    }
    // SPEC.md §46.3 – Verifiering, publicering och återbygge
    #[test]
    fn pe_offset_is_checked() {
        let mut exe = [0u8; 148];
        exe[60] = 64;
        exe[64..66].copy_from_slice(b"PE");
        exe[144..].copy_from_slice(&123456u32.to_le_bytes());
        assert_eq!(image_size(&exe), Some(123456));
        assert_eq!(image_size(&exe[..147]), None);
        exe[60..64].fill(255);
        assert_eq!(image_size(&exe), None);
    }
}
