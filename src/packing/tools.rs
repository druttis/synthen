//! Build players and verify x87 renders without a shell or a development toolchain.
use std::{
    env, fs,
    io::{self, Read},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

const PLAYER: &str = include_str!("../../tools/play.asm");
const SHORT_PLAYER: &str = include_str!("../../tools/size20/play-small.asm");
const RENDER: &str = include_str!("../../tests/support/render.asm");
const LINK_FLAGS: [&str; 3] = ["/COMPMODE:INSTANT", "/HASHTRIES:1", "/HASHSIZE:4"];
const LIBS: [&str; 3] = ["kernel32.lib", "winmm.lib", "user32.lib"];
const TOOL_TIMEOUT: Duration = Duration::from_secs(240);

enum Host {
    Player,
    Render,
    Timed { repeat: bool },
}

#[derive(Debug, Clone)]
pub struct Tools {
    nasm: PathBuf,
    crinkler: PathBuf,
    sdk: PathBuf,
    nasm_version: OnceLock<String>,
    linker_version: OnceLock<String>,
}

fn error(e: io::Error) -> String {
    e.to_string()
}

fn executable(dirs: &[PathBuf], name: &str) -> Option<PathBuf> {
    dirs.iter()
        .filter(|p| !p.as_os_str().is_empty())
        .map(|p| p.join(name))
        .find(|p| p.is_file())
}

fn sdk(root: &Path) -> Option<PathBuf> {
    fs::read_dir(root)
        .ok()?
        .flatten()
        .map(|entry| entry.path().join("um/x86"))
        .filter(|p| LIBS.iter().all(|lib| p.join(lib).is_file()))
        .max()
}

fn numeric(source: &str, key: &str) -> Result<u32, String> {
    let mut values = source.lines().filter_map(|line| {
        let mut words = line.split_whitespace();
        if words.next()? != "%define" || words.next()? != key {
            return None;
        }
        let number = words.next().and_then(|n| n.parse::<u32>().ok());
        Some(number.filter(|&n| n != 0 && words.next().is_none()))
    });
    match (values.next(), values.next()) {
        (Some(Some(n)), None) => Ok(n),
        _ => Err(format!(
            "Expected one positive numeric {key} in exported NASM"
        )),
    }
}

// Virus scanners can briefly hold newly linked executables open on Windows.
fn retry<T>(
    cancel: &AtomicBool,
    mut operation: impl FnMut() -> io::Result<T>,
) -> Result<T, String> {
    let start = Instant::now();
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("Cancelled".into());
        }
        match operation() {
            Err(e)
                if matches!(e.raw_os_error(), Some(5 | 32 | 33))
                    && start.elapsed() < Duration::from_secs(2) =>
            {
                thread::sleep(Duration::from_millis(25))
            }
            result => return result.map_err(error),
        }
    }
}

fn first_line(path: &Path) -> String {
    diagnostic(path)
        .lines()
        .next()
        .unwrap_or_default()
        .trim()
        .to_owned()
}

fn diagnostic(path: &Path) -> String {
    let mut buf = Vec::new();
    if let Ok(file) = fs::File::open(path) {
        let _ = file.take(8192).read_to_end(&mut buf);
    }
    String::from_utf8_lossy(&buf).trim().to_owned()
}

// File redirection avoids blocking on a full pipe while the worker polls for
// cancellation. Wait after killing so that the job can remove its directory.
fn run(
    command: &mut Command,
    dir: &Path,
    output: &Path,
    cancel: &AtomicBool,
    timeout: Duration,
) -> Result<(), String> {
    if cancel.load(Ordering::Relaxed) {
        return Err("Cancelled".into());
    }
    let stderr = dir.join("stderr.txt");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    command
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(fs::File::create(output).map_err(error)?)
        .stderr(fs::File::create(&stderr).map_err(error)?)
        .env_remove("NASMENV");
    let mut child = retry(cancel, || command.spawn())
        .map_err(|e| format!("{}: {e}", command.get_program().to_string_lossy()))?;
    let started = Instant::now();
    loop {
        let message = if cancel.load(Ordering::Relaxed) {
            "Cancelled".into()
        } else if started.elapsed() > timeout {
            format!("Timeout: {}", command.get_program().to_string_lossy())
        } else {
            match child.try_wait() {
                Ok(None) => {
                    thread::sleep(Duration::from_millis(10));
                    continue;
                }
                Ok(Some(status)) if status.success() => return Ok(()),
                Ok(Some(status)) => {
                    let mut details = diagnostic(&stderr);
                    if details.is_empty() && output.ends_with("link.txt") {
                        details = diagnostic(output);
                    }
                    return Err(format!(
                        "{} ({status}) {details}",
                        command.get_program().to_string_lossy()
                    ));
                }
                Err(e) => error(e),
            }
        };
        let _ = child.kill();
        let _ = child.wait();
        return Err(message);
    }
}

impl Tools {
    /// File checks only. An editor opening its dialog should not launch executables.
    pub fn detect(crinkler: Option<&Path>) -> Result<Self, String> {
        let dirs: Vec<_> = env::split_paths(&env::var_os("PATH").unwrap_or_default()).collect();
        let crinkler = match crinkler {
            Some(path)
                if path.is_file()
                    && path
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("exe")) =>
            {
                path.to_owned()
            }
            Some(path) => return Err(format!("Crinkler.exe not found: {}", path.display())),
            None => executable(&dirs, "Crinkler.exe").ok_or("Crinkler.exe not found on PATH")?,
        };
        let nasm = executable(&dirs, "nasm.exe").ok_or("nasm.exe not found on PATH")?;
        let sdk = env::var_os("WindowsSdkDir")
            .and_then(|p| sdk(&PathBuf::from(p).join("Lib")))
            .or_else(|| {
                let base =
                    env::var_os("ProgramFiles(x86)").or_else(|| env::var_os("ProgramFiles"))?;
                sdk(&PathBuf::from(base).join("Windows Kits/10/Lib"))
            })
            .ok_or("Missing Windows SDK x86 libraries (kernel32, winmm, user32)")?;
        Ok(Self {
            nasm: std::path::absolute(nasm).map_err(error)?,
            crinkler: std::path::absolute(crinkler).map_err(error)?,
            sdk: std::path::absolute(sdk).map_err(error)?,
            nasm_version: OnceLock::new(),
            linker_version: OnceLock::new(),
        })
    }

    pub(super) fn check_destination(&self, output: &Path) -> Result<(), String> {
        if output.try_exists().map_err(error)? {
            let path = output.canonicalize().map_err(error)?;
            for input in [
                &self.nasm,
                &self.crinkler,
                &env::current_exe().map_err(error)?,
            ] {
                if path == input.canonicalize().map_err(error)? {
                    return Err(format!("Output would overwrite {}", input.display()));
                }
            }
        }
        Ok(())
    }

    pub fn versions(&self) -> String {
        format!(
            "{} [{}], {} [{}] {}, SDK {}",
            self.nasm_version.get().map_or("NASM", String::as_str),
            self.nasm.display(),
            self.linker_version.get().map_or("Crinkler", String::as_str),
            self.crinkler.display(),
            LINK_FLAGS.join(" "),
            self.sdk.display()
        )
    }

    // Each invocation has a fresh working directory, including after a failed
    // build. All NASM intermediates use short ASCII names relative to that dir.
    fn link(
        &self,
        dir: &Path,
        source: &str,
        mode: Host,
        cancel: &AtomicBool,
    ) -> Result<PathBuf, String> {
        if self.nasm_version.get().is_none() {
            let path = dir.join("version.txt");
            run(
                Command::new(&self.nasm).arg("-v"),
                dir,
                &path,
                cancel,
                TOOL_TIMEOUT,
            )?;
            let _ = self.nasm_version.set(first_line(&path));
        }
        let (host, entry, subsystem) = if !matches!(mode, Host::Player) {
            (RENDER, "/ENTRY:test_start", "/SUBSYSTEM:CONSOLE")
        } else {
            let small = source.lines().any(|line| line == "; synthen-host: small");
            (
                if small { SHORT_PLAYER } else { PLAYER },
                "/ENTRY:play_start",
                "/SUBSYSTEM:WINDOWS",
            )
        };
        fs::write(dir.join("song.asm"), source).map_err(error)?;
        fs::write(dir.join("host.asm"), host).map_err(error)?;
        let mut assembler = Command::new(&self.nasm);
        if matches!(mode, Host::Timed { .. }) {
            assembler.arg("-DTIME_RENDER");
        }
        if matches!(mode, Host::Render | Host::Timed { repeat: false }) {
            assembler.arg("-DSINGLE_RENDER");
        }
        run(
            assembler.args([
                "-Werror", "-f", "win32", "-p", "song.asm", "host.asm", "-o", "song.obj",
            ]),
            dir,
            &dir.join("nasm.txt"),
            cancel,
            TOOL_TIMEOUT,
        )?;
        let log = dir.join("link.txt");
        run(
            Command::new(&self.crinkler)
                .args([subsystem, entry])
                .args(LINK_FLAGS)
                .args(["/OUT:song.exe", "song.obj"])
                .args(LIBS.map(|name| self.sdk.join(name))),
            dir,
            &log,
            cancel,
            TOOL_TIMEOUT,
        )?;
        self.linker_version.get_or_init(|| first_line(&log));
        let exe = dir.join("song.exe");
        if !fs::metadata(&exe).is_ok_and(|m| m.is_file() && m.len() > 0) {
            return Err("Crinkler did not produce a nonempty executable".into());
        }
        Ok(exe)
    }

    pub fn build(&self, dir: &Path, source: &str, cancel: &AtomicBool) -> Result<Vec<u8>, String> {
        numeric(source, "SAMPLE_RATE")?;
        numeric(source, "SONG_SAMPLES")?;
        let work = tempfile::tempdir_in(dir).map_err(error)?;
        let exe = self.link(work.path(), source, Host::Player, cancel)?;
        retry(cancel, || fs::read(&exe))
    }

    pub fn render(
        &self,
        dir: &Path,
        source: &str,
        pcm: &Path,
        cancel: &AtomicBool,
    ) -> Result<(), String> {
        let frames = u64::from(numeric(source, "SONG_SAMPLES")?);
        let work = tempfile::tempdir_in(dir).map_err(error)?;
        let exe = self.link(work.path(), source, Host::Render, cancel)?;
        let timeout = TOOL_TIMEOUT.max(Duration::from_millis(frames));
        let audio = work.path().join("render.pcm");
        run(
            &mut Command::new(std::path::absolute(exe).map_err(error)?),
            work.path(),
            &audio,
            cancel,
            timeout,
        )?;
        let actual = fs::metadata(&audio).map_err(error)?.len();
        if actual != frames * 8 {
            return Err(format!(
                "Expected {} bytes of PCM, got {actual}",
                frames * 8
            ));
        }
        retry(cancel, || fs::rename(&audio, pcm))
    }

    pub(super) fn timed(
        &self,
        dir: &Path,
        source: &str,
        repeat: bool,
        hits: &mut [u8],
        cancel: &AtomicBool,
    ) -> Result<(f64, Vec<u8>), String> {
        let frames = u64::from(numeric(source, "SONG_SAMPLES")?);
        let work = tempfile::tempdir_in(dir).map_err(error)?;
        let exe = self.link(work.path(), source, Host::Timed { repeat }, cancel)?;
        let audio = work.path().join("timed.pcm");
        run(
            &mut Command::new(std::path::absolute(exe).map_err(error)?),
            work.path(),
            &audio,
            cancel,
            TOOL_TIMEOUT.max(Duration::from_millis(frames)),
        )?;
        let mut file = fs::File::open(audio).map_err(error)?;
        let mut header = [0; 24];
        file.read_exact(&mut header).map_err(error)?;
        let word = |i| u64::from_le_bytes(header[i..i + 8].try_into().unwrap());
        if word(0) == 0 || word(16) <= word(8) {
            return Err("Invalid render timer".into());
        }
        file.read_exact(hits).map_err(error)?;
        let mut pcm = Vec::new();
        file.read_to_end(&mut pcm).map_err(error)?;
        if pcm.len() as u64 != frames * 8 {
            return Err("Incorrect timed PCM length".into());
        }
        Ok(((word(16) - word(8)) as f64 / word(0) as f64, pcm))
    }

    pub fn preprocess(
        &self,
        dir: &Path,
        source: &str,
        cancel: &AtomicBool,
    ) -> Result<String, String> {
        let work = tempfile::tempdir_in(dir).map_err(error)?;
        let dir = work.path();
        fs::write(dir.join("song.asm"), source).map_err(error)?;
        let output = dir.join("preprocessed.asm");
        run(
            Command::new(&self.nasm).args(["-E", "-f", "win32", "song.asm"]),
            dir,
            &output,
            cancel,
            TOOL_TIMEOUT,
        )?;
        fs::read_to_string(output).map_err(error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // SPEC.md §21.1 – Exportdialog med F6
    #[test]
    fn detect_rejects_missing_or_incomplete_tools() {
        let dir = tempfile::tempdir().unwrap();
        let cr = dir.path().join("Crinkler.exe");
        assert!(Tools::detect(Some(&cr)).is_err());
        let invalid = dir.path().join("Crinkler.txt");
        fs::write(&invalid, []).unwrap();
        assert!(Tools::detect(Some(&invalid)).is_err());
        let paths = [dir.path().to_owned()];
        assert!(executable(&paths, "nasm.exe").is_none());
        let kit = dir.path().join("10.0/um/x86");
        fs::create_dir_all(&kit).unwrap();
        for lib in LIBS {
            assert!(sdk(dir.path()).is_none());
            fs::write(kit.join(lib), []).unwrap();
        }
        assert_eq!(sdk(dir.path()), Some(kit));
    }

    // SPEC.md §21.6 – Progress, avbrott och säker publicering
    #[test]
    fn cancels_child_without_waiting_for_completion() {
        if env::var_os("SYNTHEN_CHILD_TEST").is_some() {
            thread::sleep(Duration::from_secs(30));
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let cancel = AtomicBool::new(false);
        let mut command = Command::new(env::current_exe().unwrap());
        command
            .env("SYNTHEN_CHILD_TEST", "1")
            .arg("cancels_child_without_waiting_for_completion");
        let started = Instant::now();
        let result = thread::scope(|scope| {
            scope.spawn(|| {
                thread::sleep(Duration::from_millis(250));
                cancel.store(true, Ordering::Relaxed);
            });
            run(
                &mut command,
                dir.path(),
                &dir.path().join("output"),
                &cancel,
                TOOL_TIMEOUT,
            )
        });
        assert_eq!(result.unwrap_err(), "Cancelled");
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    // SPEC.md §21.4 – Direktbygge med NASM och Crinkler
    // SPEC.md §21.7 – Verifiering mot befintlig packning
    #[cfg(windows)]
    #[test]
    fn win32_embedded_hosts_and_pcm() {
        let Some(linker) = env::var_os("SYNTHEN_TEST_CRINKLER") else {
            return;
        };
        let tools = Tools::detect(Some(Path::new(&linker))).unwrap();
        let dir = tempfile::Builder::new()
            .prefix("synthen win32 ")
            .tempdir()
            .unwrap();
        let dir = dir.path();
        let cancel = AtomicBool::new(false);
        assert!(tools.check_destination(&tools.crinkler).is_err());
        assert!(tools.check_destination(&tools.nasm).is_err());
        let song = "bits 32
%define SAMPLE_RATE 48000
%define SONG_SAMPLES 2
section .text
global _synthen_render
_synthen_render:
    mov edx, [esp+4]
    mov dword [edx], 0x80000000
    mov dword [edx+4], 0x3f800000
    mov dword [edx+8], 0
    mov dword [edx+12], 0xbf800000
    ret
";
        let expanded = tools.preprocess(dir, song, &cancel).unwrap();
        assert!(expanded.contains("_synthen_render:"));
        let normal = tools.build(dir, song, &cancel).unwrap();
        assert!(tools.versions().contains("NASM version"));
        assert!(tools.versions().contains("Crinkler "));
        let small = tools
            .build(dir, &format!("; synthen-host: small\n{song}"), &cancel)
            .unwrap();
        assert!(normal.starts_with(b"MZ") && small.starts_with(b"MZ"));
        assert_ne!(normal, small);
        let pcm = dir.join("song.pcm");
        tools.render(dir, song, &pcm, &cancel).unwrap();
        assert_eq!(
            fs::read(&pcm).unwrap(),
            [-0.0f32, 1.0, 0.0, -1.0].map(f32::to_le_bytes).concat()
        );
        let broken = format!("{song}%error intentional\n");
        assert!(tools.build(dir, &broken, &cancel).is_err());
        // SPEC.md §7 – Win32-spelare med x87
        let overrun = song.replace("    ret", "    mov dword [edx+16], 0\n    ret");
        assert!(
            tools
                .render(dir, &overrun, &dir.join("overrun.pcm"), &cancel)
                .is_err()
        );
        assert_eq!(fs::read_dir(dir).unwrap().count(), 1);
    }
}
