//! Offline Win32 packing shared by the editor and CLI.
#[cfg(test)]
mod dsp;
#[cfg(test)]
mod inline;
mod link;
mod publish;
mod search;
#[cfg(test)]
mod sections;
mod structured;
pub mod timing;
pub(crate) mod tools;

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

/// Link already exported players as opaque inputs. Only the structured
/// entry point can run code transformations.
pub fn pack(
    candidates: Vec<(String, String)>,
    output: &Path,
    options: &Options,
    cancel: &AtomicBool,
    progress: impl FnMut(Progress),
    verify_all: bool,
) -> Result<String, String> {
    pack_inner(
        Inputs::Comparison(candidates),
        output,
        options,
        cancel,
        progress,
        verify_all,
    )
}

use crate::export::asm::AsmProgram;
enum Inputs {
    Comparison(Vec<(String, String)>),
    Programs(Vec<(String, AsmProgram)>),
}

pub fn pack_programs(
    candidates: Vec<(String, AsmProgram)>,
    output: &Path,
    options: &Options,
    cancel: &AtomicBool,
    progress: impl FnMut(Progress),
    verify_all: bool,
) -> Result<String, String> {
    pack_inner(
        Inputs::Programs(candidates),
        output,
        options,
        cancel,
        progress,
        verify_all,
    )
}

fn pack_inner(
    inputs: Inputs,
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
        reference_sound: None,
        rejected: 0,
        failed: 0,
        render_time: Duration::ZERO,
        build_time: Duration::ZERO,
        verify_all,
    };
    let (name, asm, exe) = match inputs {
        Inputs::Comparison(candidates) => {
            search::rank_programs(&mut job, candidates, options.budget)
        }
        Inputs::Programs(programs) => {
            let trials = structured::prepare(programs, options, &job.tools.nasm, cancel)?;
            search::rank_programs(&mut job, trials, options.budget)
        }
    }
    .map_err(|e| check(cancel).err().unwrap_or(e))?;
    check(cancel)?;
    if asm.contains("node_table") || !asm.contains("    call vm_dispatch") {
        return Err("Packed player requires countdown dispatch".into());
    }
    let size = exe.len();
    let (layout, flags) = link::read(&asm)?;
    let image = link::image_size(&exe).ok_or("Missing PE SizeOfImage")?;
    let settings = flags.join(" ");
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
        "{} byte | {} builds | {} renders | pack {:.1} s\n{} | reference {} bytes | rejected {} | untested {} | failed builds {}\nlayout={layout} {settings} SizeOfImage={image} bytes\n{} | inline={} outline={} budget={} remaining={}\nbuild {:.3}s | verify {:.3}s{search_note}\n{}",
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
    reference_sound: Option<(u64, bool)>,
    rejected: usize,
    failed: usize,
    render_time: Duration,
    build_time: Duration,
    verify_all: bool,
}

// Validate the stream without comparing waveforms or retaining a song in memory.
fn audible(path: &Path, cancel: &AtomicBool) -> Result<Option<bool>, String> {
    let mut file = File::open(path).map_err(|e| e.to_string())?;
    let mut remaining = file.metadata().map_err(|e| e.to_string())?.len();
    if remaining == 0 || remaining % 8 != 0 {
        return Ok(None);
    }
    let mut buffer = [0; 16384];
    let mut sound = false;
    while remaining > 0 {
        check(cancel)?;
        let n = remaining.min(buffer.len() as u64) as usize;
        file.read_exact(&mut buffer[..n])
            .map_err(|e| e.to_string())?;
        for bytes in buffer[..n].chunks_exact(4) {
            let x = f32::from_le_bytes(bytes.try_into().unwrap());
            if !x.is_finite() {
                return Ok(None);
            }
            sound |= x != 0.;
        }
        remaining -= n as u64;
    }
    Ok(Some(sound))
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
    #[cfg(test)]
    fn preprocess(&mut self, src: &str) -> Result<String, String> {
        self.tools.preprocess(self.dir, src, self.cancel)
    }
    fn verify_all(&self) -> bool {
        self.verify_all
    }
    fn build(&mut self, _name: &str, src: &str) -> Result<Vec<u8>, String> {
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
        }
        Ok(exe)
    }
    fn verify(&mut self, src: &str, reference: bool) -> Result<bool, String> {
        check(self.cancel)?;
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
                let Some(sound) = audible(&target, self.cancel)? else {
                    return Ok(false);
                };
                let len = target.metadata().map_err(|e| e.to_string())?.len();
                if reference {
                    self.reference_sound = Some((len, sound));
                }
                Ok(self
                    .reference_sound
                    .is_some_and(|(size, expected)| size == len && (!expected || sound)))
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

    // SPEC.md §94 – Naturlig x87-precision i exporten
    #[test]
    fn pcm_validation_accepts_different_samples_and_rejects_invalid_streams() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("audio");
        let flag = AtomicBool::new(false);
        for (samples, expected) in [
            (vec![0., -0.], Some(false)),
            (vec![0.1, 0.2], Some(true)),
            (vec![0.3, -0.5], Some(true)),
            (vec![f32::NAN, 0.], None),
            (vec![0., f32::INFINITY], None),
            (vec![1.], None),
            (vec![], None),
        ] {
            std::fs::write(
                &path,
                samples
                    .into_iter()
                    .flat_map(f32::to_le_bytes)
                    .collect::<Vec<_>>(),
            )
            .unwrap();
            assert_eq!(audible(&path, &flag).unwrap(), expected);
        }
        std::fs::write(&path, [0; 8]).unwrap();
        flag.store(true, Ordering::Relaxed);
        assert!(audible(&path, &flag).is_err());
    }
}
