//! Share x87 comparisons along closed chains of parameter tests.
use super::{AsmBlock, AsmNode, AsmProgram, Operand, Policy, join};
use std::collections::BTreeMap;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Comparison {
    Loads,
    Flags,
    Live,
    Both,
    Saved,
    SavedLive,
    Stack,
    StackLive,
    Split,
    SplitLive,
    Reverse,
    ReverseLive,
}

fn ins(n: &AsmNode) -> Option<(&str, &[Operand])> {
    match n {
        AsmNode::Instruction { mnemonic, operands } => Some((mnemonic, operands)),
        _ => None,
    }
}

fn test(n: &AsmNode) -> bool {
    matches!(ins(n), Some(("test",[Operand::Memory(mem),Operand::Immediate(bit)]))
        if (1..=255).contains(bit) && (mem=="byte [esi]" || mem.strip_prefix("byte [esi+")
            .and_then(|s|s.strip_suffix(']')).is_some_and(|s|s.parse::<u32>().is_ok())))
}

fn local(addr: &str) -> Option<i32> {
    let n = addr
        .strip_prefix("[edx")?
        .strip_suffix(']')?
        .parse::<i32>()
        .ok()?;
    (n % 4 == 0 && (-1020..=1020).contains(&n) && addr == format!("[edx{n:+}]")).then_some(n)
}

fn word<'a>(n: &'a AsmNode, op: &str) -> Option<&'a str> {
    let (name, [Operand::Memory(m)]) = ins(n)? else {
        return None;
    };
    let addr = m.strip_prefix("dword ")?;
    local(addr)?;
    (name == op).then_some(addr)
}

struct Flow<'a> {
    labels: BTreeMap<&'a str, usize>,
    edges: BTreeMap<String, Vec<usize>>,
}

impl<'a> Flow<'a> {
    fn new(nodes: &'a [AsmNode]) -> Option<Self> {
        let edges = join::incoming(nodes)?;
        let mut labels = BTreeMap::new();
        for (i, n) in nodes.iter().enumerate() {
            // A qualified jump can also refer to a local label. Only
            // accept the local spellings counted by join::incoming.
            if let Some((_,args))=ins(n) && args.iter().any(|arg|
                matches!(arg,Operand::Reference(l) if l.contains('.') && !l.starts_with('.'))) {
                return None;
            }
            if let AsmNode::Label(l) = n
                && labels.insert(l.as_str(), i).is_some()
            {
                return None;
            }
        }
        Some(Self { labels, edges })
    }

    // The failed test can only jump to the next selector or to the
    // default comparison. No earlier arm may fall through to either.
    fn comparisons(&self, nodes: &[AsmNode], start: usize) -> Option<Vec<usize>> {
        let pattern = nodes.get(start + 2..start + 6)?;
        word(&pattern[0], "fld")?;
        word(&pattern[1], "fld")?;
        if pattern[2] != AsmNode::inst("fucomip", ["st0".into(), "st1".into()])
            || pattern[3] != AsmNode::inst("fstp", ["st0".into()])
        {
            return None;
        }
        let mut at = start;
        let mut sites = Vec::new();
        while test(nodes.get(at)?) {
            let ("jz", [Operand::Reference(label)]) = ins(nodes.get(at + 1)?)? else {
                return None;
            };
            let next = *self.labels.get(label.as_str())?;
            if next <= at + 6
                || self.edges.get(label)?.as_slice() != [at + 1]
                || !matches!(
                    ins(&nodes[next - 1]),
                    Some(("jmp", [Operand::Reference(_)]))
                )
                || nodes.get(at + 2..at + 6)? != pattern
            {
                return None;
            }
            sites.push(at + 2);
            at = next + 1;
        }
        if nodes.get(at..at + 4)? != pattern {
            return None;
        }
        sites.push(at);
        Some(sites)
    }

    // AH can only be borrowed through the script return. Reject even
    // partial uses and hidden effects. Unknown successors require a save.
    fn scratch(&self, nodes: &[AsmNode], start: usize) -> bool {
        nodes[start..].iter().all(|n| {
            if matches!(n,AsmNode::Label(_)) { return true; }
            let Some((op,args))=ins(n) else {return false;};
            if op.starts_with('j') {
                return matches!(args,[Operand::Reference(l)] if self.labels.get(l.as_str()).is_some_and(|&target|target>start));
            }
            let known = expression(n) || matches!(op, "fucomi" | "fucomip" | "fcmovbe" | "fcmovnb"
                | "test" | "add" | "ret" | "cmp" | "mov");
            known && args.iter().all(|arg| match arg {
                Operand::Register(r)=>!matches!(r.as_str(),"eax"|"ax"|"ah"|"al"),
                Operand::Memory(m)=>!m.contains("eax"),
                Operand::Immediate(_)=>true,
                _=>false,
            })
        })
    }
}

// Both values must already be produced in load order. Retain the stores
// for later readers. The second expression has exactly one live value,
// so this never exceeds the peak of the original two comparison loads.
fn producers(nodes: &[AsmNode], start: usize) -> Option<usize> {
    let a = word(nodes.get(start + 2)?, "fld")?;
    let b = word(nodes.get(start + 3)?, "fld")?;
    if local(a)?.abs_diff(local(b)?) < 4 || word(nodes.get(start.checked_sub(1)?)?, "fstp")? != b {
        return None;
    }
    let mut at = start - 1;
    loop {
        at = at.checked_sub(1)?;
        match ins(&nodes[at])? {
            ("fabs" | "fchs" | "frndint" | "fsin", []) => {}
            ("fmul" | "fadd" | "fsub" | "fdiv", [Operand::Memory(m)])
                if m.starts_with("dword [") => {}
            ("fld", [Operand::Memory(m)]) if m.starts_with("dword [") => break,
            ("fld1" | "fldz", []) => break,
            _ => return None,
        }
    }
    let first = at.checked_sub(1)?;
    (word(&nodes[first], "fstp")? == a).then_some(first)
}

fn branch<'a>(node: &'a AsmNode, op: &str) -> Option<&'a str> {
    let (name, [Operand::Reference(label)]) = ins(node)? else {
        return None;
    };
    (name == op && label.starts_with('.')).then_some(label)
}

fn expression(node: &AsmNode) -> bool {
    matches!(
        ins(node),
        Some((
            "fld"
                | "fld1"
                | "fldz"
                | "fabs"
                | "fchs"
                | "fsin"
                | "frndint"
                | "fxch"
                | "fmul"
                | "fmulp"
                | "fadd"
                | "faddp"
                | "fsub"
                | "fsubp"
                | "fdiv"
                | "fdivp"
                | "fstp"
                | "fst",
            _
        ))
    )
}

// Exchange the order of the two decisions. Each half still selects the
// same expression, without preserving comparison flags across TEST. The
// original local labels serve as destinations in the two selector chains.
impl Flow<'_> {
    fn split(
        &self,
        nodes: &[AsmNode],
        start: usize,
        sites: &[usize],
        reverse: bool,
    ) -> Option<(usize, Vec<AsmNode>)> {
        let target = |pc, op| branch(nodes.get(pc)?, op);
        let next = *self.labels.get(target(start + 1, "jz")?)?;
        let exit = target(next - 1, "jmp")?;
        let end = *self.labels.get(exit)?;
        if end <= *sites.last()? + 5 {
            return None;
        }
        // Selector flags differ at the join. Only accept paths that
        // discard all arithmetic flags before inspecting any of them.
        let after = nodes[end..]
            .iter()
            .find(|n| !matches!(n, AsmNode::Label(_)) && !expression(n))?;
        if !matches!(
            ins(after)?,
            (
                "fucomi" | "fucomip" | "cmp" | "test" | "add" | "sub" | "xor" | "ret",
                _
            )
        ) {
            return None;
        }
        let mut arms = Vec::new();
        for (i, &site) in sites.iter().enumerate() {
            let last = i + 1 == sites.len();
            let limit = if last {
                end
            } else {
                *self.labels.get(target(site - 1, "jz")?)?
            };
            let other = target(site + 4, "jb")?;
            let mid = *self.labels.get(other)?;
            if mid <= site + 6 || mid >= limit || self.edges.get(other)?.as_slice() != [site + 4] {
                return None;
            }
            let done = target(mid - 1, "jmp")?;
            let stop = *self.labels.get(done)?;
            if last {
                if done != exit {
                    return None;
                }
            } else if stop <= mid
                || stop + 2 != limit
                || target(limit - 1, "jmp")? != exit
                || self.edges.get(done)?.as_slice() != [mid - 1]
            {
                return None;
            }
            let left = &nodes[site + 5..mid - 1];
            let right = &nodes[mid + 1..stop];
            if !left.iter().chain(right).all(expression) {
                return None;
            }
            arms.push((other, left, right));
        }
        let mut code = vec![AsmNode::inst(
            if reverse { "jae" } else { "jb" },
            [arms[0].0.into()],
        )];
        for (half, false_arm) in [reverse, !reverse].into_iter().enumerate() {
            for (i, &(label, yes, no)) in arms.iter().enumerate() {
                if half == 1 {
                    code.push(AsmNode::Label(label.to_owned()));
                } else if i > 0 {
                    code.push(AsmNode::Label(target(sites[i - 1] - 1, "jz")?.to_owned()));
                }
                if let Some(next) = arms.get(i + 1) {
                    code.push(nodes[sites[i] - 2].clone());
                    let dst = if half == 0 {
                        target(sites[i] - 1, "jz")?
                    } else {
                        next.0
                    };
                    code.push(AsmNode::inst("jz", [dst.into()]));
                }
                code.extend_from_slice(if false_arm { no } else { yes });
                if half == 0 || i + 1 < arms.len() {
                    code.push(AsmNode::inst("jmp", [exit.into()]))
                }
            }
        }
        Some((end, code))
    }
}

impl AsmBlock {
    fn share_comparisons(&mut self, mode: Comparison) {
        use Comparison::*;
        if self.policy != Policy::Full
            || !matches!(self.nodes.first(),Some(AsmNode::Label(l)) if l.starts_with("CODE_"))
        {
            return;
        }
        let nodes = &self.nodes;
        let Some(flow) = Flow::new(nodes) else { return };
        let mut edits = Vec::new();
        let mut skip = 0;
        for (i, n) in nodes.iter().enumerate() {
            if i < skip || !test(n) {
                continue;
            }
            let Some(sites) = flow.comparisons(nodes, i) else {
                continue;
            };
            let live = matches!(
                mode,
                Live | Both | SavedLive | SplitLive | ReverseLive | StackLive
            );
            let first = if live {
                let Some(at) = producers(nodes, i) else {
                    continue;
                };
                Some(at)
            } else {
                None
            };
            let stack = matches!(mode, Stack | StackLive);
            let flags = stack || matches!(mode, Flags | Both | Saved | SavedLive);
            let save =
                flags && !stack && (matches!(mode, Saved | SavedLive) || !flow.scratch(nodes, i));
            let mut prefix = vec![];
            if !live {
                prefix.extend_from_slice(&nodes[i + 2..i + 4])
            }
            let split = if matches!(mode, Split | SplitLive | Reverse | ReverseLive) {
                let Some((end, code)) =
                    flow.split(nodes, i, &sites, matches!(mode, Reverse | ReverseLive))
                else {
                    continue;
                };
                prefix.extend_from_slice(&nodes[i + 4..i + 6]);
                prefix.extend(code);
                Some(end)
            } else {
                None
            };
            if flags {
                prefix.extend_from_slice(&nodes[i + 4..i + 6]);
                if save {
                    prefix.push(AsmNode::inst("push", ["eax".into()]))
                }
                prefix.push(AsmNode::inst(if stack { "pushfd" } else { "lahf" }, []));
            }
            skip = split.unwrap_or(sites.last().unwrap() + 4);
            edits.push((i, first, sites, prefix, flags, save, split));
        }
        for (start, first, sites, prefix, flags, save, split) in edits.into_iter().rev() {
            if let Some(at) = first {
                for pc in [at, start - 1] {
                    if let AsmNode::Instruction { mnemonic, .. } = &mut self.nodes[pc] {
                        *mnemonic = "fst".into()
                    }
                }
            }
            if let Some(end) = split {
                self.nodes.splice(start..end, prefix);
                continue;
            }
            for at in sites.into_iter().rev() {
                let mut replacement = vec![];
                if flags {
                    // TEST and FUCOMIP both clear OF. SAHF restores all
                    // remaining arithmetic flags, including PF for NaNs.
                    replacement.push(AsmNode::inst(
                        if matches!(mode, Stack | StackLive) {
                            "popfd"
                        } else {
                            "sahf"
                        },
                        [],
                    ));
                    if save {
                        replacement.push(AsmNode::inst("pop", ["eax".into()]))
                    }
                }
                self.nodes
                    .splice(at..at + if flags { 4 } else { 2 }, replacement);
            }
            self.nodes.splice(start..start, prefix);
        }
    }
}

impl AsmProgram {
    pub(crate) fn share_comparisons(&mut self, mode: Comparison) {
        for b in &mut self.blocks {
            b.share_comparisons(mode);
        }
    }
}

// SPEC.md §130 – Delade jämförelser över förgreningar
#[cfg(test)]
mod tests {
    use super::*;
    use Comparison::*;

    const SCRIPT: &str = "CODE_BRANCH_node:
    fld dword [ecx+4]
    fstp dword [edx-4]
    fld dword [ecx+8]
    fabs
    fstp dword [edx+0]
    test byte [esi+1], 2
    jz .next
    fld dword [edx-4]
    fld dword [edx+0]
    fucomip st0, st1
    fstp st0
    jb .negative
    fld1
    jmp .done
.negative:
    fldz
.done:
    jmp .end
.next:
    fld dword [edx-4]
    fld dword [edx+0]
    fucomip st0, st1
    fstp st0
    jb .small
    fld dword [edx-4]
    jmp .end
.small:
    fld dword [edx+0]
.end:
    ret";

    fn block(s: &str) -> AsmBlock {
        let mut b = AsmBlock::new(Policy::Full);
        crate::export::templates::emit(&mut b, s);
        b
    }

    fn unchanged(s: &str, modes: &[Comparison]) {
        let base = block(s);
        for &mode in modes {
            let mut b = base.clone();
            b.share_comparisons(mode);
            assert_eq!(b, base, "{s}");
        }
    }

    fn count(b: &AsmBlock, mnemonic: &str) -> usize {
        b.nodes
            .iter()
            .filter(|n| ins(n).is_some_and(|(op, _)| op == mnemonic))
            .count()
    }

    #[test]
    fn selector_entries_and_effects_are_closed() {
        for s in [
            SCRIPT.replace("    jmp .end\n.next:", "    fldz\n.next:"),
            SCRIPT.replace("    fld1", "    jz .next\n    fld1"),
            SCRIPT.replace("    jz .next", "    jz .next\n    call helper"),
            SCRIPT.replacen("    fld dword [edx-4]", "    fld dword [edx-8]", 1),
            SCRIPT.replace("[edx-4]", "[edx+eax*4]"),
            SCRIPT.replace("[edx-4]", "[edx4]"),
            SCRIPT.replace("    fld1", "    jz CODE_BRANCH_node.next\n    fld1"),
            SCRIPT.replace("[edx-4]", "[edx+4-$]"),
            SCRIPT.replace("byte [esi+1]", "byte [esp+4]"),
            SCRIPT.replace("CODE_BRANCH", "VMOP_BRANCH"),
        ] {
            unchanged(&s, &[Loads, Flags, Live, Both, Stack, Split, ReverseLive]);
        }
        for policy in [Policy::Frozen, Policy::SizeOnly] {
            let mut b = block(SCRIPT);
            b.policy = policy;
            let base = b.clone();
            b.share_comparisons(Both);
            assert_eq!(b, base);
        }
    }

    #[test]
    fn preserve_visible_words_and_original_peak_with_six_incoming_signals() {
        // Two producers above six live values. Neither a third push nor
        // an alternative entry into the second expression is allowed.
        let mut b = block(SCRIPT);
        b.share_comparisons(Both);
        assert_eq!(count(&b, "fst"), 2);
        assert_eq!(count(&b, "fucomip"), 1);
        assert_eq!(count(&b, "fld"), 4); // two producers and two arm reads
        assert_eq!(count(&b, "push"), 0);
        for changed in [
            SCRIPT.replace("    fabs", "    fld1\n    faddp st1, st0"),
            SCRIPT.replace("    fabs", "    fxch st1"),
            SCRIPT.replace("    fabs", ".alt:\n    fabs"),
            SCRIPT.replace("[edx-4]", "[edx+0]"),
            SCRIPT.replace("    fabs", "    mov edx, eax"),
        ] {
            unchanged(&changed, &[Live, Both, SplitLive, StackLive]);
        }
    }

    #[test]
    fn a_live_ah_requires_one_balanced_save_on_every_path() {
        for next in [
            "mov ah, al",
            "mov ecx, eax",
            "mov edx, [edi+eax*4]",
            "call helper",
            "jmp .before",
        ] {
            let s = SCRIPT
                .replace("    fld1", &format!("    {next}\n    fld1"))
                .replace("CODE_BRANCH_node:", "CODE_BRANCH_node:\n.before:");
            let mut b = block(&s);
            b.share_comparisons(Flags);
            assert_eq!(count(&b, "push"), 1);
            assert_eq!(count(&b, "pop"), 2);
            for (pc, node) in b.nodes.iter().enumerate() {
                if *node == AsmNode::inst("sahf", []) {
                    assert_eq!(b.nodes[pc + 1], AsmNode::inst("pop", ["eax".into()]));
                }
            }
        }
        let mut b = block(SCRIPT);
        b.share_comparisons(Stack);
        assert_eq!(count(&b, "pushfd"), 1);
        assert_eq!(count(&b, "popfd"), 2);
    }

    #[test]
    fn comparison_first_needs_private_arms_and_dead_join_flags() {
        for mode in [Split, Reverse, SplitLive, ReverseLive] {
            let mut b = block(SCRIPT);
            b.share_comparisons(mode);
            assert_eq!(count(&b, "test"), 2);
            assert_eq!(count(&b, "fucomip"), 1);
            assert_eq!(count(&b, "sahf"), 0);
        }
        for s in [
            SCRIPT.replace("    ret", "    jb .end\n    ret"),
            SCRIPT.replace("    fld1", "    fcmovb st0, st1"),
            SCRIPT.replace("    fld1", "    jmp .small"),
            SCRIPT.replace("CODE_BRANCH_node:", "CODE_BRANCH_node:\n    jz .negative"),
        ] {
            unchanged(&s, &[Split, SplitLive, Reverse, ReverseLive]);
        }
    }
}
