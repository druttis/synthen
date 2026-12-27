//! Offline Win32 packing shared by the editor and CLI.
mod inline;
mod publish;
mod search;
pub mod timing;
mod tools;

use search::Engine;
use std::{
    fs::File,
    io::Read,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
pub use tools::Tools;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Quick,
    SmallAsm,
    SmallExe,
}

#[derive(Clone, Debug, Default)]
pub struct Options {
    pub mode: Mode,
    pub extended: bool,
    pub outline: bool,
    pub inline: bool,
    pub budget: usize,
    pub crinkler: Option<PathBuf>,
}

#[derive(Clone, Debug, Default)]
pub struct Progress {
    pub stage: String,
    pub name: String,
    pub done: usize,
    pub total: Option<usize>,
    pub remaining: usize,
    pub best: Option<usize>,
    pub builds: usize,
    pub renders: usize,
}

pub fn check(cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(Ordering::Relaxed) {
        Err("Avbruten".into())
    } else {
        Ok(())
    }
}

pub fn save_asm(output: &Path, source: &str, cancel: &AtomicBool) -> Result<(), String> {
    publish::save(output, source, None, cancel)
}

pub fn pack(
    candidates: Vec<(String, String)>,
    output: &Path,
    options: &Options,
    cancel: &AtomicBool,
    progress: impl FnMut(Progress),
    verify_all: bool,
) -> Result<String, String> {
    check(cancel)?;
    let start = Instant::now();
    if options.budget > 1000 || options.mode == Mode::Quick {
        return Err("Invalid packing options".into());
    }
    let tools = Tools::detect(options.crinkler.as_deref())?;
    tools.check_destination(output)?;
    // Keep the potentially large PCM files on the selected output volume.
    let parent = output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    let temp = tempfile::Builder::new()
        .prefix(".synthen-work-")
        .tempdir_in(std::path::absolute(parent).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    let mut job = Job {
        tools,
        dir: temp.path(),
        cancel,
        progress,
        state: Progress {
            remaining: options.budget,
            ..Progress::default()
        },
        reference: 0,
        rejected: 0,
        failed: 0,
        render_time: Duration::ZERO,
        build_time: Duration::ZERO,
        verify_all,
        checked: Default::default(),
    };
    let (name, asm, exe) = search::run(&mut job, candidates, options.inline, options.budget)
        .map_err(|e| check(cancel).err().unwrap_or(e))?;
    check(cancel)?;
    let size = exe.len();
    job.progress("Sparar", &name, 0, Some(1), job.state.remaining, Some(size));
    publish::save(
        output,
        &asm,
        (options.mode == Mode::SmallExe).then_some(exe.as_slice()),
        cancel,
    )?;
    let p = &job.state;
    let search_note = if options.inline {
        "\nInlining search is not exhaustive."
    } else {
        ""
    };
    let outputs = if options.mode == Mode::SmallExe {
        format!(
            "{}\n{}",
            output.display(),
            output.with_extension("asm").display()
        )
    } else {
        output.display().to_string()
    };
    Ok(format!(
        "{} byte | {} builds | {} renders | pack {:.1} s\n{} | reference {} bytes | rejected {} | untested {} | failed builds {}\n{} | inline={} outline={} budget={} remaining={} extended={}\nbuild {:.3}s | verify {:.3}s{search_note}\n{}",
        size,
        p.builds,
        p.renders,
        start.elapsed().as_secs_f64(),
        name,
        job.reference,
        job.rejected,
        p.builds.saturating_sub(p.renders),
        job.failed,
        job.tools.versions(),
        options.inline,
        options.outline,
        options.budget,
        p.remaining,
        options.extended,
        job.build_time.as_secs_f64(),
        job.render_time.as_secs_f64(),
        outputs
    ))
}

struct Job<'a, F> {
    tools: Tools,
    dir: &'a Path,
    cancel: &'a AtomicBool,
    progress: F,
    state: Progress,
    reference: usize,
    rejected: usize,
    failed: usize,
    render_time: Duration,
    build_time: Duration,
    verify_all: bool,
    checked: std::collections::BTreeMap<String, bool>,
}

fn same_pcm(a: &Path, b: &Path, cancel: &AtomicBool) -> Result<bool, String> {
    let compare = || -> std::io::Result<bool> {
        let mut a = File::open(a)?;
        let mut b = File::open(b)?;
        let size = a.metadata()?.len();
        if size == 0 || size != b.metadata()?.len() {
            return Ok(false);
        }
        let mut left = [0; 16384];
        let mut right = [0; 16384];
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(std::io::Error::other("Avbruten"));
            }
            let n = a.read(&mut left)?;
            if n == 0 {
                return Ok(true);
            }
            b.read_exact(&mut right[..n])?;
            if left[..n] != right[..n] {
                return Ok(false);
            }
        }
    };
    compare().map_err(|e| e.to_string())
}

impl<F: FnMut(Progress)> Engine for Job<'_, F> {
    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
    fn progress(
        &mut self,
        stage: &str,
        name: &str,
        done: usize,
        total: Option<usize>,
        remaining: usize,
        best: Option<usize>,
    ) {
        self.state = Progress {
            stage: stage.into(),
            name: name.into(),
            done,
            total,
            remaining,
            best,
            ..self.state
        };
        (self.progress)(self.state.clone());
    }
    fn preprocess(&mut self, src: &str) -> Result<String, String> {
        self.tools.preprocess(self.dir, src, self.cancel)
    }
    fn build(&mut self, name: &str, src: &str) -> Result<Vec<u8>, String> {
        check(self.cancel)?;
        let t = Instant::now();
        let result = self.tools.build(self.dir, src, self.cancel);
        self.build_time += t.elapsed();
        if result.is_err() {
            self.failed += 1;
        }
        let exe = result?;
        self.state.builds += 1;
        if self.state.builds == 1 {
            self.reference = exe.len()
        } else if self.verify_all {
            // Diagnostic comparison only. Keep the same set of candidates
            // and selection order even on a failed render.
            self.progress(
                "Ljudkontroll (alla)",
                name,
                self.state.builds,
                None,
                self.state.remaining,
                self.state.best,
            );
            let ok = self.verify(src, false).unwrap_or(false);
            self.checked.insert(src.to_owned(), ok);
        }
        Ok(exe)
    }
    fn verify(&mut self, src: &str, reference: bool) -> Result<bool, String> {
        check(self.cancel)?;
        if let Some(ok) = self.checked.get(src) {
            return Ok(*ok);
        }
        let baseline = self.dir.join("reference.pcm");
        let target = if reference {
            baseline.clone()
        } else {
            self.dir.join("trial.pcm")
        };
        if target.exists() {
            std::fs::remove_file(&target).map_err(|e| e.to_string())?
        }
        let t = Instant::now();
        self.state.renders += 1;
        let result = self
            .tools
            .render(self.dir, src, &target, self.cancel)
            .and_then(|_| {
                if reference {
                    Ok(true)
                } else {
                    same_pcm(&baseline, &target, self.cancel)
                }
            });
        self.render_time += t.elapsed();
        if !matches!(result, Ok(true)) {
            self.rejected += 1
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // SPEC.md §21.5 – Packa först och ljudverifiera i storleksordning
    #[test]
    fn pcm_checks_every_bit_and_rejects_truncation_and_cancellation() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("reference");
        let b = dir.path().join("candidate");
        let flag = AtomicBool::new(false);
        let mut bytes = vec![0u8; 1024 * 1024 + 8];
        std::fs::write(&a, &bytes).unwrap();
        std::fs::write(&b, &bytes).unwrap();
        assert!(same_pcm(&a, &b, &flag).unwrap());
        *bytes.last_mut().unwrap() = 0x80; // +0.0 vs -0.0, last right channel
        std::fs::write(&b, &bytes).unwrap();
        assert!(!same_pcm(&a, &b, &flag).unwrap());
        flag.store(true, Ordering::Relaxed);
        assert!(same_pcm(&a, &b, &flag).is_err());
        flag.store(false, Ordering::Relaxed);
        std::fs::write(&b, &bytes[..bytes.len() - 8]).unwrap();
        assert!(!same_pcm(&a, &b, &flag).unwrap());
        assert!(!same_pcm(&b, &a, &flag).unwrap());
    }
}
