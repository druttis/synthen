//! F6 owns its worker until it has stopped and released the job's temporary files.
use super::{Designer, Key, Keyboard, Tracker, export};
use crate::{keyboard::Input, screen::*};
use std::{
    fs,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver},
    },
    thread::{self, JoinHandle},
    time::Instant,
};
use synthen::packing::{Mode, Options, Progress, Tools};

#[cfg(test)]
mod tests;
mod view;

type Outcome = Result<String, String>;

struct Job {
    handle: Option<JoinHandle<Outcome>>,
    cancel: Arc<AtomicBool>,
    updates: Receiver<Progress>,
    progress: Progress,
    start: Instant,
}

impl Drop for Job {
    fn drop(&mut self) {
        // Closing the window must not leave the linker or verifier running.
        if let Some(thread) = self.handle.take() {
            self.cancel.store(true, Ordering::Release);
            let _ = thread.join();
        }
    }
}

impl Job {
    fn start(t: &Tracker, active: &super::Model, dialog: &Dialog) -> Result<Self, String> {
        let project = t.project.clone();
        let models: Vec<_> = t
            .instruments
            .iter()
            .map(|slot| slot.as_ref().unwrap_or(active).clone())
            .collect();
        let path = dialog.target.clone();
        let options = dialog.job_options();
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let (send, updates) = mpsc::channel();
        let start = Instant::now();
        let progress = Progress {
            stage: "Export".into(),
            remaining: if dialog.quick() { 0 } else { options.budget },
            ..Default::default()
        };
        let handle = thread::Builder::new()
            .name("song-export".into())
            .spawn(move || {
                let mut report =
                    export::run_export(&project, &models, &path, &options, &flag, |p| {
                        let _ = send.send(p);
                    })?;
                if options.mode != Mode::Quick {
                    report.insert_str(0, "Verifierad EXE  ");
                    let asm = path.with_extension("asm");
                    if let Ok(stat) = fs::metadata(&asm) {
                        report.push_str(&format!("\nASM  {} byte", stat.len()));
                    }
                }
                Ok(report)
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            handle: Some(handle),
            cancel,
            updates,
            progress,
            start,
        })
    }
}

pub(super) struct Dialog {
    options: Options,
    target: PathBuf,
    missing: Option<String>,
    notice: String,
    budget_edit: Option<String>,
    job: Option<Job>,
    result: Option<Outcome>,
    page: usize,
}

#[derive(Clone, Copy)]
enum Action {
    Mode(Mode),
    Compact(bool),
    Inline,
    Outline,
    Budget(i32),
    Target,
    Browse,
    Check,
    Export,
    Cancel,
    Page(isize),
}

fn settings_path() -> Option<PathBuf> {
    std::env::var_os("APPDATA")
        .or_else(|| std::env::var_os("XDG_CONFIG_HOME"))
        .filter(|s| !s.is_empty())
        .map(|root| PathBuf::from(root).join("Synthen").join("crinkler.txt"))
}

impl Dialog {
    fn new() -> Self {
        let crinkler = settings_path()
            .and_then(|path| fs::read_to_string(path).ok())
            .map(|s| PathBuf::from(s.trim()))
            .filter(|p| {
                p.is_file()
                    && p.extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
            });
        let mut dialog = Self {
            options: Options {
                mode: Mode::Quick,
                crinkler,
                ..Default::default()
            },
            target: std::env::current_dir().unwrap_or_default().join("song.asm"),
            missing: None,
            notice: String::new(),
            budget_edit: None,
            job: None,
            result: None,
            page: 0,
        };
        dialog.check();
        dialog
    }

    fn check(&mut self) {
        self.missing = Tools::detect(self.options.crinkler.as_deref()).err();
    }

    fn quick(&self) -> bool {
        self.options.mode == Mode::Quick
    }

    fn job_options(&self) -> Options {
        if self.quick() {
            Options {
                compact: self.options.compact,
                ..Options::default()
            }
        } else {
            self.options.clone()
        }
    }

    fn enabled(&self) -> bool {
        self.quick() || self.missing.is_none()
    }

    fn extension(&self) -> &'static str {
        if self.options.mode == Mode::SmallExe {
            "exe"
        } else {
            "asm"
        }
    }

    fn outputs(&self) -> Vec<PathBuf> {
        let mut paths = vec![self.target.clone()];
        if self.options.mode == Mode::SmallExe {
            paths.push(self.target.with_extension("asm"));
        }
        paths
    }

    fn browse(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .set_title("Crinkler.exe")
            .add_filter("Crinkler", &["exe"])
            .pick_file()
        else {
            return;
        };
        if let Some(file) = settings_path()
            && let Err(e) = fs::create_dir_all(file.parent().unwrap())
                .and_then(|_| fs::write(file, path.to_string_lossy().as_bytes()))
        {
            self.notice = format!("Kunde inte spara sökväg. {e}");
        }
        self.options.crinkler = Some(path);
        self.check();
    }

    fn pick_target(&mut self) {
        let ext = self.extension();
        let mut picker = rfd::FileDialog::new().add_filter(ext, &[ext]);
        if let Some(parent) = self.target.parent() {
            picker = picker.set_directory(parent);
        }
        if let Some(name) = self.target.file_name() {
            picker = picker.set_file_name(name.to_string_lossy());
        }
        if let Some(path) = picker.save_file() {
            self.target = path.with_extension(ext);
        }
    }

    fn confirmed(&self) -> bool {
        let existing: Vec<_> = self
            .outputs()
            .iter()
            .filter(|path| path.exists())
            .map(|path| path.display().to_string())
            .collect();
        existing.is_empty()
            || rfd::MessageDialog::new()
                .set_title("Ersätt befintliga filer?")
                .set_description(existing.join("\n"))
                .set_buttons(rfd::MessageButtons::YesNo)
                .show()
                == rfd::MessageDialogResult::Yes
    }

    fn edit_budget(&mut self, keys: &Keyboard) {
        let Some(value) = self.budget_edit.as_mut() else {
            return;
        };
        for event in keys.editor_events() {
            match event {
                Input::Character(c) if c.is_ascii_digit() && value.len() < 4 => value.push(c),
                Input::Key(Key::Backspace, true) => {
                    value.pop();
                }
                _ => continue,
            }
            self.options.budget = value.parse::<usize>().unwrap_or(0).min(1000);
            if self.options.budget == 1000 {
                *value = "1000".into();
            }
        }
    }
}

impl Designer {
    pub(super) fn export_dialog(&mut self) -> Result<(), String> {
        if self.tracker.export_dialog.is_none() {
            self.tracker.export_dialog = Some(Dialog::new());
        }
        Ok(())
    }

    pub(in crate::designer) fn poll_export(&mut self) {
        let Some(d) = &mut self.tracker.export_dialog else {
            return;
        };
        let Some(job) = &mut d.job else { return };
        for progress in job.updates.try_iter() {
            job.progress = progress;
        }
        if job
            .handle
            .as_ref()
            .is_some_and(|handle| handle.is_finished())
        {
            let result = job
                .handle
                .take()
                .unwrap()
                .join()
                .unwrap_or_else(|_| Err("Exporttråden avbröts".into()));
            self.message = match &result {
                Ok(s) | Err(s) => s.lines().next().unwrap_or_default().to_owned(),
            };
            d.result = Some(result);
            d.job = None;
        }
    }

    pub(super) fn export_keys(&mut self, keys: &mut Keyboard) {
        let d = self.tracker.export_dialog.as_mut().unwrap();
        let action = if keys.pressed(Key::Escape) {
            Action::Cancel
        } else if keys.pressed(Key::Enter) {
            if d.job.is_some() {
                return;
            }
            if d.result.is_some() {
                Action::Cancel
            } else {
                Action::Export
            }
        } else if d.result.is_some() && keys.pressed(Key::PageDown) {
            Action::Page(1)
        } else if d.result.is_some() && keys.pressed(Key::PageUp) {
            Action::Page(-1)
        } else {
            d.edit_budget(keys);
            return;
        };
        self.export_action(action, keys);
    }

    pub(super) fn export_click(&mut self, keys: &mut Keyboard) {
        let d = self.tracker.export_dialog.as_ref().unwrap();
        if let Some(action) = d.hit(
            self.canvas.width as i32,
            self.canvas.bottom as i32,
            self.mouse,
        ) {
            self.export_action(action, keys);
        }
    }

    fn export_action(&mut self, action: Action, keys: &mut Keyboard) {
        let mut d = self.tracker.export_dialog.take().unwrap();
        d.budget_edit = None;
        d.notice.clear();
        match action {
            Action::Cancel => {
                if let Some(job) = &d.job {
                    job.cancel.store(true, Ordering::Release);
                } else {
                    return;
                }
            }
            Action::Page(delta) => d.page = d.page.saturating_add_signed(delta).min(d.pages() - 1),
            Action::Mode(mode) => {
                d.options.mode = mode;
                d.target.set_extension(d.extension());
            }
            Action::Compact(compact) => d.options.compact = compact,
            Action::Target => {
                d.pick_target();
                keys.reset();
            }
            Action::Browse => {
                d.browse();
                keys.reset();
            }
            Action::Check => d.check(),
            Action::Inline => d.options.inline ^= true,
            Action::Outline => d.options.outline ^= true,
            Action::Budget(0) => d.budget_edit = Some(String::new()),
            Action::Budget(step) => {
                d.options.budget = (d.options.budget as i32 + step).clamp(0, 1000) as usize
            }
            Action::Export => {
                if !d.quick() {
                    d.check();
                }
                if d.enabled() && d.confirmed() {
                    match Job::start(&self.tracker, &self.model, &d) {
                        Ok(job) => d.job = Some(job),
                        Err(error) => d.notice = error,
                    }
                }
                keys.reset();
            }
        }
        self.tracker.export_dialog = Some(d);
    }

    #[cfg(test)]
    pub(super) fn test_start_export(&mut self, path: PathBuf) {
        self.tracker.export_dialog.as_mut().unwrap().target = path;
        self.export_action(Action::Export, &mut Keyboard::default());
    }

    #[cfg(test)]
    pub(super) fn test_wait_export(&mut self) -> Outcome {
        while self.tracker.export_dialog.as_ref().unwrap().job.is_some() {
            self.poll_export();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        self.tracker
            .export_dialog
            .as_mut()
            .unwrap()
            .result
            .clone()
            .unwrap()
    }
}
