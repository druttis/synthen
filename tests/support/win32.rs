use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};
fn checked(command: &mut Command) -> String {
    let output = command
        .output()
        .unwrap_or_else(|e| panic!("{command:?}: {e}"));
    assert!(
        output.status.success(),
        "{command:?}: {}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

fn tools() -> (PathBuf, PathBuf) {
    let mut rustc = Command::new(env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()));
    let libdir = checked(rustc.args(["--print", "target-libdir"]));
    let linker = Path::new(libdir.trim())
        .parent()
        .unwrap()
        .join("bin/rust-lld.exe");
    let kits = PathBuf::from(env::var_os("ProgramFiles(x86)").expect("Windows SDK"))
        .join("Windows Kits/10/Lib");
    let kernel = fs::read_dir(kits)
        .unwrap()
        .flatten()
        .map(|entry| entry.path().join("um/x86/kernel32.lib"))
        .filter(|file| file.is_file())
        .max()
        .expect("Windows SDK x86 libraries");
    (linker, kernel)
}

pub fn render(source: &str) -> Vec<[f32; 2]> {
    let (linker, kernel) = tools();
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let asm = format!("{source}\n{}", include_str!("render.asm"));
    fs::write(dir.join("song.asm"), asm).unwrap();
    checked(
        Command::new("nasm")
            .current_dir(dir)
            .args(["-Werror", "-f", "win32", "song.asm", "-o", "song.obj"]),
    );
    checked(
        Command::new(linker)
            .current_dir(dir)
            .args([
                "-flavor",
                "link",
                "/machine:x86",
                "/subsystem:console",
                "/entry:test_start",
                "/safeseh:no",
                "/out:render.exe",
                "song.obj",
            ])
            .arg(kernel),
    );
    let path = dir.join("audio.f32");
    let mut player = Command::new(dir.join("render.exe"))
        .current_dir(dir)
        .stdout(Stdio::from(fs::File::create(&path).unwrap()))
        .spawn()
        .unwrap();
    let start = Instant::now();
    let status = loop {
        if let Some(status) = player.try_wait().unwrap() {
            break status;
        }
        if start.elapsed() > Duration::from_secs(120) {
            let _ = player.kill();
            let _ = player.wait();
            panic!("Win32 renderer timed out");
        }
        thread::sleep(Duration::from_millis(10));
    };
    assert!(
        status.success(),
        "render {status} (10 ABI, 11 buffer bounds, 12 repeatability, 13 output)"
    );
    let audio = fs::read(path).unwrap();
    let (frames, tail) = audio.as_chunks::<8>();
    assert!(tail.is_empty());
    frames
        .iter()
        .map(|bytes| {
            [
                f32::from_le_bytes(bytes[..4].try_into().unwrap()),
                f32::from_le_bytes(bytes[4..].try_into().unwrap()),
            ]
        })
        .collect()
}
