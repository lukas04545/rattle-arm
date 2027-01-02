// Copyright 2026 Anthropic PBC
// SPDX-License-Identifier: Apache-2.0

//! rattle-llvm FLOW ROUTINES MAIN PROGRAM.ll ROUTINES.s STUBS: turns the tokens that `../src/Flow.antt` prints into
//! LLVM's IR, and the runtime's routines into assembly.
//!
//! MAIN is the item where the program starts. STUBS gets the functions that can't be compiled, which trap.

mod body;
mod program;
mod routines;
mod tokens;

use std::{env, fs, process::exit};

fn run() -> Result<(), String> {
    let arguments: Vec<String> = env::args().skip(1).collect();
    let [flow, routines, main, program, assembly, stubs] = &arguments[..] else {
        return Err("usage: rattle-llvm FLOW ROUTINES MAIN PROGRAM.ll ROUTINES.s STUBS".into());
    };
    let read = |path: &str| fs::read_to_string(path).map_err(|error| format!("{path}: {error}"));
    let write = |path: &str, text: &str| fs::write(path, text).map_err(|error| format!("{path}: {error}"));
    let flow = read(flow)?;
    let items = program::read(&flow)?;
    write(program, &program::to_ir(&items, main)?)?;
    write(assembly, &routines::to_assembly(&read(routines)?, &items)?)?;
    write(stubs, &program::stubs(&items))
}

fn main() {
    if let Err(message) = run() {
        eprintln!("error: {message}");
        exit(1);
    }
}
