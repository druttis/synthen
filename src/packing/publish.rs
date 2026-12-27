use super::check;
use std::{fs, io::Write, path::Path, sync::atomic::AtomicBool};

pub(super) fn save(
    output: &Path,
    source: &str,
    exe: Option<&[u8]>,
    cancel: &AtomicBool,
) -> Result<(), String> {
    let ext = if exe.is_some() { "exe" } else { "asm" };
    if !output
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(ext))
    {
        return Err(format!("Expected .{ext} output"));
    }
    check(cancel)?;
    let parent = output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let asm = if exe.is_some() {
        output.with_extension("asm")
    } else {
        output.to_owned()
    };
    let publish = || -> std::io::Result<()> {
        fs::create_dir_all(parent)?;
        let stage = tempfile::Builder::new()
            .prefix(".synthen-")
            .tempdir_in(parent)?;
        let write = |name: &str, bytes: &[u8]| -> std::io::Result<_> {
            let path = stage.path().join(name);
            let mut file = fs::File::create(&path)?;
            file.write_all(bytes)?;
            file.sync_all()?;
            Ok(path)
        };
        let src = write("song.asm", source.as_bytes())?;
        let binary = exe.map(|e| write("song.exe", e)).transpose()?;
        let backup = stage.path().join("previous.asm");
        let restore = binary.is_some() && asm.try_exists()?;
        if restore {
            fs::copy(&asm, &backup)?;
        }
        check(cancel).map_err(std::io::Error::other)?;
        // Commit without cancellation points between replacements.
        fs::rename(src, &asm)?;
        if let Some(binary) = binary
            && let Err(error) = fs::rename(binary, output)
        {
            let rollback = if restore {
                fs::rename(backup, &asm)
            } else {
                fs::remove_file(&asm)
            };
            if let Err(e) = rollback {
                let location = stage.keep();
                return Err(std::io::Error::other(format!(
                    "{error}. Rollback failed: {e}. Recovery files: {}",
                    location.display()
                )));
            }
            return Err(error);
        }
        Ok(())
    };
    publish().map_err(|e| format!("{}: {e}", output.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    // SPEC.md §21.6 – Progress, avbrott och säker publicering
    #[test]
    fn cancelled_and_failed_pair_preserve_originals() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("a song.exe");
        let asm = exe.with_extension("asm");
        fs::write(&asm, "old").unwrap();
        fs::write(&exe, "previous").unwrap();
        assert!(save(&exe, "new", Some(b"next"), &AtomicBool::new(true)).is_err());
        assert_eq!(fs::read(&exe).unwrap(), b"previous");
        #[cfg(windows)]
        let lock = {
            use std::os::windows::fs::OpenOptionsExt;
            fs::OpenOptions::new()
                .read(true)
                .share_mode(0)
                .open(&exe)
                .unwrap()
        };
        #[cfg(not(windows))]
        {
            fs::remove_file(&exe).unwrap();
            fs::create_dir(&exe).unwrap();
        }
        assert!(save(&exe, "new", Some(b"next"), &AtomicBool::new(false)).is_err());
        assert_eq!(fs::read(&asm).unwrap(), b"old");
        #[cfg(windows)]
        drop(lock);
        #[cfg(not(windows))]
        fs::remove_dir(&exe).unwrap();
        save(&exe, "new", Some(b"next"), &AtomicBool::new(false)).unwrap();
        assert_eq!(fs::read(&asm).unwrap(), b"new");
        assert_eq!(fs::read(&exe).unwrap(), b"next");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
    }
}
