//! Benchmark trusted exported ASM independently of project compilation.
use std::{fs, path::Path, sync::atomic::AtomicBool};
use synthen::packing::{Mode, Options, Tools, pack};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [input, output, linker] = args.as_slice() else {
        return Err("Usage: pack_saved input.asm output.exe Crinkler.exe".into());
    };
    let cancel = AtomicBool::new(false);
    let path = std::path::absolute(output)?;
    if path.try_exists()? || path.with_extension("asm").try_exists()? {
        return Err("Choose a new output name for the EXE and ASM".into());
    }
    let asm = fs::read_to_string(input)?.replace("\r\n", "\n");
    println!(
        "{}",
        pack(
            vec![("saved".into(), asm)],
            &path,
            &Options {
                mode: Mode::SmallExe,
                crinkler: Some(linker.into()),
                ..Default::default()
            },
            &cancel,
            |p| if p.stage == "Packad" {
                println!("{}", p.name)
            },
            false
        )?
    );
    let src = fs::read_to_string(path.with_extension("asm"))?;
    let bytes = Tools::detect(Some(Path::new(linker)))?.build(
        path.parent().ok_or("Missing output directory")?,
        &src,
        &cancel,
    )?;
    if bytes != fs::read(path)? {
        return Err("Rebuilt EXE differs".into());
    }
    println!("Rust rebuild OK");
    Ok(())
}
