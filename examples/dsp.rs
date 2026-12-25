//! Inspect a node with cargo run --example dsp -- path/to/node.dsp
//! or pipe source code to cargo run --example dsp.
use std::{env, fs, io, process::ExitCode};
use synthen::dsp::{Op, Type};

fn instructions(ops: &[Op], types: &[Option<Type>]) {
    for (index, (op, ty)) in ops.iter().zip(types).enumerate() {
        let label = match ty {
            Some(Type::Float) => "float",
            Some(Type::Int) => "int",
            None => "",
        };
        println!("{index:4}  {label:5}  {op:?}");
    }
}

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
            for (index, function) in program.functions.iter().enumerate() {
                println!(
                    "Function({index}) {}({})",
                    function.name,
                    function.parameters.join(", ")
                );
                instructions(&function.ops, &function.types);
                println!("return {:?}", function.result);
            }
            println!("Node");
            for (slot, binding) in program.bindings.iter().enumerate() {
                let initial = binding
                    .integer
                    .map_or_else(|| binding.initial.to_string(), |n| n.to_string());
                let length = binding
                    .length
                    .map_or_else(String::new, |n| format!("[{n}]"));
                println!(
                    "Slot({slot}) {:?} {:?} {}{length} = {initial}",
                    binding.kind,
                    binding.ty(),
                    binding.name
                );
            }
            instructions(&program.ops, &program.types);
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
