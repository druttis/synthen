//! SPEC.md §22 – Kortare genereringstid i Win32-spelaren
use std::{path::Path, sync::atomic::AtomicBool};
use synthen::{
    export::{Precision, render_precision},
    packing::{Tools, timing},
};

fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [input, output, crinkler] = args.as_slice() else {
        return Err("Usage: render_time TRUSTED_SYNTHEN.asm NEW.exe Crinkler.exe".into());
    };
    let source = std::fs::read_to_string(input).map_err(|e| e.to_string())?;
    println!(
        "Input {:?}, CPU {}, {}",
        input,
        std::env::var("PROCESSOR_IDENTIFIER").unwrap_or_default(),
        match render_precision(&source) {
            Some(Precision::Extended) => "extended",
            Some(Precision::Float32) => "f32",
            None => "unknown",
        }
    );
    for line in source
        .lines()
        .filter(|l| l.starts_with("%define SAMPLE_RATE "))
    {
        println!("{line}")
    }
    let tools = Tools::detect(Some(Path::new(crinkler)))?;
    timing::measure(&tools, &source, Path::new(output), &AtomicBool::new(false))
}
