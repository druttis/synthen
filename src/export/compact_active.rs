//! Specialize terminal ACTIVE for the entire player, never individual calls
//! to a shared handler. The unchanged dispatch table still selects ACTIVE.
use std::fmt::Write;

const SINGLE: &str = "node_active:
    movzx eax, byte [esi]
    xor ecx, ecx
    mov edx, [edi + eax*4]
    add edx, edx
    setnz cl
    mov [frame_active], ecx
    ret";

// Logical histogram IDs are independent of the wire opcode numbering.
// Only END (logical 0) loses occurrences. ACTIVE stays last in the report.
fn report(header: &str, bytes: usize, ends: usize, active: usize) -> Option<String> {
    let (before, rest) = header.split_once("; opcode-histogram: 0=")?;
    let (hist, rest) = rest.split_once("\n; patch-bytes: ")?;
    let (old_ends, others) = hist.split_once(' ')?;
    let (_, last) = others.rsplit_once('=')?;
    let (old_bytes, after) = rest.split_once('\n')?;
    if old_ends.parse::<usize>().ok()? != ends
        || last.parse::<usize>().ok()? != active
        || old_bytes.parse::<usize>().ok()? != bytes
    {
        return None;
    }
    let ends = ends.checked_sub(active)?;
    let bytes = bytes.checked_sub(active.checked_mul(2)?)?;
    Some(format!(
        "{before}; opcode-histogram: 0={ends} {others}\n; patch-bytes: {bytes}\n{after}"
    ))
}

// Only symbolic patch references survive shrinking earlier streams. An
// optional byte offset must address the unchanged end of a Global prefix.
fn references(header: &str, offsets: &[(usize, usize)]) -> Option<()> {
    let width = header
        .split_once("%define PATCH_BYTES ")?
        .1
        .lines()
        .next()?;
    let (directive, limit) = match width {
        "1" => ("db patch_", u8::MAX as usize),
        "2" => ("dw patch_", u16::MAX as usize),
        "4" => ("dd patch_", u32::MAX as usize),
        _ => return None,
    };
    let mut seen = vec![false; offsets.len()];
    for line in header.lines().filter(|s| s.contains("patches_data")) {
        let (id, suffix) = line
            .trim()
            .strip_prefix(directive)?
            .split_once(" - patches_data")?;
        let id = id.parse::<usize>().ok()?;
        let &(start, prefix) = offsets.get(id)?;
        let delta = if suffix.is_empty() {
            0
        } else {
            suffix.strip_prefix(" + ")?.parse::<usize>().ok()?
        };
        if delta != prefix || start.checked_add(delta)? > limit {
            return None;
        }
        seen[id] = true;
    }
    seen.iter().all(|v| *v).then_some(())
}

pub(super) fn transform(source: &str) -> Option<String> {
    let (header, rest) = source.split_once("\npatches_data:\n")?;
    let (streams, player) = rest.split_once("patches_end:\n")?;
    if header
        .split_once("%define OP_ACTIVE ")?
        .1
        .lines()
        .next()?
        .parse::<u8>()
        .ok()?
        == 255
        || player.contains("    cmp al, 255\n    jne .dispatch")
    {
        return None;
    }
    let (before, handler) = player.split_once("node_active:\n")?;
    let (_, after) = handler.split_once("    jmp vm_next\n")?;
    let mut lines = streams.lines().peekable();
    let mut out = String::new();
    let mut offsets = Vec::new();
    let (mut bytes, mut ends, mut active) = (0usize, 0usize, 0usize);
    while let Some(comment) = lines.next() {
        comment
            .strip_prefix("; stack links: ")?
            .parse::<usize>()
            .ok()?;
        let label = lines.next()?;
        if label != format!("patch_{}:", offsets.len()) {
            return None;
        }
        writeln!(out, "{comment}\n{label}").unwrap();
        let start = bytes;
        let mut prefix = 0;
        loop {
            // The emitter puts each symbolic opcode on its own db line.
            // Escaped wide opcodes or unfamiliar directives fall back.
            let op = lines.next()?.strip_prefix("    db OP_")?;
            writeln!(out, "    db OP_{op}").unwrap();
            bytes += 1;
            match op {
                "ACTIVE" => {
                    let slot = lines
                        .next()?
                        .strip_prefix("    db 0, ")?
                        .parse::<u8>()
                        .ok()?;
                    if lines.next()? != "    db OP_END" {
                        return None;
                    }
                    writeln!(out, "    db {slot}").unwrap();
                    active += 1;
                    ends += 1;
                    bytes += 3;
                    break;
                }
                "END" => {
                    ends += 1;
                    if lines.peek().is_none_or(|l| l.starts_with(';')) {
                        break;
                    }
                    if prefix != 0 {
                        return None;
                    }
                    prefix = bytes - start;
                }
                _ => {
                    while let Some(args) = lines
                        .peek()
                        .and_then(|l| l.strip_prefix("    db "))
                        .filter(|s| !s.starts_with("OP_"))
                    {
                        for arg in args.split(", ") {
                            arg.parse::<u8>().ok()?;
                            bytes += 1;
                        }
                        writeln!(out, "{}", lines.next()?).unwrap();
                    }
                }
            }
        }
        offsets.push((start, prefix));
    }
    if active == 0 {
        return None;
    }
    references(header, &offsets)?;
    let header = report(header, bytes, ends, active)?;
    Some(format!(
        "{header}\npatches_data:\n{out}patches_end:\n{before}{SINGLE}\n{after}"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    // SPEC.md §41.2 – Kompaktare patchströmmar
    // SPEC.md §19.1 – Frekvensunderlag
    const SOURCE: &str = "%define PATCH_BYTES 1
%define OP_ACTIVE 2
; opcode-histogram: 0=3 1=2 2=1
; patch-bytes: 10
    db patch_0 - patches_data + 4
    db patch_0 - patches_data + 4
    db patch_1 - patches_data
patches_data:
; stack links: 0
patch_0:
    db OP_ACTIVE_2
    db 0, 255
    db OP_END
    db OP_NODE_0
    db OP_ACTIVE
    db 0, 255
    db OP_END
; stack links: 1
patch_1:
    db OP_END
patches_end:
node_active:
    jmp vm_next
";

    #[test]
    fn shared_prefix_and_non_active_end_remain() {
        let compact = transform(SOURCE).unwrap();
        assert!(compact.contains("; opcode-histogram: 0=2 1=2 2=1\n; patch-bytes: 8\n"));
        assert_eq!(compact.matches("patch_0 - patches_data + 4").count(), 2);
        assert!(compact.contains("db OP_ACTIVE_2\n    db 0, 255\n    db OP_END\n"));
        assert!(compact.contains("db OP_ACTIVE\n    db 255\n; stack links: 1"));
        assert!(compact.contains("patch_1:\n    db OP_END\npatches_end:"));
        assert!(transform(&compact).is_none());
    }

    // SPEC.md §41.2 – Kompaktare patchströmmar
    #[test]
    fn unsafe_or_unprofitable_records_fall_back() {
        for (from, to) in [
            ("db OP_ACTIVE\n", "db OP_ALIAS\n"),
            ("db OP_ACTIVE\n", "db 255\n    dd OP_ACTIVE\n"),
            ("OP_ACTIVE 2", "OP_ACTIVE 255"),
            ("db 0, 255", "db 1, 0, 255"),
            ("db 0, 255", "db 0, 256"),
            ("db OP_END\n; stack", "db OP_NODE_0\n    db OP_END\n; stack"),
            ("patch_0 - patches_data + 4", "patch_0 - patches_data + 5"),
            ("patch_1 - patches_data", "patch_2 - patches_data"),
            ("patch-bytes: 10", "patch-bytes: 9"),
            ("0=3", "0=4"),
            ("2=1", "2=2"),
        ] {
            assert!(transform(&SOURCE.replace(from, to)).is_none(), "{to}");
        }
    }
}
