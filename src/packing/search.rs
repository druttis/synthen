//! Pack first. Only listen to candidates that can improve the incumbent or
//! determine a subsequent transformation. Keep references immutable.
use super::inline;
use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
};

pub(super) trait Engine {
    fn build(&mut self, name: &str, source: &str) -> Result<Vec<u8>, String>;
    fn verify(&mut self, source: &str, reference: bool) -> Result<bool, String>;
    fn preprocess(&mut self, source: &str) -> Result<String, String>;
    fn cancelled(&self) -> bool;
    fn progress(
        &mut self,
        stage: &str,
        name: &str,
        done: usize,
        total: Option<usize>,
        remaining: usize,
        best: Option<usize>,
    );
}

#[derive(Clone)]
struct Trial {
    name: String,
    source: Rc<str>,
    exe: Rc<[u8]>,
}

impl Trial {
    fn size(&self) -> usize {
        self.exe.len()
    }
}

struct Search<'a, E> {
    engine: &'a mut E,
    remaining: usize,
    // Preserve both the exact NASM and the linked bytes. Cache failed builds
    // too. Iteration order is always determined by the candidate list.
    built: HashMap<Rc<str>, Option<Trial>>,
    verified: HashMap<Rc<str>, bool>,
    best: Option<usize>,
}

// Host choice affects the linked size, but not the input to the PCM harness.
fn renderer(source: &str) -> &str {
    source
        .strip_prefix("; synthen-host: small\n")
        .unwrap_or(source)
}

impl<E: Engine> Search<'_, E> {
    fn update(
        &mut self,
        stage: &str,
        name: &str,
        done: usize,
        total: Option<usize>,
    ) -> Result<(), String> {
        if self.engine.cancelled() {
            return Err("Avbruten".into());
        }
        self.engine
            .progress(stage, name, done, total, self.remaining, self.best);
        Ok(())
    }

    fn build(
        &mut self,
        name: String,
        source: String,
        done: usize,
        total: Option<usize>,
    ) -> Result<Option<Trial>, String> {
        if let Some(result) = self.built.get(source.as_str()) {
            return Ok(result.clone());
        }
        self.update("Packning", &name, done, total)?;
        let source: Rc<str> = source.into();
        let raw = self.engine.build(&name, &source).and_then(|exe| {
            if exe.is_empty() {
                Err("Empty executable".to_string())
            } else {
                Ok(exe)
            }
        });
        let result = match raw {
            Ok(exe) => {
                self.update(
                    "Packad",
                    &format!("{name} ({} byte)", exe.len()),
                    done + 1,
                    total,
                )?;
                Some(Trial {
                    name,
                    source: source.clone(),
                    exe: exe.into(),
                })
            }
            Err(e) if self.built.is_empty() => return Err(format!("{name}: {e}")),
            Err(e) => {
                self.update("Underkänd", &format!("{name}: {e}"), done, total)?;
                None
            }
        };
        self.built.insert(source, result.clone());
        Ok(result)
    }

    fn verify(&mut self, trial: &Trial, position: usize, total: usize) -> Result<bool, String> {
        let key = renderer(&trial.source);
        if let Some(&ok) = self.verified.get(key) {
            if ok {
                self.accept(trial, position, total)?;
            }
            return Ok(ok);
        }
        self.update("Ljudkontroll", &trial.name, position, Some(total))?;
        let reference = self.best.is_none();
        let valid = match self.engine.verify(&trial.source, reference) {
            Ok(true) => true,
            status => {
                let reason = status.err().unwrap_or_else(|| "PCM mismatch".into());
                let message = format!("{}: {reason}", trial.name);
                if reference {
                    return Err(message);
                }
                self.update("Underkänd", &message, position, Some(total))?;
                false
            }
        };
        if valid {
            self.accept(trial, position, total)?;
        }
        let source = if key.len() == trial.source.len() {
            trial.source.clone()
        } else {
            Rc::from(key)
        };
        self.verified.insert(source, valid);
        Ok(valid)
    }

    fn accept(&mut self, trial: &Trial, position: usize, total: usize) -> Result<(), String> {
        if self.best.is_none_or(|size| trial.size() < size) {
            self.best = Some(trial.size());
            self.update("Verifierad", &trial.name, position, Some(total))?;
        }
        Ok(())
    }

    fn smallest(&mut self, trials: &[Trial], limit: usize) -> Result<Option<Trial>, String> {
        let mut order: Vec<_> = trials.iter().filter(|t| t.size() < limit).collect();
        order.sort_by_key(|t| t.size());
        for (i, t) in order.iter().enumerate() {
            if self.verify(t, i + 1, order.len())? {
                return Ok(Some((*t).clone()));
            }
        }
        Ok(None)
    }

    /// Probe each target against the same base. Smaller probes suggest an
    /// order for further experiments, but only verified code is expanded.
    fn inline_group(
        &mut self,
        base: &Trial,
        source: &str,
        trials: &mut Vec<Trial>,
    ) -> Result<(), String> {
        let targets = inline::targets(source);
        let mut probes = Vec::new();
        for (i, &target) in targets.iter().enumerate() {
            let name = format!("{}-inline-{target}", base.name);
            let text = match inline::expand(source, target) {
                Ok(text) => text,
                Err(reason) => {
                    self.update(
                        "Överhoppad",
                        &format!("{name}: {reason}"),
                        i,
                        Some(targets.len()),
                    )?;
                    continue;
                }
            };
            if let Some(t) = self.build(name, text, i, Some(targets.len()))? {
                if t.size() < base.size() {
                    probes.push((target, t.clone()));
                }
                trials.push(t);
            }
        }
        if probes.len() < 2 {
            return Ok(());
        }
        probes.sort_by_key(|(_, t)| t.size());
        let mut current: Option<Trial> = None;
        for (i, (target, trial)) in probes.iter().enumerate() {
            // The final probe does not select a parent for a later build.
            let last = i + 1 == probes.len();
            if let Some(parent) = &current {
                let name = format!("{}+{target}", parent.name);
                let text = match inline::expand(&parent.source, target) {
                    Ok(text) => text,
                    Err(reason) => {
                        self.update(
                            "Överhoppad",
                            &format!("{name}: {reason}"),
                            i,
                            Some(probes.len()),
                        )?;
                        continue;
                    }
                };
                if let Some(t) = self.build(name, text, i, Some(probes.len()))? {
                    if !last && t.size() < parent.size() && self.verify(&t, 1, 1)? {
                        current = Some(t.clone());
                    }
                    trials.push(t);
                }
            } else if !last && self.verify(trial, i + 1, probes.len())? {
                current = Some(trial.clone());
            }
        }
        Ok(())
    }

    /// Alternate between both winners, starting with the smaller one,
    /// plus (when different) the reference with full metadata.
    fn extras(&mut self, seeds: &[&Trial]) -> Result<Vec<Trial>, String> {
        let mut seen = HashSet::new();
        let mut families = Vec::new();
        for &seed in seeds {
            if !seen.insert(seed.source.as_ref()) {
                continue;
            }
            self.update("Varianter", &seed.name, 0, None)?;
            match crate::export::size_variants(&seed.source) {
                Ok(list) => families.push((&seed.name, list.into_iter())),
                Err(e) => self.update("Överhoppad", &format!("{}: {e}", seed.name), 0, None)?,
            }
        }
        let mut todo = Vec::new();
        let mut pending = HashSet::new();
        while todo.len() < self.remaining {
            let start = todo.len();
            for (base, variants) in &mut families {
                for (suffix, source) in variants.by_ref() {
                    if self.built.contains_key(source.as_str()) || !pending.insert(source.clone()) {
                        continue;
                    }
                    todo.push((format!("{base}+{suffix}"), source));
                    break;
                }
                if todo.len() == self.remaining {
                    break;
                }
            }
            if todo.len() == start {
                break;
            }
        }
        let total = todo.len();
        let mut trials = Vec::new();
        for (i, (name, source)) in todo.into_iter().enumerate() {
            self.remaining -= 1;
            if let Some(t) = self.build(name, source, i, Some(total))? {
                trials.push(t);
            }
        }
        Ok(trials)
    }
}

pub(super) fn run(
    engine: &mut impl Engine,
    candidates: Vec<(String, String)>,
    inline: bool,
    budget: usize,
) -> Result<(String, String, Vec<u8>), String> {
    let mut search = Search {
        engine,
        remaining: budget,
        built: HashMap::new(),
        verified: HashMap::new(),
        best: None,
    };
    let mut bases = Vec::new();
    let total = candidates.len();
    for (i, (name, source)) in candidates.into_iter().enumerate() {
        if let Some(t) = search.build(name, source, i, Some(total))? {
            if i == 0 {
                search.verify(&t, 1, 1)?;
            }
            bases.push(t);
        }
    }
    let reference = bases.first().ok_or("Missing reference")?;
    let mut trials = bases.clone();
    if inline {
        let mut seen = HashSet::new();
        for (i, base) in bases.iter().enumerate() {
            search.update("Förbehandling", &base.name, i, Some(bases.len()))?;
            let active = search
                .engine
                .preprocess(&base.source)
                .and_then(|s| inline::normalize(&base.source, &s));
            match active {
                Ok(text) => {
                    if !seen.contains(&text) {
                        search.inline_group(base, &text, &mut trials)?;
                        seen.insert(text);
                    }
                }
                Err(e) => search.update(
                    "Överhoppad",
                    &format!("{}: {e}", base.name),
                    i,
                    Some(bases.len()),
                )?,
            }
        }
    }
    let mut winner = search
        .smallest(&trials, reference.size())?
        .unwrap_or_else(|| reference.clone());
    if budget > 0 {
        let before = search.smallest(&bases, reference.size())?;
        // A larger inlined player may pack better with a different host or
        // layout. Keep the two classes separate until both have had a turn.
        let after = if budget > 1 {
            search.smallest(&trials[bases.len()..], usize::MAX)?
        } else {
            None
        };
        let extra = search.extras(&[
            &winner,
            before.as_ref().unwrap_or(reference),
            after.as_ref().unwrap_or(reference),
            reference,
        ])?;
        if let Some(better) = search.smallest(&extra, winner.size())? {
            winner = better;
        }
    }
    search.update("Verifierad", &winner.name, 1, Some(1))?;
    Ok((winner.name, winner.source.to_string(), winner.exe.to_vec()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Bench {
        sizes: HashMap<&'static str, usize>,
        sources: HashMap<String, String>,
        events: Vec<String>,
        attempts: Vec<(usize, usize)>,
        cancelled: bool,
        record_sizes: Vec<usize>,
    }
    impl Engine for Bench {
        fn build(&mut self, name: &str, source: &str) -> Result<Vec<u8>, String> {
            self.events.push(format!("build {name}"));
            assert!(self.sources.insert(source.into(), name.into()).is_none());
            let bytes = self.sizes.get(name).copied().unwrap_or(100);
            if bytes == 0 {
                Err("link error".into())
            } else {
                Ok(vec![name.as_bytes()[0]; bytes])
            }
        }
        fn verify(&mut self, source: &str, reference: bool) -> Result<bool, String> {
            let name = &self.sources[source];
            assert_eq!(reference, name == "ref");
            self.events.push(format!("verify {name}"));
            if name == "error" {
                return Err("render error".into());
            }
            Ok(!name.contains("bad") && name != "ref-inline-common_0")
        }
        fn preprocess(&mut self, source: &str) -> Result<String, String> {
            Ok(source.split_once("section .text").unwrap().1.to_owned())
        }
        fn cancelled(&self) -> bool {
            self.cancelled
        }
        fn progress(
            &mut self,
            stage: &str,
            _: &str,
            done: usize,
            total: Option<usize>,
            _: usize,
            best: Option<usize>,
        ) {
            if stage == "Ljudkontroll" {
                self.attempts.push((done, total.unwrap()));
            }
            if let Some(size) = best
                && self.record_sizes.last() != Some(&size)
            {
                self.record_sizes.push(size);
            }
        }
    }

    fn flat(variants: &[(&'static str, usize)]) -> (Bench, String) {
        let mut bench = Bench {
            sizes: variants.iter().copied().collect(),
            ..Bench::default()
        };
        let mut players = vec![("ref".to_string(), "ref".to_string())];
        players.extend(
            variants
                .iter()
                .map(|(name, _)| (name.to_string(), name.to_string())),
        );
        let (name, asm, exe) = run(&mut bench, players, false, 0).unwrap();
        assert_eq!(asm, name);
        assert_eq!(
            exe,
            vec![name.as_bytes()[0]; *bench.sizes.get(name.as_str()).unwrap_or(&100)]
        );
        (bench, name)
    }

    // SPEC.md §21.5 – Packa först och ljudverifiera i storleksordning
    #[test]
    fn only_verify_the_smallest_after_all_builds() {
        let (bench, winner) = flat(&[("a", 90), ("b", 60), ("c", 80)]);
        assert_eq!(winner, "b");
        assert_eq!(
            bench.events,
            [
                "build ref",
                "verify ref",
                "build a",
                "build b",
                "build c",
                "verify b"
            ]
        );
        assert_eq!(bench.attempts, [(1, 1), (1, 3)]);
    }

    // SPEC.md §21.7 – Verifiering mot befintlig packning
    #[test]
    fn deferred_and_exhaustive_checks_choose_the_same_pair() {
        let mut bench = Bench {
            sizes: HashMap::from([("larger", 80), ("bad", 10), ("first", 40), ("tie", 40)]),
            ..Bench::default()
        };
        let mut full = Bench {
            sizes: bench.sizes.clone(),
            ..Bench::default()
        };
        let players: Vec<_> = ["ref", "larger", "bad", "first", "tie"]
            .into_iter()
            .map(|name| (name.to_string(), format!("asm {name}")))
            .collect();
        let winner = run(&mut bench, players.clone(), false, 0).unwrap();
        let expected = players
            .into_iter()
            .filter_map(|(name, source)| {
                let exe = full.build(&name, &source).unwrap();
                full.verify(&source, name == "ref")
                    .unwrap()
                    .then_some((name, source, exe))
            })
            .min_by_key(|(_, _, exe)| exe.len())
            .unwrap();
        assert_eq!(winner, expected);
        assert_eq!(full.sources, bench.sources);
        assert_eq!(
            full.events
                .iter()
                .filter(|s| s.starts_with("verify "))
                .count(),
            5
        );
        assert_eq!(bench.attempts.len(), 3);
        assert_eq!(bench.record_sizes, [100, 40]);
    }

    // SPEC.md §21.5 – Packa först och ljudverifiera i storleksordning
    #[test]
    fn reject_errors_and_try_same_size_before_larger_candidate() {
        let (bench, winner) = flat(&[
            ("link", 0),
            ("medium", 90),
            ("error", 3),
            ("bad", 4),
            ("good", 4),
        ]);
        assert_eq!(winner, "good");
        assert_eq!(bench.attempts, [(1, 1), (1, 4), (2, 4), (3, 4)]);
        assert!(bench.events.ends_with(&[
            "verify error".to_string(),
            "verify bad".into(),
            "verify good".into()
        ]));
    }

    // SPEC.md §21.5 – Packa först och ljudverifiera i storleksordning
    #[test]
    fn keep_reference_when_tied_or_all_rejected() {
        for (candidates, count) in [
            (&[("equal", 100), ("large", 150)], 1),
            (&[("bad", 1), ("bad2", 4)], 3),
        ] {
            let (bench, winner) = flat(candidates);
            assert_eq!(winner, "ref");
            assert_eq!(bench.attempts.len(), count);
        }
    }

    const SOURCE: &str = "%define SAMPLE_RATE 48000\n%define SONG_SAMPLES 100\nsection .text\n_synthen_render:\n call common_0\n call common_1\n call common_2\n ret\ncommon_0:\n inc eax\n ret\ncommon_1:\n inc ebx\n ret\ncommon_2:\n inc ecx\n ret\n";
    fn probes() -> Bench {
        Bench {
            sizes: HashMap::from([
                ("ref-inline-common_0", 5),
                ("ref-inline-common_1", 80),
                ("ref-inline-common_2", 90),
                ("ref-inline-common_1+common_2", 60),
                ("ref-inline-common_1+common_2+host", 59),
                ("ref+host", 50),
            ]),
            ..Bench::default()
        }
    }

    // SPEC.md §21.7 – Verifiering mot befintlig packning
    #[test]
    fn bad_intermediate_does_not_prune_valid_combinations_or_original() {
        for (budget, expected) in [(0, 60), (1, 59), (2, 50)] {
            let mut bench = probes();
            let (name, asm, exe) = run(
                &mut bench,
                vec![("ref".into(), SOURCE.into())],
                true,
                budget,
            )
            .unwrap();
            assert_eq!(exe.len(), expected);
            assert_eq!(bench.sources[&asm], name);
            assert!(asm.contains("call common_0"));
            assert_eq!(bench.sources.len(), 5 + budget);
            // The three verified rendering programs and the reference cover both hosts.
            assert_eq!(bench.attempts.len(), 4);
            assert!(
                bench
                    .events
                    .contains(&"build ref-inline-common_1+common_2".into())
            );
            if budget == 2 {
                assert_eq!(asm, format!("; synthen-host: small\n{SOURCE}"));
            }
        }
    }

    // SPEC.md §21.3 – Kandidatgenerering före och efter inlining
    #[test]
    fn deduplicate_identical_builds_but_link_both_hosts() {
        let mut bench = probes();
        let candidates = vec![
            ("ref".into(), SOURCE.into()),
            ("copy".into(), SOURCE.into()),
        ];
        let (winner, _, exe) = run(&mut bench, candidates, false, 1).unwrap();
        assert_eq!(winner, "ref+host");
        assert_eq!(exe.len(), 50);
        assert_eq!(bench.record_sizes, [100, 50]);
        assert_eq!(bench.events, ["build ref", "verify ref", "build ref+host"]);
    }

    // SPEC.md §21.3 – Kandidatgenerering före och efter inlining
    #[test]
    fn larger_inlined_player_can_win_with_smaller_host() {
        let mut bench = Bench {
            sizes: HashMap::from([
                ("ref-inline-common_1", 101),
                ("ref+host", 95),
                ("ref-inline-common_1+host", 90),
            ]),
            ..Bench::default()
        };
        let player = SOURCE
            .replace(" call common_0\n", "")
            .replace(" call common_2\n", "");
        let (name, asm, exe) = run(&mut bench, vec![("ref".into(), player)], true, 2).unwrap();
        assert_eq!(name, "ref-inline-common_1+host");
        assert_eq!(exe.len(), 90);
        assert!(asm.starts_with("; synthen-host: small\n"));
        assert!(!asm.contains("call common_1"));
        assert_eq!(bench.sources.len(), 4);
        assert_eq!(bench.attempts.len(), 2);
        assert_eq!(bench.record_sizes, [100, 90]);
    }

    // SPEC.md §21.6 – Progress, avbrott och säker publicering
    #[test]
    fn cancelled_job_does_not_build_or_select_a_player() {
        let mut bench = Bench {
            cancelled: true,
            ..Bench::default()
        };
        assert!(run(&mut bench, vec![("ref".into(), SOURCE.into())], true, 2).is_err());
        assert!(bench.events.is_empty());
    }
}
