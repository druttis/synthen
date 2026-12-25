//! Inspect a node with cargo run --example dsp -- path/to/node.dsp
//! or pipe source code to cargo run --example dsp.
use std::{env, fs, io, process::ExitCode};

fn main() -> ExitCode {
    let source = match env::args_os().nth(1) {
        Some(path) => fs::read_to_string(path),
        None => io::read_to_string(io::stdin()),
    };
    let source = match source {
        Ok(text) => text,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::FAILURE;
        }
    };
    match synthen::dsp::compile(&source) {
        Ok(program) => {
            for (slot, binding) in program.bindings.iter().enumerate() {
                println!(
                    "Slot({slot}) {:?} {} = {}",
                    binding.kind, binding.name, binding.initial
                );
            }
            for (index, op) in program.ops.iter().enumerate() {
                println!("{index:4}  {op:?}");
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
