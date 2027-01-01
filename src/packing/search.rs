//! Build the whole size search before the first PCM render. Only the final
//! ordered pass can accept a player for publication.
use super::link;
#[cfg(test)]
use super::{dsp, inline, sections};
use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
};

pub(super) trait Engine {
    fn build(&mut self, name: &str, source: &str) -> Result<Vec<u8>, String>;
    fn verify(&mut self, source: &str, reference: bool) -> Result<bool, String>;
    #[cfg(test)]
    fn preprocess(&mut self, source: &str) -> Result<String, String>;
    fn cancelled(&self) -> bool;
    fn link_trials(&self) -> bool {
        true
    }
    fn verify_all(&self) -> bool {
        false
    }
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
        let key = if self.engine.verify_all() {
            trial.source.as_ref()
        } else {
            renderer(&trial.source)
        };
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
                let reason = status
                    .err()
                    .unwrap_or_else(|| "Invalid audio stream".into());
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

    // Give the stable Float32 path all layouts even when a smaller,
    // speculative precision candidate later fails its audio comparison.
    #[cfg(test)]
    fn refine_links(&mut self, trials: &mut Vec<Trial>) -> Result<(), String> {
        let ordinary = trials
            .iter()
            .filter(|t| {
                !t.name.starts_with("precision-")
                    && !t.name.ends_with("-product")
                    && !t.name.ends_with("-round")
            })
            .min_by_key(|t| t.size())
            .cloned();
        let smallest = trials.iter().min_by_key(|t| t.size()).cloned();
        let Some(seed) = ordinary.or_else(|| smallest.clone()) else {
            return Ok(());
        };
        if link::marked(&seed.source) {
            return Ok(());
        }
        let mut layouts = sections::layouts(&seed.source);
        let mut jobs = Vec::new();
        for (i, (layout, _)) in layouts.iter().enumerate() {
            for &settings in link::TRIALS {
                if *layout == "native" && settings == "INSTANT 4 0" {
                    continue;
                }
                jobs.push((i, settings, seed.name.clone()));
            }
        }
        // Limit speculative costs: distinct link flags require distinct
        // packed audio checks, including on an invalid precision variant.
        if let Some(alt) = &smallest
            && alt.source != seed.source
            && !link::marked(&alt.source)
        {
            jobs.push((layouts.len(), "FAST 64 1000", alt.name.clone()));
            layouts.push(("native", alt.source.to_string()));
        }
        // Keep every previous trial ahead of the new ones on ties. At most
        // three additional sources with five links each: 32 + 15 <= 48.
        self.update("DSP", &seed.name, 0, None)?;
        for (kind, source) in dsp::variants(&seed.source, &|| self.engine.cancelled()) {
            let name = format!("{}+{kind}", seed.name);
            for (layout, asm) in sections::layouts(&source) {
                let i = layouts.len();
                jobs.push((i, "FAST 64 1000", name.clone()));
                if layout == "data" {
                    jobs.push((i, "FAST 64 100", name.clone()));
                }
                layouts.push((layout, asm));
            }
        }
        let total = jobs.len();
        for (idx, (i, settings, name)) in jobs.into_iter().enumerate() {
            let (layout, asm) = &layouts[i];
            let name = format!("{name}+{layout}-{}", settings.replace(' ', "-"));
            let source = link::annotate(asm, layout, settings);
            if let Some(trial) = self.build(name, source, idx, Some(total))? {
                trials.push(trial);
            }
        }
        Ok(())
    }

    // Keep the existing refinement seed and tie order. Try just two link
    // settings for each eligible layout of the new operand candidate.
    #[cfg(test)]
    fn refine_operands(&mut self, trials: &mut Vec<Trial>) -> Result<(), String> {
        let Some(seed) = trials.iter().min_by_key(|t| t.size()).cloned() else {
            return Ok(());
        };
        let layouts = sections::layouts(&seed.source);
        let total = 2 * layouts.len();
        for (i, (layout, asm)) in layouts.iter().enumerate() {
            for (j, settings) in ["FAST 64 1000", "SLOW 64 0"].into_iter().enumerate() {
                let name = format!("{}+{layout}-{}", seed.name, settings.replace(' ', "-"));
                let source = link::annotate(asm, layout, settings);
                if let Some(trial) = self.build(name, source, 2 * i + j, Some(total))? {
                    trials.push(trial);
                }
            }
        }
        Ok(())
    }

    fn finish(&mut self, reference: &Trial, trials: &[Trial]) -> Result<Trial, String> {
        let all = self.engine.verify_all();
        let mut seen = HashSet::new();
        let mut order: Vec<_> = trials
            .iter()
            .filter(|t| {
                (all || t.size() < reference.size())
                    && t.source != reference.source
                    && seen.insert(t.source.as_ref())
            })
            .collect();
        order.sort_by_key(|t| t.size());
        self.verify(reference, 1, 1)?;
        let mut winner = reference;
        for (i, t) in order.iter().enumerate() {
            if self.verify(t, i + 1, order.len())? && t.size() < winner.size() {
                winner = t;
                if !all {
                    break;
                }
            }
        }
        Ok(winner.clone())
    }

    /// Probe each target against the same base. Follow sizes only. A second
    /// path keeps alternatives available if the cheapest probe changes PCM.
    #[cfg(test)]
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
        for start in 0..=usize::from(probes.len() >= 3) {
            let mut parent = probes[start].1.clone();
            for (i, (target, _)) in probes.iter().enumerate().skip(start + 1) {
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
                    if t.size() < parent.size() {
                        parent = t.clone();
                    }
                    trials.push(t);
                }
            }
        }
        Ok(())
    }

    /// Alternate between both winners, starting with the smaller one,
    /// plus (when different) the reference with full metadata.
    #[cfg(test)]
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

/// Rank final writer output. Once emitted, a player is opaque to optimizers.
/// Link settings are metadata and never change the instruction stream.
pub(super) fn rank_programs(
    engine: &mut impl Engine,
    candidates: Vec<(String, String)>,
    budget: usize,
) -> Result<(String, String, Vec<u8>), String> {
    let mut search = Search {
        engine,
        remaining: budget,
        built: HashMap::new(),
        verified: HashMap::new(),
        best: None,
    };
    let mut trials = Vec::new();
    // Keep comparison probes out of the ordinary INSTANT seed selection.
    let (mut comparisons, candidates): (Vec<_>, Vec<_>) = candidates
        .into_iter()
        .partition(|(name, _)| name.starts_with("vm-math-") && name.contains("-legacy-"));
    let total = candidates.len();
    for (index, (name, source)) in candidates.into_iter().enumerate() {
        if search.built.contains_key(source.as_str()) {
            continue;
        }
        if name.ends_with("-short-immediate") {
            if search.remaining == 0 {
                continue;
            }
            search.remaining -= 1;
        }
        if let Some(trial) = search.build(name, source, index, Some(total))? {
            trials.push(trial);
        }
    }
    let reference = trials.first().ok_or("Missing strict player")?.clone();
    // A saved player may already specify non-default linker flags.
    // Keep its exact metadata and never stack two link annotations.
    if search.engine.link_trials() && !link::marked(&reference.source) {
        let seed = trials
            .iter()
            .filter(|t| !t.name.starts_with("precision-") && !t.name.ends_with("-short-immediate"))
            .min_by_key(|t| t.size())
            .unwrap_or(&reference)
            .clone();
        let ordinary_builds = search.built.len();
        // The smallest INSTANT build need not give the best FAST result.
        // Refine the best seed in each addressing family independently.
        let absolute = trials.iter().any(|t| t.name.contains("-absolute-"));
        let peer_seed = absolute
            .then(|| {
                trials
                    .iter()
                    .filter(|t| {
                        t.name.contains("-absolute-") != seed.name.contains("-absolute-")
                            && !t.name.ends_with("-short-immediate")
                    })
                    .min_by_key(|t| t.size())
                    .cloned()
            })
            .flatten();
        let alternative = trials.iter().min_by_key(|t| t.size()).cloned();
        for seed in std::iter::once(&seed).chain(peer_seed.as_ref()) {
            let (layout, body) = if seed.name.ends_with("+data") {
                ("data", link::unannotated(&seed.source))
            } else {
                ("native", &*seed.source)
            };
            for (i, &settings) in link::TRIALS.iter().enumerate().skip(1) {
                let name = format!("{}+{layout}-{}", seed.name, settings.replace(' ', "-"));
                let source = link::annotate(body, layout, settings);
                if let Some(trial) = search.build(name, source, i, Some(link::TRIALS.len()))? {
                    trials.push(trial);
                }
            }
            let peer = if let Some(base) = seed.name.strip_suffix("+data") {
                (base.to_owned(), "native")
            } else {
                (format!("{}+data", seed.name), "data")
            };
            if let Some(other) = trials.iter().find(|t| t.name == peer.0) {
                let source =
                    link::annotate(link::unannotated(&other.source), peer.1, "FAST 64 1000");
                if let Some(trial) =
                    search.build(format!("{}-FAST-64-1000", peer.0), source, 0, Some(1))?
                {
                    trials.push(trial);
                }
            }
        }
        if let Some(alt) = alternative
            && alt.source != seed.source
        {
            let source = link::annotate(&alt.source, "native", "FAST 64 1000");
            if let Some(trial) = search.build(
                format!("{}+native-FAST-64-1000", alt.name),
                source,
                0,
                Some(1),
            )? {
                trials.push(trial);
            }
        }
        // Keep earlier families ahead of the optional slot permutation.
        // Count distinct attempts, including failed links, across both seeds.
        comparisons.sort_by_key(|(name, _)| name.contains("-mono-address-"));
        for (name, body) in comparisons {
            if search.built.len() - ordinary_builds >= 48 {
                break;
            }
            if !name.ends_with("+data") {
                continue;
            }
            let source = link::annotate(link::unannotated(&body), "data", "FAST 64 1000");
            if !search.built.contains_key(source.as_str())
                && let Some(trial) =
                    search.build(format!("{name}-FAST-64-1000"), source, 0, Some(1))?
            {
                trials.push(trial);
            }
        }
    }
    let winner = search.finish(&reference, &trials)?;
    search.update("Verifierad", &winner.name, 1, Some(1))?;
    Ok((winner.name, winner.source.to_string(), winner.exe.to_vec()))
}

#[cfg(test)]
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
    let mut dsp = Vec::new();
    // A duplicate must never rename or displace an ordinary search seed.
    let (extra, candidates): (Vec<_>, Vec<_>) = candidates
        .into_iter()
        .partition(|(name, _)| name.starts_with("operands"));
    let total = candidates.len();
    for (i, (name, source)) in candidates.into_iter().enumerate() {
        let separate = name.starts_with("dsp-") || name.starts_with("precision-");
        if let Some(t) = search.build(name, source, i, Some(total))? {
            if separate {
                dsp.push(t);
            } else {
                bases.push(t);
            }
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
    if budget > 0 {
        // Keep both structures available even if a provisional leader later
        // fails PCM verification. The budget counts builds, not renders.
        let before = bases.iter().min_by_key(|t| t.size()).unwrap_or(reference);
        let after = trials[bases.len()..]
            .iter()
            .min_by_key(|t| t.size())
            .unwrap_or(reference);
        let first = if after.size() < before.size() {
            after
        } else {
            before
        };
        let extras = search.extras(&[first, before, after, reference])?;
        trials.extend(extras);
    }
    // Keep the existing inline and extra-budget seeds unchanged. DSP trials
    // have their own bounded search and participate in the same PCM ranking.
    trials.extend(dsp);
    if search.engine.link_trials() {
        search.refine_links(&mut trials)?;
    }
    let mut operands = Vec::new();
    let total = extra.len();
    for (i, (name, source)) in extra.into_iter().enumerate() {
        if !search.built.contains_key(source.as_str())
            && let Some(t) = search.build(name, source, i, Some(total))?
        {
            operands.push(t);
        }
    }
    if search.engine.link_trials() {
        search.refine_operands(&mut operands)?;
    }
    trials.extend(operands);
    let winner = search.finish(reference, &trials)?;
    search.update("Verifierad", &winner.name, 1, Some(1))?;
    Ok((winner.name, winner.source.to_string(), winner.exe.to_vec()))
}

#[cfg(test)]
mod tests {
    use super::*;

    // SPEC.md §51.1 – Kandidater och säkerhet
    #[test]
    fn smaller_operand_trial_must_pass_audio_and_preserve_existing_choices() {
        for (candidate, bytes, expected) in [
            ("operands-bad", 10, "compact"),
            ("operands", 20, "compact"),
            ("operands", 10, "operands"),
            ("operands", 0, "compact"),
        ] {
            let mut bench = Bench::default();
            bench.sizes.insert("compact", 20);
            bench.sizes.insert(candidate, bytes);
            let input = ["ref", "compact", candidate].map(|n| (n.to_owned(), n.to_owned()));
            let (winner, _, _) = run(&mut bench, input.into(), false, 0).unwrap();
            assert_eq!(winner, expected);
        }
    }

    // SPEC.md §51.1 – Kandidater och säkerhet
    #[test]
    fn operand_refinement_keeps_regular_seeds_and_has_its_own_cap() {
        let mut bench = Bench {
            links: true,
            ..Default::default()
        };
        let src = "section .data\nsequences:\n db 1\nsection .text\n ret\nnode_1:\n ret\n";
        let inputs = vec![
            ("ref".into(), "reference".into()),
            ("operands-copy".into(), src.into()),
            ("compact".into(), src.into()),
            ("operands".into(), src.replace("db 1", "db 2")),
        ];
        bench.sizes.insert("compact", 80);
        bench.sizes.insert("operands", 70);
        run(&mut bench, inputs, false, 0).unwrap();
        assert_eq!(bench.sources[src], "compact");
        assert!(
            bench
                .events
                .contains(&"build compact+both-FAST-64-1000".into())
        );
        assert_eq!(
            bench
                .events
                .iter()
                .filter(|e| e.starts_with("build operands+"))
                .count(),
            8
        );
        assert_eq!(bench.remaining, 0);
    }

    // SPEC.md §21.6 – Progress, avbrott och säker publicering
    // SPEC.md §83.2 – Gemensam ASM och en enda skrivare
    #[test]
    fn structured_budget_counts_distinct_extra_builds_only() {
        let mut bench = Bench::default();
        rank_programs(
            &mut bench,
            vec![
                ("ref".into(), "strict".into()),
                ("duplicate-short-immediate".into(), "strict".into()),
                ("trial-short-immediate".into(), "different".into()),
            ],
            100,
        )
        .unwrap();
        assert_eq!(bench.remaining, 99);
        assert_eq!(bench.sources.len(), 2);
    }

    // SPEC.md §46.2 – Begränsad länksökning
    // SPEC.md §118 – Implicita adresser i patchströmmen
    #[test]
    fn address_trial_respects_remaining_link_capacity() {
        for (count, included) in [(40, true), (41, false), (50, false)] {
            let mut bench = Bench {
                links: true,
                ..Default::default()
            };
            let mut input = vec![
                ("ref".into(), "raw".into()),
                (
                    "vm-math-legacy-mono-address-dec-inline-ret+data".into(),
                    "new".into(),
                ),
            ];
            input.extend(
                (0..count).map(|i| (format!("vm-math-legacy-{i}+data"), format!("old {i}"))),
            );
            bench.sizes.insert("vm-math-legacy-0+data-FAST-64-1000", 0);
            rank_programs(&mut bench, input, 100).unwrap();
            assert_eq!(bench.sources.len(), 1 + 48);
            assert_eq!(bench.remaining, 100);
            assert_eq!(
                bench
                    .sources
                    .values()
                    .any(|name| name.contains("-mono-address-")),
                included
            );
        }
    }

    // SPEC.md §46.2 – Begränsad länksökning
    #[test]
    fn structured_search_refines_both_data_layouts() {
        for best in ["ref", "ref+data"] {
            let mut bench = Bench {
                links: true,
                ..Default::default()
            };
            bench.sizes.insert(best, 80);
            rank_programs(
                &mut bench,
                vec![
                    ("ref".into(), "raw".into()),
                    (
                        "ref+data".into(),
                        link::annotate("split", "data", "INSTANT 4 0"),
                    ),
                ],
                100,
            )
            .unwrap();
            assert_eq!(bench.remaining, 100);
            for (layout, body) in [("native", "raw"), ("data", "split")] {
                assert!(
                    bench
                        .sources
                        .contains_key(&link::annotate(body, layout, "FAST 64 1000"))
                );
            }
        }
    }

    // SPEC.md §46.3 – Verifiering, publicering och återbygge
    #[test]
    fn prelinked_input_keeps_one_link_annotation() {
        let mut bench = Bench {
            links: true,
            ..Default::default()
        };
        let source = link::annotate("player", "data", "FAST 64 1000");
        let (_, winner, _) =
            rank_programs(&mut bench, vec![("ref".into(), source.clone())], 0).unwrap();
        assert_eq!(source, winner);
        assert_eq!(bench.sources.len(), 1);
    }

    #[derive(Default)]
    struct Bench {
        remaining: usize,
        links: bool,
        verify_all: bool,
        reference_error: bool,
        sizes: HashMap<&'static str, usize>,
        sources: HashMap<String, String>,
        events: Vec<String>,
        attempts: Vec<(usize, usize)>,
        cancelled: bool,
        record_sizes: Vec<usize>,
    }
    impl Engine for Bench {
        fn link_trials(&self) -> bool {
            self.links
        }
        fn verify_all(&self) -> bool {
            self.verify_all
        }
        fn build(&mut self, name: &str, source: &str) -> Result<Vec<u8>, String> {
            // SPEC.md §21.5 – Packa först och ljudverifiera i storleksordning
            assert!(
                !self.events.iter().any(|e| e.starts_with("verify ")),
                "built {name} after audio verification started"
            );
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
            if name == "error" || (reference && self.reference_error) {
                return Err("render error".into());
            }
            Ok(!name.contains("bad") && name.trim_end_matches("+host") != "ref-inline-common_0")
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
            remaining: usize,
            best: Option<usize>,
        ) {
            self.remaining = remaining;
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
    fn reference_failure_aborts_after_builds_before_candidate_audio() {
        let mut bench = Bench {
            reference_error: true,
            sizes: HashMap::from([("smaller", 10)]),
            ..Bench::default()
        };
        let players = vec![
            ("ref".into(), "ref".into()),
            ("smaller".into(), "smaller".into()),
        ];
        assert_eq!(
            run(&mut bench, players, false, 0).unwrap_err(),
            "ref: render error"
        );
        assert_eq!(bench.events, ["build ref", "build smaller", "verify ref"]);
        assert!(bench.record_sizes.is_empty());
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
                "build a",
                "build b",
                "build c",
                "verify ref",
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
            verify_all: true,
            sizes: bench.sizes.clone(),
            ..Bench::default()
        };
        let players: Vec<_> = ["ref", "larger", "bad", "first", "tie"]
            .into_iter()
            .map(|name| (name.to_string(), format!("asm {name}")))
            .collect();
        let winner = run(&mut bench, players.clone(), false, 0).unwrap();
        let expected = run(&mut full, players, false, 0).unwrap();
        assert_eq!(winner, expected);
        assert_eq!(winner.0, "first");
        assert_eq!(full.sources, bench.sources);
        assert_eq!(
            &full.events[5..],
            [
                "verify ref",
                "verify bad",
                "verify first",
                "verify tie",
                "verify larger"
            ]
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

    // SPEC.md §37.8 – Automatisk exportprecision
    #[test]
    fn smaller_precision_trials_require_identical_pcm() {
        let (bench, winner) = flat(&[
            ("precision-bad", 10),
            ("native", 40),
            ("precision-pc24", 30),
        ]);
        assert_eq!(winner, "precision-pc24");
        assert_eq!(bench.record_sizes, [100, 30]);
        assert_eq!(flat(&[("precision-bad", 10)]).1, "ref");
    }

    // SPEC.md §24.7 – Automatiskt urval och verifiering
    #[test]
    fn dsp_candidates_share_the_size_ranking_and_fallback() {
        let (bench, winner) = flat(&[("dsp-bad", 10), ("native", 40), ("dsp-mixed", 30)]);
        assert_eq!(winner, "dsp-mixed");
        assert_eq!(bench.record_sizes, [100, 30]);
        let (_, winner) = flat(&[("native", 40), ("dsp-bad", 10), ("dsp-tie", 40)]);
        assert_eq!(winner, "native");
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
        for (budget, expected) in [(0, 60), (1, 60), (2, 50)] {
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
            assert_eq!(bench.sources.len(), 7 + budget);
            for path in [
                "common_0+common_1",
                "common_0+common_2",
                "common_1+common_2",
            ] {
                assert!(bench.events.contains(&format!("build ref-inline-{path}")));
            }
            if budget > 0 {
                assert_eq!(bench.events[7], "build ref-inline-common_0+host");
            }
            let checks = &bench.events[7 + budget..];
            assert_eq!(&checks[..2], ["verify ref", "verify ref-inline-common_0"]);
            if budget == 2 {
                assert_eq!(asm, format!("; synthen-host: small\n{SOURCE}"));
                assert_eq!(checks.len(), 2);
            } else {
                assert_eq!(&checks[2..], ["verify ref-inline-common_1+common_2"]);
            }
        }
    }

    // SPEC.md §21.7 – Verifiering mot befintlig packning
    #[test]
    fn exhaustive_inline_and_extra_search_changes_only_the_final_checks() {
        let players = vec![("ref".to_string(), SOURCE.to_string())];
        let mut deferred = probes();
        let mut exhaustive = probes();
        exhaustive.verify_all = true;
        let winner = run(&mut deferred, players.clone(), true, 2).unwrap();
        let checked = run(&mut exhaustive, players, true, 2).unwrap();
        assert_eq!(winner, checked);
        assert_eq!(checked.0, "ref+host");
        assert_eq!(exhaustive.sources, deferred.sources);
        assert_eq!(&deferred.events[..9], &exhaustive.events[..9]);
        // Diagnostic mode checks each distinct build, including both hosts.
        assert_eq!(exhaustive.events.len(), 9 + 9);
        assert_eq!(
            &exhaustive.events[9..12],
            [
                "verify ref",
                "verify ref-inline-common_0",
                "verify ref+host",
            ]
        );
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
        assert_eq!(bench.events, ["build ref", "build ref+host", "verify ref"]);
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

    // SPEC.md §46.2 – Begränsad länksökning
    // SPEC.md §46.3 – Verifiering, publicering och återbygge
    #[test]
    fn link_choices_survive_a_smaller_invalid_seed() {
        let mut bench = Bench {
            links: true,
            ..Bench::default()
        };
        bench.sizes.extend([
            ("ref", 120),
            ("safe", 95),
            ("precision-bad", 85),
            ("precision-bad+native-FAST-64-1000", 70),
            ("safe+native-FAST-64-1000", 80),
            ("safe+native-FAST-48-100", 0),
        ]);
        let candidates = ["ref", "safe", "precision-bad"]
            .into_iter()
            .map(|n| (n.to_owned(), n.to_owned()))
            .collect();
        let (name, src, exe) = run(&mut bench, candidates, false, 0).unwrap();
        assert_eq!(name, "safe+native-FAST-64-1000");
        assert_eq!(exe.len(), 80);
        assert!(src.contains("; synthen-link: native FAST 64 1000"));
        assert!(
            bench
                .events
                .contains(&"verify precision-bad+native-FAST-64-1000".into())
        );
        assert!(bench.sources.len() <= 3 + 48);
    }

    // SPEC.md §46.3 – Verifiering, publicering och återbygge
    #[test]
    fn link_ties_keep_reference() {
        let mut bench = Bench {
            links: true,
            ..Bench::default()
        };
        let (name, src, _) = run(&mut bench, vec![("ref".into(), "ref".into())], false, 0).unwrap();
        assert_eq!((name, src), ("ref".into(), "ref".into()));
        assert!(bench.sources.len() > 1);
    }

    // SPEC.md §46.2 – Begränsad länksökning
    #[test]
    fn all_link_layouts_use_the_ordinary_seed_outside_the_extra_budget() {
        let mut bench = Bench {
            links: true,
            ..Bench::default()
        };
        bench.sizes.insert("dsp-direct-product", 80);
        let src = "section .data\nsequences:\n db 1\nsection .text\n ret\nnode_1:\n ret\n";
        let inputs = vec![
            ("ref".into(), src.into()),
            ("dsp-direct-product".into(), "alternate".into()),
        ];
        let mut baseline = Bench::default();
        baseline.sizes.clone_from(&bench.sizes);
        run(&mut baseline, inputs.clone(), false, 1000).unwrap();
        run(&mut bench, inputs, false, 1000).unwrap();
        for layout in ["native", "data", "code", "both"] {
            assert!(
                bench
                    .events
                    .contains(&format!("build ref+{layout}-FAST-64-1000"))
            );
        }
        assert!(bench.sources.len() <= baseline.sources.len() + 48);
        assert_eq!(bench.remaining, baseline.remaining);
    }

    // SPEC.md §47.1 – Generera alternativ
    // SPEC.md §47.2 – Packa och verifiera
    #[test]
    fn integrated_dsp_keeps_the_existing_link_winner_as_fallback() {
        let accesses =
            "    push eax\n    mov eax, [esp+8]\n    inc dword [edx+eax+0]\n    pop eax\n"
                .repeat(3);
        let src = format!(
            "%define OP_END 0\n%define OP_A 1\n%define OP_B 2\nsection .data\nsequences:\n db 0\npatches_data:\npatch_0:\n db OP_A\n db 2,2,2,2,2,2,2\n db OP_B\n db OP_END\npatches_end:\nsection .text\nnode_table:\n dd node_end\n dd node_1\n dd node_2\nnode_end:\n    ret\nnode_1:\n    ret\nnode_2:\n    ret\n_synthen_render:\n    ret\nkernel_1:\n{accesses}    ret 4\n"
        );
        let mut bench = Bench {
            links: true,
            ..Bench::default()
        };
        let src = src
            .replace("_synthen_render:\n", "_synthen_render:\r\n")
            .replace("node_table:\n", "node_table:\r\n");
        bench.sizes.insert("ref+both-FAST-64-1000", 81);
        bench.sizes.insert("ref+affine+both-FAST-64-1000", 81);
        let (winner, _, _) = run(&mut bench, vec![("ref".into(), src)], false, 0).unwrap();
        assert_eq!(winner, "ref+both-FAST-64-1000");
        for layout in ["native", "data", "code", "both"] {
            for kind in ["affine", "remap", "remap-affine"] {
                let name = format!("ref+{kind}+{layout}-FAST-64-1000");
                let (asm, _) = bench.sources.iter().find(|(_, n)| **n == name).unwrap();
                assert_eq!(asm.contains("lea ebp, [edx+ebp]"), kind.ends_with("affine"));
                assert_eq!(asm.contains("%define OP_A 2"), kind.starts_with("remap"));
            }
        }
        assert!(bench.sources.len() <= 1 + 48);
    }
}
