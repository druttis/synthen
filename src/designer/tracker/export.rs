use super::*;
use std::path::Path;
use synthen::{
    export::{Precision, SongAsm},
    stack::Patch,
};

fn compile_patch(
    models: &[Model],
    project: &Project,
    index: usize,
    preserve: bool,
) -> Result<Patch, String> {
    let model = models.get(index).ok_or("Missing instrument")?;
    let fx = project
        .routing_patches()
        .flatten()
        .any(|id| id.index() == index);
    let mut graph = if fx {
        let g = model.graph_for_fx()?;
        g.validate_fx()?;
        g
    } else {
        let graph = model.graph()?;
        for (track, t) in project.tracks().iter().enumerate() {
            if t.patch.index() == index {
                graph.validate_track(project.is_value(track))?;
            }
        }
        graph
    }
    .with_bpm(project.bpm());
    // Share one address-based routine when Stereo In also reads named buses.
    // Keep direct left/right reads for the ordinary single-input patch.
    if let Some(id) = model.nodes.iter().position(model::Node::is_default_stereo)
        && model.nodes.iter().any(|n| {
            n.fx_input.as_ref().is_some_and(|i| !i.mono) && n.type_id == model.nodes[id].type_id
        })
    {
        graph.set_fx_input(id, 0, false)?;
    }
    let mut patch = Patch::compile_song_graph(
        graph,
        project.sample_rate(),
        &model.editable_controls(),
        preserve,
    )?
    .with_type_ids(
        &model
            .nodes
            .iter()
            .map(|n| n.type_id.clone())
            .collect::<Vec<_>>(),
    )?;
    for (i, node) in model.nodes.iter().enumerate() {
        if let Some(definition) = node.scope_definition(project.project_code(), fx)? {
            patch.set_scope_definition(i, definition)?;
        }
    }
    Ok(patch)
}

fn write_asm(project: &Project, models: &[Model], path: &Path) -> Result<String, String> {
    if !path
        .extension()
        .is_some_and(|x| x.eq_ignore_ascii_case("asm"))
    {
        return Err("Choose an .asm output file".into());
    }
    let (voices, stolen, program) = quick_player(project, models, None)?;
    write_source(&program.render(), voices, stolen, path)
}

use synthen::export::asm::AsmProgram;
type Players = (usize, bool, Vec<(&'static str, AsmProgram)>);

fn players(
    project: &Project,
    models: &[Model],
    alternatives: Option<&mut synthen::export::CountdownAlternatives>,
    cancel: Option<&AtomicBool>,
) -> Result<Players, String> {
    synthen::export::compile_countdown_layouts(
        project,
        |i, keep| {
            if let Some(flag) = cancel {
                packing::check(flag)?;
            }
            compile_patch(models, project, i, keep)
        },
        |i| models[i].nodes.iter().any(|node| node.global),
        Precision::Extended,
        alternatives,
        cancel,
    )
}

// Use the quick player as the first packing candidate.
fn reference_index(variants: &[(&str, AsmProgram)]) -> Result<usize, String> {
    ["dec-split-inline-ret", "dec-inline-ret"]
        .into_iter()
        .find_map(|layout| variants.iter().position(|(name, _)| *name == layout))
        .ok_or_else(|| "Unable to generate countdown dispatch".into())
}

fn quick_player(
    project: &Project,
    models: &[Model],
    cancel: Option<&AtomicBool>,
) -> Result<(usize, bool, AsmProgram), String> {
    let (voices, stolen, mut variants) = players(project, models, None, cancel)?;
    let index = reference_index(&variants)?;
    Ok((voices, stolen, variants.swap_remove(index).1))
}

fn save_source(song: &SongAsm, path: &Path) -> Result<String, String> {
    write_source(&song.source, song.voices, song.stolen, path)
}

fn write_source(source: &str, voices: usize, stolen: bool, path: &Path) -> Result<String, String> {
    Model::write_document(path, source.as_bytes())?;
    let warning = if stolen {
        "WARNING: voice stolen at 16 / "
    } else {
        ""
    };
    Ok(format!(
        "{warning}Exported {} voices per track to {}",
        voices,
        path.display()
    ))
}

fn save_orders(output: &Path, name: &str, songs: &[&SongAsm]) -> Result<(), String> {
    for ((song, suffix), order) in songs
        .iter()
        .zip(["", "-frequency", "-reverse"])
        .zip(synthen::export::OpcodeOrder::ALL)
    {
        println!(
            "{}",
            save_source(song, &output.join(format!("{name}{suffix}.asm")))?
        );
        if matches!(
            name,
            "specialized" | "operands" | "stack-ir" | "stack-compact" | "vm"
        ) {
            for (layout, candidate) in song.interpreter_variants(order) {
                println!(
                    "{}",
                    save_source(
                        &candidate,
                        &output.join(format!("{name}-{layout}{suffix}.asm"))
                    )?
                );
            }
        }
    }
    Ok(())
}

use std::sync::atomic::AtomicBool;
use synthen::packing::{self, Mode, Options, Progress};

pub(super) fn run_export(
    project: &Project,
    models: &[Model],
    path: &Path,
    options: &Options,
    cancel: &AtomicBool,
    progress: impl FnMut(Progress),
) -> Result<String, String> {
    run_job(project, models, path, options, cancel, progress, false)
}

fn run_job(
    project: &Project,
    models: &[Model],
    path: &Path,
    options: &Options,
    cancel: &AtomicBool,
    mut progress: impl FnMut(Progress),
    verify_all: bool,
) -> Result<String, String> {
    let ext = if options.mode == Mode::SmallExe {
        "exe"
    } else {
        "asm"
    };
    if !path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(ext))
    {
        return Err(format!("Expected .{ext} output"));
    }
    packing::check(cancel)?;
    let status = |stage: &str| Progress {
        stage: stage.into(),
        remaining: options.budget,
        ..Progress::default()
    };
    progress(status("Export"));
    if options.mode == Mode::Quick {
        let (voices, stolen, program) = quick_player(project, models, Some(cancel))?;
        let source = program.render();
        progress(status("Sparar"));
        packing::save_asm(path, &source, cancel)?;
        return Ok(format!(
            "{}{} byte | {} voices per track\n{}",
            if stolen {
                "WARNING: voice stolen at 16 / "
            } else {
                ""
            },
            source.len(),
            voices,
            path.display()
        ));
    }
    packing::Tools::detect(options.crinkler.as_deref())?;
    let mut extra = synthen::export::CountdownAlternatives {
        compare_bases: true,
        ..Default::default()
    };
    let (_, _, mut primary) = players(project, models, Some(&mut extra), Some(cancel))?;
    primary.retain(|(layout, _)| layout.ends_with("-ret"));
    let index = reference_index(&primary)?;
    primary[..=index].rotate_right(1);
    let mut candidates: Vec<_> = primary
        .into_iter()
        .map(|(layout, program)| (format!("vm-{layout}"), program))
        .collect();
    for (prefix, layouts) in [
        ("vm-prolog-", extra.prolog),
        ("vm-loads-", extra.loads),
        ("vm-plain-", extra.plain),
        ("vm-plain-loads-", extra.plain_loads),
    ] {
        candidates.extend(
            layouts
                .into_iter()
                .map(|(layout, program)| (format!("{prefix}{layout}"), program)),
        );
    }
    candidates.extend(extra.absolute);
    candidates.extend(extra.math);
    packing::pack_programs(candidates, path, options, cancel, progress, verify_all)
}

fn pack_cli(flag: &str, args: &[String]) -> Result<(), String> {
    let [song, out, rest @ ..] = args else {
        return Err(format!(
            "Use {flag} SONG.json OUTPUT [--crinkler PATH] [--size-budget N] [--outline] [--optimize-calls] [--verify-all]"
        ));
    };
    let mut opts = Options {
        mode: if flag == "--pack-exe" {
            Mode::SmallExe
        } else {
            Mode::SmallAsm
        },
        ..Options::default()
    };
    let mut verify_all = false;
    let mut rest = rest.iter();
    while let Some(arg) = rest.next() {
        match arg.as_str() {
            "--compact" => {} // Compatibility alias for the only export precision.
            "--outline" => opts.outline = true,
            "--optimize-calls" => opts.inline = true,
            "--verify-all" => verify_all = true,
            "--crinkler" => {
                opts.crinkler = Some(rest.next().ok_or("Missing Crinkler path")?.into())
            }
            "--size-budget" => {
                opts.budget = rest
                    .next()
                    .and_then(|n| n.parse().ok())
                    .filter(|n| *n <= 1000)
                    .ok_or("Expected --size-budget 0..1000")?
            }
            _ => return Err(format!("Unknown pack option {arg}")),
        }
    }
    let input = Path::new(song);
    let output = Path::new(out);
    for file in [output.to_owned(), output.with_extension("asm")] {
        if file.exists()
            && (file.canonicalize().ok() == input.canonicalize().ok()
                || opts
                    .crinkler
                    .as_ref()
                    .is_some_and(|p| file.canonicalize().ok() == p.canonicalize().ok())
                || file.canonicalize().ok() == std::env::current_exe().ok())
        {
            return Err("Output would overwrite an input".into());
        }
    }
    let (project, models) = Tracker::load(input).map_err(|e| format!("{song}: {e}"))?;
    let start = std::time::Instant::now();
    let result = run_job(
        &project,
        &models,
        output,
        &opts,
        &AtomicBool::new(false),
        |p| {
            eprintln!(
                "{:.1}s {} {}/{} {} | builds={} renders={} remaining={} best={}",
                start.elapsed().as_secs_f64(),
                p.stage,
                p.done,
                p.total.map_or_else(|| "?".into(), |v| v.to_string()),
                p.name,
                p.builds,
                p.renders,
                p.remaining,
                p.best.map_or_else(|| "-".into(), |v| v.to_string())
            )
        },
        verify_all,
    )?;
    println!("{result}\ntotal {:.3}s", start.elapsed().as_secs_f64());
    Ok(())
}

struct Variants {
    orders: bool,
    outline: bool,
    byte_pool: bool,
}

fn visit_variants(
    project: &Project,
    models: &[Model],
    Variants {
        orders,
        outline,
        byte_pool,
    }: Variants,
    cancel: &AtomicBool,
    mut emit: impl FnMut(&str, &[&SongAsm]) -> Result<(), String>,
) -> Result<(), String> {
    let build = |index, preserve| {
        packing::check(cancel)?;
        compile_patch(models, project, index, preserve)
    };
    let globals = |index: usize| models[index].nodes.iter().any(|node| node.global);
    let groups = if orders {
        synthen::export::compile_opcode_orders_cancellable(
            project,
            build,
            Precision::Extended,
            globals,
            Some(cancel),
        )?
    } else {
        vec![synthen::export::compile_packing_candidates(
            project,
            build,
            Precision::Extended,
            globals,
        )?]
    };
    let mut seen = std::collections::BTreeSet::new();
    let mut packed = std::collections::BTreeSet::new();
    let mut save_group = |name: &str, songs: &[&SongAsm]| -> Result<(), String> {
        packing::check(cancel)?;
        emit(name, songs)?;
        if byte_pool && !name.ends_with("-stream") {
            for (suffix, transform) in [
                (
                    "byte",
                    SongAsm::byte_pool as fn(&SongAsm) -> Option<SongAsm>,
                ),
                ("bss-byte", SongAsm::byte_pool_bss),
            ] {
                let Some(group) = songs
                    .iter()
                    .map(|s| transform(s))
                    .collect::<Option<Vec<_>>>()
                else {
                    continue;
                };
                if packed.insert(group.iter().map(|s| s.source.clone()).collect::<Vec<_>>()) {
                    emit(
                        &format!("{name}-{suffix}"),
                        &group.iter().collect::<Vec<_>>(),
                    )?;
                }
            }
        }
        Ok(())
    };
    // Try the first matching strategy only. Do not multiply this extra
    // trial by every layout and byte pool in a full packing search.
    let mut try_stream = outline;
    for (index, name) in ["specialized", "shared", "hybrid", "compact", "operands"]
        .into_iter()
        .enumerate()
    {
        let songs: Vec<_> = groups
            .iter()
            .filter_map(|(base, old)| base.get(index).or(old.as_ref()))
            .collect();
        if songs.len() != groups.len() {
            continue;
        }
        if name == "operands"
            && songs
                .iter()
                .zip(&groups)
                .all(|(trial, (base, _))| trial.source == base[3].source)
        {
            continue;
        }
        save_group(name, &songs)?;
        if name == "operands" {
            continue;
        }
        // Compare whole groups. One identical order does not imply that
        // the other orders can share its packed result.
        if outline || !project.project_code().trim().is_empty() {
            use synthen::export::OutlineMode;
            for (suffix, mode) in [
                ("outline", OutlineMode::Exact),
                ("param", OutlineMode::Parameterized),
                ("stream", OutlineMode::Stream),
            ] {
                if mode == OutlineMode::Stream && !try_stream {
                    continue;
                }
                packing::check(cancel)?;
                let Some(group) = songs
                    .iter()
                    .map(|s| s.outlined(mode))
                    .collect::<Option<Vec<_>>>()
                else {
                    continue;
                };
                if seen.insert(group.iter().map(|s| s.source.clone()).collect::<Vec<_>>()) {
                    if mode == OutlineMode::Stream {
                        try_stream = false;
                    }
                    save_group(
                        &format!("{name}-{suffix}"),
                        &group.iter().collect::<Vec<_>>(),
                    )?;
                }
            }
        }
    }
    Ok(())
}

fn example_tracker() -> Tracker {
    let mut tracker = Tracker::default();
    let project = &mut tracker.project;
    let pattern = project.sequence()[0];
    *project.cell_mut(pattern, 0, 0).unwrap() = Cell::note(49, 128).unwrap();
    *project.cell_mut(pattern, 0, 4).unwrap() = Cell::OFF;
    tracker
}

pub fn export_cli(flag: &str, args: Vec<String>) -> Result<(), String> {
    if matches!(flag, "--pack-asm" | "--pack-exe") {
        return pack_cli(flag, &args);
    }
    if flag == "--size-variants" {
        let [input, output] = args.as_slice() else {
            return Err("Use --size-variants song.asm DIR".into());
        };
        let source = std::fs::read_to_string(input).map_err(|e| format!("{input}: {e}"))?;
        let variants = synthen::export::size_variants(&source)?;
        let dir = Path::new(output);
        std::fs::create_dir(dir).map_err(|e| format!("{output}: {e}"))?;
        for (i, (name, asm)) in variants.into_iter().enumerate() {
            Model::write_document(&dir.join(format!("{i:03}-{name}.asm")), asm.as_bytes())?;
        }
        return Ok(());
    }
    let (args, orders) = match (flag, args.as_slice()) {
        ("--export-variants", [rest @ .., last]) if last == "--opcode-orders" => (rest, true),
        (_, args) => (args, false),
    };
    let args = match args {
        [_, _, last] if flag == "--export-asm" && last == "--compact" => &args[..2],
        [rest @ .., last] if flag == "--export-variants" && last == "--extended" => rest,
        args => args,
    };
    let (args, byte_pool) = match (flag, args) {
        ("--export-variants", [rest @ .., last]) if rest.len() >= 2 && last == "--byte-pool" => {
            (rest, true)
        }
        _ => (args, false),
    };
    let (args, outline) = match (flag, args) {
        ("--export-variants", [rest @ .., last]) if last == "--outline" => (rest, true),
        _ => (args, false),
    };
    let (args, dsp) = match (flag, args) {
        ("--export-variants", [_, _, last])
            if last == "--dsp" && !orders && !outline && !byte_pool =>
        {
            (&args[..2], true)
        }
        _ => (args, false),
    };
    let ((project, models), output) = match (flag, args) {
        ("--export-asm" | "--export-vm" | "--export-variants", [song, out]) =>
            (Tracker::load(Path::new(song)).map_err(|e| format!("{song}: {e}"))?, out),
        ("--export-demo", [asm]) => ((example_tracker().project, vec![Model::default(),Model::new_fx()?]), asm),
        _ => return Err("Use --export-asm SONG.json song.asm, --export-vm SONG.json song.asm, --export-demo song.asm or --export-variants SONG.json DIR [--dsp | --outline --byte-pool --opcode-orders]".into()),
    };
    let output = Path::new(output);
    if flag == "--export-variants" {
        std::fs::create_dir_all(output).map_err(|e| format!("{}: {e}", output.display()))?;
        if dsp {
            let song = synthen::export::compile_scoped(
                &project,
                |i, keep| compile_patch(&models, &project, i, keep),
                Precision::Extended,
                |i| models[i].nodes.iter().any(|node| node.global),
            )?;
            save_source(&song, &output.join("native.asm"))?;
            let cancel = AtomicBool::new(false);
            let mut trials = song.dsp_variants(true, &cancel)?;
            trials.extend(song.routine_trials(false, &cancel)?);
            for (name, source) in trials {
                // Precision experiments require the packer's PCM gate.
                if name == "dsp-direct-product" {
                    continue;
                }
                Model::write_document(&output.join(format!("{name}.asm")), source.as_bytes())?;
            }
            return Ok(());
        }
        visit_variants(
            &project,
            &models,
            Variants {
                orders,
                outline,
                byte_pool,
            },
            &AtomicBool::new(false),
            |name, songs| save_orders(output, name, songs),
        )?;
    } else {
        println!("{}", write_asm(&project, &models, output)?);
    }
    Ok(())
}

// SPEC.md §125 – Separata opkoder och operandkolumner
#[test]
#[ignore = "Set SYNTHEN_BENCH_SONG and SYNTHEN_BENCH_OUTPUT to local paths"]
fn measure_patch_columns() {
    measure_layouts(Study::Columns);
}

// SPEC.md §126 – Kompakt initiering av Win32-spelaren
#[test]
#[ignore = "Set SYNTHEN_BENCH_SONG and SYNTHEN_BENCH_OUTPUT to local paths"]
fn measure_startup() {
    measure_layouts(Study::Startup);
}

// SPEC.md §127 – Kompakt sektions- och samplingsslinga för en röst
#[test]
#[ignore = "Set SYNTHEN_BENCH_SONG and SYNTHEN_BENCH_OUTPUT to local paths"]
fn measure_render_loops() {
    measure_layouts(Study::Render);
}

// SPEC.md §128 – Direkt arraypekare och kortare avstånd för små arrayer
#[test]
#[ignore = "Set SYNTHEN_BENCH_SONG and SYNTHEN_BENCH_OUTPUT to local paths"]
fn measure_array_addressing() {
    measure_layouts(Study::Arrays);
}

// SPEC.md §129 – Temporära värden i DSP-loopar
#[test]
#[ignore = "Set SYNTHEN_BENCH_SONG and SYNTHEN_BENCH_OUTPUT to local paths"]
fn measure_loop_temporaries() {
    measure_layouts(Study::Temps);
}

// SPEC.md §130 – Delade jämförelser över förgreningar
#[test]
#[ignore = "Set SYNTHEN_BENCH_SONG and SYNTHEN_BENCH_OUTPUT to local paths"]
fn measure_branch_comparisons() {
    measure_layouts(Study::Branches);
}

#[cfg(test)]
enum Study {
    Branches,
    Temps,
    Arrays,
    Columns,
    Startup,
    Render,
}

#[cfg(test)]
fn measure_layouts(study: Study) {
    let path = std::env::var_os("SYNTHEN_BENCH_SONG").unwrap();
    let (project, models) = Tracker::load(Path::new(&path)).unwrap();
    let output = std::path::PathBuf::from(std::env::var_os("SYNTHEN_BENCH_OUTPUT").unwrap());
    std::fs::create_dir_all(&output).unwrap();
    let build = |i, keep| compile_patch(&models, &project, i, keep);
    let global = |i: usize| models[i].nodes.iter().any(|node| node.global);
    let trials = match study {
        Study::Branches => synthen::export::measure_branch_comparisons(&project, build, global),
        Study::Temps => synthen::export::measure_loop_temporaries(&project, build, global),
        Study::Arrays => synthen::export::measure_array_layouts(&project, build, global),
        Study::Columns => synthen::export::measure_patch_layouts(&project, build, global),
        Study::Startup => synthen::export::measure_startup_layouts(&project, build, global),
        Study::Render => synthen::export::measure_render_layouts(&project, build, global),
    }
    .unwrap();
    for (name, source) in trials {
        std::fs::write(output.join(format!("{name}.asm")), source).unwrap();
    }
}

// SPEC.md §37.7 – Verifiering av ingångar och temporär lagring
#[test]
#[ignore = "Set SYNTHEN_BENCH_SONG to a local song JSON"]
fn measure_song_stack_depth() {
    let path = std::env::var_os("SYNTHEN_BENCH_SONG").unwrap();
    let (project, models) = Tracker::load(Path::new(&path)).unwrap();
    let peak = std::cell::Cell::new(0);
    synthen::export::compile_scoped(
        &project,
        |index, preserve| {
            let patch = compile_patch(&models, &project, index, preserve)?;
            peak.set(peak.get().max(patch.stack_depth()));
            Ok(patch)
        },
        Precision::Float32,
        |index| models[index].nodes.iter().any(|node| node.global),
    )
    .unwrap();
    eprintln!("Maximum logical stack depth: {}", peak.get());
}

// SPEC.md §94 – Naturlig x87-precision i exporten
#[test]
#[ignore = "Requires NASM, Windows SDK and SYNTHEN_TEST_CRINKLER"]
fn precision_search_rebuilds_with_extended_audio() {
    let linker = std::env::var_os("SYNTHEN_TEST_CRINKLER").unwrap();
    let tools = packing::Tools::detect(Some(Path::new(&linker))).unwrap();
    let mut d = Designer::default();
    let project = &mut d.tracker.project;
    project.resize_patterns(4).unwrap();
    let pattern = project.sequence()[0];
    *project.cell_mut(pattern, 0, 0).unwrap() = Cell::note(49, 120).unwrap();
    let models = &[d.model.clone(), Model::new_fx().unwrap()];
    let cancel = AtomicBool::new(false);
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let quick = root.join("quick.asm");
    run_export(
        project,
        models,
        &quick,
        &Options::default(),
        &cancel,
        |_| {},
    )
    .unwrap();
    let reference = std::fs::read_to_string(quick).unwrap();
    assert!(reference.contains("%define EXTENDED_PRECISION 1"));
    let options = Options {
        mode: Mode::SmallExe,
        crinkler: Some(linker.into()),
        ..Default::default()
    };
    let exe = root.join("winner.exe");
    let mut built = Vec::new();
    run_job(
        project,
        models,
        &exe,
        &options,
        &cancel,
        |p| {
            if p.stage == "Packad" {
                built.push(p.name);
            }
        },
        true,
    )
    .unwrap();
    // SPEC.md §88.1 – Instruktionsval
    assert!(
        built.iter().any(|name| name.starts_with("vm-loads-")),
        "{built:?}"
    );
    let winner = std::fs::read_to_string(exe.with_extension("asm")).unwrap();
    // SPEC.md §82.4 – Tabellfri standardexport
    assert_table_free_player(&winner);
    assert_eq!(
        tools.build(root, &winner, &cancel).unwrap().len(),
        std::fs::read(exe).unwrap().len()
    );
    // SPEC.md §94 – Naturlig x87-precision i exporten
    let check_audio = |src: &str| {
        assert!(src.contains("%define EXTENDED_PRECISION 1"));
        let path = root.join("result.pcm");
        tools.render(root, src, &path, &cancel).unwrap();
        let pcm = std::fs::read(path).unwrap();
        assert_eq!(pcm.len() % 8, 0);
        let samples = pcm
            .chunks_exact(4)
            .map(|b| f32::from_le_bytes(b.try_into().unwrap()));
        assert!(samples.clone().all(f32::is_finite));
        assert!(samples.into_iter().any(|s| s != 0.));
        pcm.len()
    };
    let length = check_audio(&reference);
    assert_eq!(length, check_audio(&winner));
    let input = root.join("song.json");
    d.tracker.save(&input, &d.model).unwrap();
    for (flag, name) in [("--pack-asm", "only.asm"), ("--pack-exe", "both.exe")] {
        let out = root.join(name);
        export_cli(
            flag,
            vec![
                input.display().to_string(),
                out.display().to_string(),
                "--compact".into(),
                "--crinkler".into(),
                options.crinkler.as_ref().unwrap().display().to_string(),
            ],
        )
        .unwrap();
        let source = std::fs::read_to_string(out.with_extension("asm")).unwrap();
        assert_eq!(length, check_audio(&source), "{flag}");
        let rebuilt = tools.build(root, &source, &cancel).unwrap();
        if flag == "--pack-exe" {
            assert_eq!(
                rebuilt.len(),
                std::fs::metadata(out).unwrap().len() as usize
            );
        } else {
            assert!(!out.with_extension("exe").exists());
        }
    }
}

// SPEC.md §52.1 – Definition och räckvidd, §52.3 – Kod och bindningar
#[test]
fn scope_bindings_share_the_same_definition() {
    let mut d = Designer::default();
    let extra = d.model.add(model::Unit::Oscillator, 500., 200.);
    d.model.nodes[extra].values[8] = 1.;
    d.model.nodes[extra].global = true;
    assert!(d.model.connect(extra, 2, 0));
    let pat = d.tracker.project.sequence()[0];
    *d.tracker.project.cell_mut(pat, 0, 0).unwrap() = Cell::note(49, 128).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("song.asm");
    write_asm(
        &d.tracker.project,
        &[d.model.clone(), Model::new_fx().unwrap()],
        &path,
    )
    .unwrap();
    let asm = std::fs::read_to_string(path).unwrap();
    assert!(asm.contains("render_globals:"));
    assert!(!asm.contains("tail_"));
    assert_eq!(asm.matches("db CODE_OSC\n").count(), 2);
}

// SPEC.md §80 – Gemensam Stereo In, §38.3 – Ljudväg och export
#[cfg(test)]
fn stereo_destinations_asm() -> String {
    let mut t = example_tracker();
    t.project.resize_patterns(4).unwrap();
    let mut instrument = Model::default();
    instrument.nodes.clear();
    instrument.wires.clear();
    let id = instrument.add(model::Unit::Code, 0., 0.);
    instrument
        .set_code(id, "audioout a,b; a=0.25; b=-0.5;")
        .unwrap();
    let mut fx = Model::new_fx().unwrap();
    let extra = fx.add(model::Unit::FxStereo, 0., 200.);
    assert!(fx.connect_output(extra, 0, 1, 1));
    let inputs = fx.fx_inputs();
    let dest = inputs[0].id;
    t.project.set_fx_inputs(inputs).unwrap();
    let second = t.project.add_track(t.project.tracks()[0].clone()).unwrap();
    let mut other = instrument.clone();
    other
        .set_code(id, "audioout a,b; a=0.125; b=0.75;")
        .unwrap();
    let patch = t.project.add_patch("Second");
    t.project.set_track_patch(second, patch).unwrap();
    t.project.set_track_input(second, dest).unwrap();
    let pattern = t.project.sequence()[0];
    *t.project.cell_mut(pattern, second, 0).unwrap() = Cell::note(49, 128).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("stereo.asm");
    write_asm(&t.project, &[instrument, fx, other], &path).unwrap();
    std::fs::read_to_string(path).unwrap()
}

#[test]
fn standard_and_named_stereo_share_an_exportable_definition() {
    assert!(!stereo_destinations_asm().is_empty());
}

// SPEC.md §79.3 – Bibliotek och export
#[test]
fn preset_metadata_leaves_the_entire_export_unchanged() {
    let mut d = Designer::default();
    let extra = d.model.add(model::Unit::Oscillator, 500., 200.);
    assert!(d.model.connect(extra, 2, 0));
    let pattern = d.tracker.project.sequence()[0];
    *d.tracker.project.cell_mut(pattern, 0, 0).unwrap() = Cell::note(49, 128).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("song.asm");
    let export = |d: &Designer| {
        write_asm(
            &d.tracker.project,
            &[d.model.clone(), Model::new_fx().unwrap()],
            &path,
        )
        .unwrap();
        std::fs::read(&path).unwrap()
    };
    let before = export(&d);
    let source = d.model.nodes[0].source();
    d.model
        .set_code(0, &format!(r#"preset "Soft" {{ level = 0.25; }} {source}"#))
        .unwrap();
    assert_eq!(d.model.nodes[0].presets().len(), 1);
    assert!(before == export(&d));
}

// SPEC.md §29 – Delade noddefinitioner och Make Unique
#[test]
fn separating_editing_identity_does_not_change_exported_code() {
    let mut d = Designer::default();
    let extra = d.model.add(model::Unit::Oscillator, 500., 200.);
    assert!(d.model.connect(extra, 2, 0));
    let pattern = d.tracker.project.sequence()[0];
    *d.tracker.project.cell_mut(pattern, 0, 0).unwrap() = Cell::note(49, 128).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("song.asm");
    let export = |d: &Designer| {
        write_asm(
            &d.tracker.project,
            &[d.model.clone(), Model::new_fx().unwrap()],
            &path,
        )
        .unwrap();
        std::fs::read(&path).unwrap()
    };
    let shared = export(&d);
    d.make_unique(extra).unwrap();
    assert_ne!(d.model.nodes[0].type_id, d.model.nodes[extra].type_id);
    assert_eq!(shared, export(&d));
}

// SPEC.md §21.2 – Gemensam packning i Rust för editor och CLI
#[test]
fn cli_rejects_bad_options_before_opening_a_project() {
    for (flag, value) in [
        ("--size-budget", "1001"),
        ("--size-budget", "-1"),
        ("--other", "1"),
    ] {
        let args = ["missing.json", "out.asm", flag, value].map(String::from);
        assert!(pack_cli("--pack-asm", &args).unwrap_err().contains(flag));
    }
}

// SPEC.md §31 – Tillfälligt borttaget demomaterial
#[test]
fn export_builtin_example() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("example.asm");
    export_cli("--export-demo", vec![path.display().to_string()]).unwrap();
    let source = std::fs::read_to_string(&path).unwrap();
    assert!(source.contains("patches_data:"));
    // SPEC.md §94 – Naturlig x87-precision i exporten
    assert_eq!(
        synthen::export::render_precision(&source),
        Some(Precision::Extended)
    );
    let out = path.display().to_string();
    assert!(export_cli("--export-demo", vec![out.clone(), "--extended".into()]).is_err());
    let args = vec!["song.json".into(), out, "--extended".into()];
    assert!(
        export_cli("--export-asm", args.clone())
            .unwrap_err()
            .contains("Use")
    );
    assert!(
        pack_cli("--pack-exe", &args)
            .unwrap_err()
            .contains("--extended")
    );
}

#[cfg(test)]
fn write_fixture(path: &Path, code: &str) {
    let mut tracker = example_tracker();
    tracker.project.set_project_code(code.into()).unwrap();
    let mut model = Model {
        project_code: code.into(),
        ..Model::default()
    };
    model
        .set_code(
            0,
            "out value;
             fn fold(x) { return abs(x * 0.75 - 0.125); }
             fn shape(x) { return fold(fold(fold(fold(fold(fold(x)))))); }
             value = (shape(random()) + shape(random()) + shape(random()) + shape(random())) * 0.125;",
        )
        .unwrap();
    tracker.save(path, &model).unwrap();
}

// SPEC.md §21.6 – Progress, avbrott och säker publicering
#[test]
fn cancellation_during_capacity_analysis_skips_the_render() {
    let project = example_tracker().project;
    let models = vec![Model::default(), Model::new_fx().unwrap()];
    let cancel = AtomicBool::new(false);
    let result = synthen::export::compile_scoped_cancellable(
        &project,
        |i, preserve| {
            cancel.store(true, std::sync::atomic::Ordering::Release);
            compile_patch(&models, &project, i, preserve)
        },
        Precision::Float32,
        |index| models[index].nodes.iter().any(|node| node.global),
        Some(&cancel),
    );
    assert!(matches!(result,Err(e) if e=="Avbruten"));
}

// SPEC.md §49.1 – Konstantarrayer i Project DSP
#[test]
fn export_shares_unsigned_project_table_without_writable_copy() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("table.json");
    write_fixture(
        &input,
        "const uint16 t[] = {0, 32768, 65535};
        const uint16 unused[] = {55555};
        fn random() { return float(t[int(abs(builtin_random())*3)]) / 65536; }",
    );
    let path = dir.path().join("table.asm");
    export_cli(
        "--export-asm",
        vec![input.display().to_string(), path.display().to_string()],
    )
    .unwrap();
    let asm = std::fs::read_to_string(path).unwrap();
    assert_eq!(asm.matches("dw 0, 32768, 65535").count(), 1);
    assert!(!asm.contains("dw 55555"));
    assert!(!asm.contains("project_data:"));
    assert!(asm.contains("movzx eax, word [project_u16_"));
}

// SPEC.md §17.5 – Ersättning, §17.8 – Anrop vid packning
#[test]
fn project_code_automatically_compares_call_candidates() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("custom.json");
    write_fixture(
        &input,
        "global int seed = 17;
        fn curve(x) { return x / (1.0 + abs(x)) + 0.0625*x; }
        fn random() {
            seed = seed * 125 + 1;
            return curve(curve(curve(float(seed)/2147483648.0))) * 0.125;
        }",
    );
    export_cli(
        "--export-variants",
        vec![
            input.display().to_string(),
            dir.path().display().to_string(),
        ],
    )
    .unwrap();
    let asm = |file: &str| std::fs::read_to_string(dir.path().join(file)).unwrap();
    let base = asm("specialized.asm");
    // SPEC.md §94 – Naturlig x87-precision i exporten
    assert!(base.contains("%define EXTENDED_PRECISION 1"));
    assert!(!base.contains("%define USE_RANDOM 1"));
    assert!(base.contains("project_data:"));
    assert!(!base.contains("call outline_"));
    assert!(asm("specialized-outline.asm").contains("call outline_"));
    assert!(asm("specialized-param.asm").contains("call outline_"));
}

// SPEC.md §14 – DSP-patternmatchning och automatisk outlining
// SPEC.md §15 – Normaliserade konstanter vid packning
// SPEC.md §19.4 – Packning och urval
#[test]
fn outlining_and_byte_pools_preserve_ordinary_variants() {
    let temp = tempfile::tempdir().unwrap();
    let input = temp.path().join("song.json");
    write_fixture(&input, "");
    let plain = temp.path().join("plain");
    let extra = temp.path().join("extra");
    let ordered = temp.path().join("ordered");
    for dir in [&plain, &extra, &ordered] {
        let mut args = vec![input.display().to_string(), dir.display().to_string()];
        if dir != &plain {
            args.push("--outline".into());
            args.push("--byte-pool".into());
        }
        args.push("--extended".into());
        if dir == &ordered {
            args.push("--opcode-orders".into());
        }
        export_cli("--export-variants", args).unwrap();
    }
    for file in std::fs::read_dir(&plain).unwrap() {
        let file = file.unwrap();
        assert_eq!(
            std::fs::read(file.path()).unwrap(),
            std::fs::read(extra.join(file.file_name())).unwrap()
        );
    }
    let mut seen = std::collections::BTreeSet::new();
    for file in std::fs::read_dir(&extra).unwrap() {
        let file = file.unwrap();
        let path = file.path();
        let base = path.file_stem().unwrap().to_str().unwrap();
        let original = std::fs::read_to_string(&path).unwrap();
        for suffix in ["", "-frequency", "-reverse"] {
            let source =
                std::fs::read_to_string(ordered.join(format!("{base}{suffix}.asm"))).unwrap();
            if suffix.is_empty() {
                assert_eq!(source, original);
            }
            assert!(source.contains("; patch-bytes: "));
            let histogram = original
                .lines()
                .find(|line| line.starts_with("; opcode-histogram: "))
                .unwrap();
            assert!(source.lines().any(|line| line == histogram));
        }
        if !plain.join(file.file_name()).exists() {
            assert!(seen.insert(std::fs::read(file.path()).unwrap()));
        }
    }
    for suffix in [
        "outline",
        "byte",
        "bss-byte",
        "outline-byte",
        "outline-bss-byte",
    ] {
        assert!(
            extra.join(format!("specialized-{suffix}.asm")).exists(),
            "{suffix}"
        );
    }
}

// SPEC.md §6 – DSP-språk, §7 – NASM-data för en låt
#[test]
fn export_bakes_in_project_bpm() {
    let mut project = Project::new(48000, 173, 4, 64).unwrap();
    project.add_patch("Tempo");
    let mut m = Model {
        project_code: Default::default(),
        nodes: vec![],
        wires: vec![],
    };
    m.add(model::Unit::Code, 0., 0.);
    m.set_code(0, "audioout l,r; l=BPM/512; r=l;").unwrap();
    let patch = compile_patch(&[m], &project, 0, false).unwrap();
    assert_eq!(
        patch.voice().process(&mut Default::default()),
        [173. / 512.; 2]
    );
}

// SPEC.md §7 – NASM-data för en låt
#[test]
fn demo_f6_release_during_dialog_then_cancel_and_export() {
    use crate::keyboard::Input;
    use minifb::InputCallback;
    let project = example_tracker().project;
    let models = vec![Model::default(), Model::new_fx().unwrap()];
    let mut d = Designer::default();
    let bus = Bus::new();
    d.install_song(project, models, &bus, 48000).unwrap();
    let mut keys = Keyboard::default();
    let mut callback = keys.test_callback();
    let temp = tempfile::tempdir().unwrap();
    let out = temp.path().join("song.asm");
    let mut calls = 0;
    for save in [false, true] {
        keys.inject(&[Input::Key(Key::F6, true)]);
        d.route_tracker_keys(&mut keys, true, &bus, 48000, |ui| {
            calls += 1;
            // Windows can dispatch key-up inside the modal dialog's event loop.
            callback.set_key_state(Key::F6, false);
            if save {
                ui.export_dialog()?;
                ui.test_start_export(out.clone());
            }
            Ok(())
        });
        if !save {
            assert!(d.tracker.export_dialog.is_none());
        }
    }
    assert_eq!(calls, 2);
    d.test_wait_export().unwrap();
    let asm = std::fs::read_to_string(out).unwrap();
    assert!(asm.contains("patches_data:"));
    assert!(asm.contains("section .bss"));
}

#[cfg(all(test, windows))]
mod native {
    fn historical_song(name: &str) -> std::path::PathBuf {
        let root = std::env::var_os("SYNTHEN_DEMO_DIR")
            .expect("Set SYNTHEN_DEMO_DIR to the former demos directory");
        let path = Path::new(&root).join("songs").join(name);
        assert!(
            path.is_file(),
            "Missing historical song: {}",
            path.display()
        );
        path
    }

    use super::*;
    mod win32 {
        include!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/support/win32.rs"
        ));
    }

    // SPEC.md §39.2 – En gemensam DSP-frekvens
    #[test]
    #[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
    fn saved_rate_controls_cli_dsp_and_render_duration() {
        let dir = tempfile::tempdir().unwrap();
        let json = dir.path().join("rate.json");
        let asm = dir.path().join("rate.asm");
        let mut t = example_tracker();
        t.project.resize_patterns(4).unwrap();
        t.project.set_bpm(120);
        let mut model = Model::default();
        model.nodes.clear();
        model.wires.clear();
        let id = model.add(model::Unit::Code, 0., 0.);
        model.set_code(id,"float phase; audioout l,r; phase+=DT*440; if phase>=1 { phase-=1; } l=phase; r=DT;").unwrap();
        for rate in [22050, 44100, 48000, 96000] {
            t.project.set_sample_rate(rate).unwrap();
            t.save(&json, &model).unwrap();
            export_cli(
                "--export-asm",
                vec![json.display().to_string(), asm.display().to_string()],
            )
            .unwrap();
            let source = std::fs::read_to_string(&asm).unwrap();
            assert!(source.contains(&format!("%define SAMPLE_RATE {rate}")));
            let frames = win32::render(&source);
            assert_eq!(frames.len(), rate as usize / 2);
            assert!(frames.iter().all(|f| f[1] == 1. / rate as f32));
            let wraps = frames
                .windows(2)
                .filter(|pair| pair[1][0] < pair[0][0])
                .count();
            assert!((219..=220).contains(&wraps), "{rate} Hz: {wraps}");
        }
    }

    // SPEC.md §80 – Gemensam Stereo In, §38.3 – Ljudväg och export
    #[test]
    #[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
    fn stereo_destinations_render_independent_channels() {
        let frames = win32::render(&stereo_destinations_asm());
        assert!(!frames.is_empty());
        assert!(frames.iter().all(|pair| *pair == [0.25, -0.375]));
    }

    // SPEC.md §38.3 – Ljudväg och export, §38.5 – Låtfiler
    #[test]
    #[ignore = "requires NASM, rust-lld and the Windows SDK x86 libraries"]
    fn saved_fx_destination_reaches_cli_player() {
        let mut t = example_tracker();
        t.project.resize_patterns(4).unwrap();
        let mut instrument = Model::default();
        instrument.nodes.clear();
        instrument.wires.clear();
        let id = instrument.add(model::Unit::Code, 0., 0.);
        instrument
            .set_code(id, "audioout a,b; a=0.25; b=0.5;")
            .unwrap();
        let master = t.project.lanes()[0].patch.unwrap().index();
        let fx = t.instruments[master].as_mut().unwrap();
        fx.wires.clear();
        let room = fx.add(model::Unit::FxMono, 0., 200.);
        assert!(fx.connect_output(room, 0, 1, 0));
        assert!(fx.connect_output(room, 0, 1, 1));
        let inputs = fx.fx_inputs();
        let dest = inputs[0].id;
        t.project.set_fx_inputs(inputs).unwrap();
        t.project.set_track_input(0, dest).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mono.json");
        let out = dir.path().join("mono.asm");
        t.save(&path, &instrument).unwrap();
        export_cli(
            "--export-asm",
            vec![path.display().to_string(), out.display().to_string()],
        )
        .unwrap();
        let frames = win32::render(&std::fs::read_to_string(out).unwrap());
        assert!(!frames.is_empty());
        assert!(frames.iter().all(|pair| *pair == [0.375; 2]));
    }

    // SPEC.md §7 – Jämförelse av packade nodrutiner
    #[test]
    #[ignore = "requires SYNTHEN_DEMO_DIR, NASM, rust-lld and the Windows SDK x86 libraries"]
    fn demo_variants_are_bit_identical() {
        let input = historical_song("song.json");
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("variants");
        export_cli(
            "--export-variants",
            vec![input.display().to_string(), dir.display().to_string()],
        )
        .unwrap();
        let render = |name| win32::render(&std::fs::read_to_string(dir.join(name)).unwrap());
        let specialized = render("specialized.asm");
        assert!(!specialized.is_empty());
        assert!(!dir.join("compact-original.asm").exists());
        for name in ["shared.asm", "hybrid.asm", "compact.asm"] {
            let actual = render(name);
            assert_eq!(actual.len(), specialized.len(), "{name}");
            for (i, (&a, &b)) in actual.iter().zip(&specialized).enumerate() {
                assert_eq!(a.map(f32::to_bits), b.map(f32::to_bits), "{name} frame {i}");
            }
        }
    }

    // SPEC.md §94 – Naturlig x87-precision i exporten
    #[test]
    #[ignore = "requires SYNTHEN_DEMO_DIR, NASM, rust-lld and the Windows SDK x86 libraries"]
    fn extended_demo_is_finite_and_close_to_default() {
        let input = historical_song("song.json");
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let path = dir.join("default.asm");
        export_cli(
            "--export-asm",
            vec![input.display().to_string(), path.display().to_string()],
        )
        .unwrap();
        let normal = std::fs::read_to_string(path).unwrap();
        assert!(normal.contains("%define EXTENDED_PRECISION 1"));
        let reference = win32::render(&normal);
        export_cli(
            "--export-variants",
            vec![
                input.display().to_string(),
                dir.display().to_string(),
                "--extended".into(),
            ],
        )
        .unwrap();
        let mut baseline: Option<Vec<[f32; 2]>> = None;
        for name in ["specialized.asm", "shared.asm", "hybrid.asm", "compact.asm"] {
            let extended = std::fs::read_to_string(dir.join(name)).unwrap();
            assert!(extended.contains("%define EXTENDED_PRECISION 1"));
            let frames = win32::render(&extended);
            assert_eq!(frames.len(), reference.len());
            let squared: f64 = frames
                .iter()
                .flatten()
                .zip(reference.iter().flatten())
                .map(|(&a, &b)| (f64::from(a) - f64::from(b)).powi(2))
                .sum();
            let rms = (squared / (frames.len() * 2) as f64).sqrt();
            assert!(rms < 0.001, "{name} RMS {rms}");
            if let Some(original) = &baseline {
                for (i, (&a, &b)) in frames.iter().zip(original).enumerate() {
                    assert_eq!(a.map(f32::to_bits), b.map(f32::to_bits), "{name} frame {i}");
                }
            } else {
                baseline = Some(frames);
            }
        }
    }

    // SPEC.md §7 – Win32-spelare med x87
    #[test]
    #[ignore = "requires SYNTHEN_DEMO_DIR, NASM, rust-lld and the Windows SDK x86 libraries"]
    fn demo_matches_native_player() {
        compare_native_song("song.json");
    }

    // SPEC.md §10 – Bibliotekskategorier och fabriksbank, §7 – Win32-spelare med x87
    #[test]
    #[ignore = "requires SYNTHEN_DEMO_DIR, NASM, rust-lld and the Windows SDK x86 libraries"]
    fn factory_songs_match_native_player_without_clipping() {
        for name in ["Relay-Room.json", "Glass-Harbor.json"] {
            let peak = compare_native_song(name);
            assert!(peak <= 1., "{name} peak {peak}");
        }
    }

    // SPEC.md §10 – Exempel på fysisk modellering, §7 – Win32-spelare med x87
    #[test]
    #[ignore = "requires SYNTHEN_DEMO_DIR, NASM, rust-lld and the Windows SDK x86 libraries"]
    fn soundboard_matches_native_player() {
        assert!(compare_native_song("Soundboard.json") <= 1.);
    }

    // SPEC.md §10 – Kompilering och verifiering, §7 – Win32-spelare med x87
    #[test]
    #[ignore = "requires SYNTHEN_DEMO_DIR, NASM, rust-lld and the Windows SDK x86 libraries"]
    fn earlier_tracker_songs_match_native_player() {
        for name in ["Side-Street.json", "Switchyard.json", "Pale-Orbit.json"] {
            compare_native_song(name);
        }
    }

    fn compare_native_song(name: &str) -> f64 {
        let path = historical_song(name);
        let (p, models) = Tracker::load(&path).unwrap();
        let mut reference = Vec::new();
        let song = synthen::export::compile_scoped_with_reference(
            &p,
            |id, keep| compile_patch(&models, &p, id, keep),
            |id| models[id].nodes.iter().any(|node| node.global),
            Some(&mut |frame| reference.push(frame)),
        )
        .unwrap();
        let native = win32::render(&song.source);
        assert_eq!(native.len(), reference.len());
        let mut peak = 0f64;
        let mut error = 0f64;
        let mut maximum = 0f64;
        let mut worst = 0;
        for (i, (a, b)) in native
            .iter()
            .flatten()
            .zip(reference.iter().flatten())
            .enumerate()
        {
            assert!(a.is_finite() && b.is_finite(), "Invalid sample {i}");
            peak = peak.max(f64::from(*b).abs()).max(f64::from(*a).abs());
            let diff = (f64::from(*a) - f64::from(*b)).abs();
            if diff > maximum {
                maximum = diff;
                worst = i / 2;
            }
            error += diff * diff;
        }
        let rms = (error / (2 * reference.len()) as f64).sqrt();
        eprintln!(
            "{name}: {} stereo frames, peak {peak:.8}, max error {maximum:.9} at {worst}, RMS error {rms:.10}",
            reference.len()
        );
        assert!(peak > 0. && rms < 0.001);
        peak
    }
}

// SPEC.md §82.4 – Tabellfri standardexport
#[cfg(test)]
fn assert_table_free_player(source: &str) {
    assert!(!source.contains("node_table"));
    let (_, dispatch) = source.split_once("call vm_dispatch").unwrap();
    let (_, chain) = dispatch.split_once("vm_dispatch:").unwrap();
    assert!(chain.contains("dec eax"));
    assert!(chain.lines().any(|line| line.trim() == "ret"));
}

// SPEC.md §82.4 – Tabellfri standardexport
#[test]
fn quick_export_and_cli_share_table_free_player() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("player.json");
    write_fixture(&input, "");
    let (project, models) = Tracker::load(&input).unwrap();
    let quick = dir.path().join("quick.asm");
    run_export(
        &project,
        &models,
        &quick,
        &Options::default(),
        &AtomicBool::new(false),
        |_| {},
    )
    .unwrap();
    let source = std::fs::read_to_string(quick).unwrap();
    assert_table_free_player(&source);
    assert!(source.contains("dec eax\n    jnz "));
    // SPEC.md §94 – Naturlig x87-precision i exporten
    assert!(source.contains("%define EXTENDED_PRECISION 1"));
    for flag in ["--export-asm", "--export-vm"] {
        let output = dir.path().join(format!("{flag}.asm"));
        export_cli(
            flag,
            vec![input.display().to_string(), output.display().to_string()],
        )
        .unwrap();
        assert!(source == std::fs::read_to_string(output).unwrap(), "{flag}");
    }

    let demo = dir.path().join("demo.asm");
    export_cli("--export-demo", vec![demo.display().to_string()]).unwrap();
    assert_table_free_player(&std::fs::read_to_string(demo).unwrap());
}

// SPEC.md §94 – Naturlig x87-precision i exporten
#[test]
fn compact_cli_uses_the_same_reference_as_quick_export() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("song.json");
    write_fixture(&input, "");
    let (project, models) = Tracker::load(&input).unwrap();
    let quick = dir.path().join("quick.asm");
    let cli = dir.path().join("cli.asm");
    let args = vec![
        input.display().to_string(),
        cli.display().to_string(),
        "--compact".into(),
    ];
    export_cli("--export-asm", args.clone()).unwrap();
    let compact = std::fs::read_to_string(&cli).unwrap();
    assert_table_free_player(&compact);
    run_export(
        &project,
        &models,
        &quick,
        &Options::default(),
        &AtomicBool::new(false),
        |_| {},
    )
    .unwrap();
    assert!(std::fs::read_to_string(&quick).unwrap() == compact);
    assert!(export_cli("--export-vm", args).is_err());
}

// SPEC.md §113 – Specialisering av transport och styrspår
#[test]
fn value_project_survives_f6_and_song_roundtrip() {
    use crate::designer::model::Unit;
    let mut t = example_tracker();
    let patch = t.project.insert_patch_before_master("Controls");
    t.project
        .add_track(Track {
            patch,
            label: Default::default(),
            destination: MASTER,
        })
        .unwrap();
    t.project.set_value_track(1, true).unwrap();
    let pat = t.project.sequence()[0];
    t.project.append(pat).unwrap();
    for (row, v) in [(0, 128), (1, 64), (2, 0), (3, 96)] {
        *t.project.cell_mut(pat, 1, row).unwrap() = Cell::value(v).unwrap();
    }
    let mut control = Model::new_value().unwrap();
    control
        .set_code(
            0,
            "out x; out y; x=$value; y=$rowphase * $value + $progress;",
        )
        .unwrap();
    let mut instrument = Model::new_value().unwrap();
    instrument
        .set_code(0, "in a; in b; audioout l,r; l=a * $velocity; r=b / RPB;")
        .unwrap();
    for (i, name) in ["Gain", "Ramp"].into_iter().enumerate() {
        let sink = control.add(Unit::TrackOutput, 200., 100. * i as f32);
        control.nodes[sink].signal_name = Some(name.into());
        control.nodes[sink].signal = Some(i as u16);
        assert!(control.connect_output(0, i, sink, 0));
        let input = instrument.add(Unit::TrackInput, 400., 100. * i as f32);
        instrument.nodes[input].signal = Some(i as u16);
        assert!(instrument.connect(input, 0, i));
    }
    t.instruments.insert(1, Some(control));
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("control.json");
    t.save(&path, &instrument).unwrap();
    let (p, models) = Tracker::load(&path).unwrap();
    let asm = quick_player(&p, &models, None).unwrap().2.render();
    assert!(asm.contains("%define VALUE_TRACKS 1"));
    assert!(asm.contains("transport_11:"));
    assert!(!asm.contains("transport_7:"));
    if let Some(output) = std::env::var_os("SYNTHEN_CONTROL_FIXTURE") {
        std::fs::copy(path, output).unwrap();
    }
}
