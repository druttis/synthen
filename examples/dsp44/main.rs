#[path = "../../src/packing/dsp/base.rs"]
mod base;
#[path = "../../src/packing/dsp/loops.rs"]
mod loops;
use std::{env, fs, path::Path};
fn main() -> Result<(), String> {
    let args: Vec<_> = env::args_os().collect();
    if args.len() != 3 {
        return Err("usage: dsp44 input.asm new-directory".into());
    }
    let src = fs::read_to_string(&args[1])
        .map_err(|e| e.to_string())?
        .replace("\r\n", "\n");
    if !src.contains("\n_synthen_render:\n") {
        return Err("expected Synthen Win32 assembly".into());
    }
    let dir = Path::new(&args[2]);
    fs::create_dir(dir).map_err(|e| e.to_string())?;
    let bound = base::transform(&src);
    let looped = loops::transform(&src);
    let combined = base::transform(&looped);
    let mut seen = Vec::new();
    for (name, asm) in [
        ("base", src),
        ("bound", bound),
        ("looped", looped),
        ("combined", combined),
    ] {
        if seen.contains(&asm) {
            continue;
        }
        fs::write(dir.join(format!("{name}.asm")), &asm).map_err(|e| e.to_string())?;
        println!("{name}");
        seen.push(asm);
    }
    Ok(())
}
