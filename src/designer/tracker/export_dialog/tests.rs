use super::*;
use crate::{designer::Bus, preview::Transport};
use synthen::cell::Cell;

fn press(d: &mut Designer, bus: &Bus, key: Key) {
    let mut keys = Keyboard::default();
    keys.inject(&[Input::Key(key, true), Input::Key(key, false)]);
    d.tracker_keys(&mut keys, true, bus, 48000);
}

fn fixture() -> (Designer, Arc<Bus>) {
    let mut d = Designer::default();
    let bus = Bus::new();
    d.toggle_tracker(&bus);
    d.tracker.project.resize_patterns(4).unwrap();
    let id = d.tracker.project.sequence()[0];
    *d.tracker.project.cell_mut(id, 0, 0).unwrap() = Cell::note(49, 120).unwrap();
    (d, bus)
}

// SPEC.md §85.1 – Val av precision, §85.2 – Verifiering inom valt läge
#[test]
fn export_precision_survives_format_changes_and_reaches_the_worker() {
    let (mut d, bus) = fixture();
    press(&mut d, &bus, Key::F6);
    let mut keys = Keyboard::default();
    let dialog = d.tracker.export_dialog.as_mut().unwrap();
    assert!(!dialog.job_options().compact);
    dialog.missing = None;
    for compact in [true, false] {
        d.export_action(Action::Compact(compact), &mut keys);
        for mode in [Mode::SmallAsm, Mode::SmallExe, Mode::Quick] {
            d.export_action(Action::Mode(mode), &mut keys);
            let options = d.tracker.export_dialog.as_ref().unwrap().job_options();
            assert_eq!(options.mode, mode);
            assert_eq!(options.compact, compact);
        }
    }
}

// SPEC.md §21.1 – Exportdialog med F6, §21.7 – Verifiering mot befintlig packning
#[test]
fn button_and_keyboard_open_the_same_dialog_at_minimum_size() {
    let (mut d, bus) = fixture();
    let mut screen = Screen::new(vec![0.; 640]);
    d.viewport(W, H, [1.; 2], [0.; 2]);
    for click in [false, true] {
        if click {
            d.mouse = [1060., 26.];
            let mut keys = Keyboard::default();
            d.tracker_click(&bus, 48000, &mut keys).unwrap();
            d.tracker_keys(&mut keys, true, &bus, 48000);
        } else {
            press(&mut d, &bus, Key::F6);
        }
        d.draw(&mut screen);
        let dialog = d.tracker.export_dialog.as_ref().unwrap();
        assert!(dialog.quick());
        assert_eq!(dialog.outputs().len(), 1);
        press(&mut d, &bus, Key::Escape);
        assert!(d.tracker.export_dialog.is_none());
        assert!(d.tracking());
    }
}

// SPEC.md §21.1 – Exportdialog med F6, §21.7 – Verifiering mot befintlig packning
#[test]
fn missing_tool_on_start_preserves_type_and_allows_explicit_quick_export() {
    let (mut d, bus) = fixture();
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("my export.asm");
    press(&mut d, &bus, Key::F6);
    let dialog = d.tracker.export_dialog.as_mut().unwrap();
    dialog.target = out.clone();
    dialog.options.mode = Mode::SmallAsm;
    dialog.options.crinkler = Some(dir.path().join("missing.exe"));
    dialog.missing = None;
    press(&mut d, &bus, Key::Enter);
    let dialog = d.tracker.export_dialog.as_ref().unwrap();
    assert_eq!(dialog.options.mode, Mode::SmallAsm);
    assert!(!dialog.enabled() && dialog.job.is_none() && !out.exists());
    d.export_action(Action::Mode(Mode::Quick), &mut Keyboard::default());
    d.tracker.project.set_bpm(173);
    d.tracker.play(&d.model, &bus).unwrap();
    let mut pool = d.model.build(48000).unwrap();
    let mut transport = Transport::default();
    let mut samples = [0.; 2048];
    bus.render_with_transport(&mut pool, &mut samples, 2, &mut transport);
    press(&mut d, &bus, Key::Enter);
    d.tracker.project.set_bpm(91);
    bus.render_with_transport(&mut pool, &mut samples, 2, &mut transport);
    assert!(bus.playing_row().is_some());
    d.test_wait_export().unwrap();
    let asm = fs::read_to_string(out).unwrap();
    assert!(asm.contains("%define BEATS_PER_MINUTE 173"));
}

// SPEC.md §21.6 – Progress, avbrott och säker publicering
#[test]
fn escape_stops_worker_before_a_new_export() {
    let (mut d, bus) = fixture();
    press(&mut d, &bus, Key::F6);
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = cancel.clone();
    let (tx, updates) = mpsc::channel();
    let handle = thread::spawn(move || {
        while !flag.load(Ordering::Acquire) {
            thread::sleep(std::time::Duration::from_millis(1));
        }
        Err("Avbruten".into())
    });
    let dialog = d.tracker.export_dialog.as_mut().unwrap();
    dialog.job = Some(Job {
        handle: Some(handle),
        cancel,
        updates,
        progress: Progress::default(),
        start: Instant::now(),
    });
    tx.send(Progress {
        stage: "Ljudkontroll".into(),
        done: 1,
        total: Some(3),
        best: Some(3000),
        remaining: 2,
        ..Default::default()
    })
    .unwrap();
    d.poll_export();
    let p = &d
        .tracker
        .export_dialog
        .as_ref()
        .unwrap()
        .job
        .as_ref()
        .unwrap()
        .progress;
    assert_eq!((p.done, p.total, p.best), (1, Some(3), Some(3000)));
    press(&mut d, &bus, Key::Escape);
    assert!(d.test_wait_export().is_err());
    press(&mut d, &bus, Key::Escape);
    press(&mut d, &bus, Key::F6);
    let dir = tempfile::tempdir().unwrap();
    d.test_start_export(dir.path().join("again.asm"));
    d.test_wait_export().unwrap();
}

// SPEC.md §21.1 – Exportdialog med F6, §21.7 – Verifiering mot befintlig packning
#[cfg(windows)]
#[test]
#[ignore = "Requires NASM, Windows SDK and SYNTHEN_TEST_CRINKLER"]
fn pack_both_formats_from_the_unsaved_editor() {
    let Some(path) = std::env::var_os("SYNTHEN_TEST_CRINKLER") else {
        return;
    };
    for mode in [Mode::SmallAsm, Mode::SmallExe] {
        let (mut d, bus) = fixture();
        let dir = tempfile::Builder::new()
            .prefix("editor test ")
            .tempdir()
            .unwrap();
        press(&mut d, &bus, Key::F6);
        let dialog = d.tracker.export_dialog.as_mut().unwrap();
        dialog.options.crinkler = Some(PathBuf::from(&path));
        dialog.check();
        assert!(
            dialog.enabled() && dialog.missing.is_none(),
            "{:?}",
            dialog.missing
        );
        let mut keys = Keyboard::default();
        d.export_action(Action::Mode(mode), &mut keys);
        d.export_action(Action::Budget(1), &mut keys);
        let ext = d.tracker.export_dialog.as_ref().unwrap().extension();
        d.test_start_export(dir.path().join("sound file").with_extension(ext));
        let mut screen = Screen::new(vec![0.; 640]);
        d.draw(&mut screen);
        let report = d.test_wait_export().unwrap();
        assert!(report.contains("Verifierad EXE"));
        assert!(report.contains("ASM  "));
        assert!(dir.path().join("sound file.asm").is_file());
        assert_eq!(
            dir.path().join("sound file.exe").is_file(),
            mode == Mode::SmallExe
        );
    }
}

// SPEC.md §21.1 – Exportdialog med F6
#[test]
fn optimization_controls_are_independent_and_budget_accepts_keyboard_input() {
    let (mut d, bus) = fixture();
    press(&mut d, &bus, Key::F6);
    let mut keys = Keyboard::default();
    let d_settings = d.tracker.export_dialog.as_mut().unwrap();
    d_settings.missing = None;
    d.export_action(Action::Mode(Mode::SmallExe), &mut keys);
    d.export_action(Action::Inline, &mut keys);
    d.export_action(Action::Outline, &mut keys);
    d.export_action(Action::Inline, &mut keys);
    d.export_action(Action::Budget(0), &mut keys);
    keys.inject(&[
        Input::Character('1'),
        Input::Character('0'),
        Input::Character('0'),
        Input::Character('0'),
    ]);
    d.tracker_keys(&mut keys, true, &bus, 48000);
    let config = d.tracker.export_dialog.as_ref().unwrap();
    assert_eq!(config.options.budget, 1000);
    assert!(!config.options.inline && config.options.outline);
    assert_eq!(config.outputs().len(), 2);
    assert_eq!(config.outputs()[0].extension().unwrap(), "exe");
    assert_eq!(config.outputs()[1].extension().unwrap(), "asm");
}
