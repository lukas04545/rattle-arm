// Copyright 2026 Anthropic PBC
// SPDX-License-Identifier: Apache-2.0

//! The runtime's routines. They are code for the plain build's registers, so compiled code calls each by way of
//! `rattle_call` in `../support.S`.

use crate::program::{Contents, Items};
use crate::tokens::{Result, Tokens};
use std::fmt::Write;

/// A routine's name, such as `R.Spawn` or `(R.SystemCall 7)`, as an assembler takes it.
pub fn symbol(name: &str) -> String {
    name.chars().filter(|it| it.is_ascii_alphanumeric()).collect()
}

fn target(name: &str) -> String {
    match name {
        "main" => "rattle_enter_main".into(),
        "inputs" => "rattle_inputs".into(),
        other => format!("rattle_{}", symbol(other)),
    }
}

fn room(out: &mut String, section: &str, name: &str, size: u64, align: u64) {
    writeln!(out, "\n  .section {section}.{name}, \"aw\", %nobits").unwrap();
    writeln!(out, "  .balign {align}\n  .hidden {name}\n  .globl {name}\n{name}:\n  .zero {size}").unwrap();
}

pub fn to_assembly(text: &str, items: &Items) -> Result<String> {
    let mut tokens = Tokens::new(text);
    let mut out = String::new();
    while let Some(kind) = tokens.try_next() {
        let name = tokens.next()?;
        let own = target(name);
        if kind == "room" {
            room(&mut out, ".bss", &own, tokens.number()?, tokens.number()?);
            continue;
        }
        if kind != "routine" {
            return Err(format!("there is no kind of routine {kind}"));
        }
        let mut bytes: Vec<&str> = Vec::new();
        loop {
            match tokens.next()? {
                "end" => break,
                byte => bytes.push(byte),
            }
        }
        writeln!(out, "\n  .section .text.{own}, \"ax\"\n  .balign 16\n  .hidden {own}\n  .globl {own}\n{own}:").unwrap();
        let mut done = 0;
        let put = |out: &mut String, from: usize, to: usize| {
            for line in bytes[from..to].chunks(32) {
                writeln!(out, "  .byte {}", line.join(", ")).unwrap();
            }
        };
        loop {
            match tokens.next()? {
                "end" => break,
                offset => {
                    let offset = offset.parse().map_err(|_| format!("{offset} is no offset"))?;
                    put(&mut out, done, offset);
                    done = offset + 4;
                    writeln!(out, "  .word {} - .", target(tokens.next()?)).unwrap();
                }
            }
        }
        put(&mut out, done, bytes.len());
        let call = format!("rattle_call_{}", symbol(name));
        writeln!(out, "\n  .section .text.{call}, \"ax\"\n  .balign 4\n  .hidden {call}\n  .globl {call}\n{call}:").unwrap();
        writeln!(out, "  adrp x16, {own}\n  add x16, x16, :lo12:{own}\n  b rattle_call").unwrap();
    }
    for item in &items.list {
        if let Contents::Local { size, align } = item.contents {
            room(&mut out, ".locals", &item.name, size, align);
        }
    }
    Ok(out)
}
