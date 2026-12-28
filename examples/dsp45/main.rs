use std::{env, fs, path::Path};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args_os().collect();
    if args.len() != 3 {
        return Err("usage: dsp45 input.asm new-directory".into());
    }
    let source = fs::read_to_string(&args[1])?.replace("\r\n", "\n");
    if !source.contains("\n_synthen_render:\n") {
        return Err("expected Synthen Win32 assembly".into());
    }
    let dir = Path::new(&args[2]);
    fs::create_dir(dir)?;
    for (name, asm) in synthen::stack::operation_trials(&source) {
        println!("{name}: {} shared calls", asm.matches("call op45_").count());
        fs::write(dir.join(format!("{name}.asm")), asm)?;
    }
    Ok(())
}
