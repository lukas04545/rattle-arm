// Copyright 2026 Anthropic PBC
// SPDX-License-Identifier: Apache-2.0

//! The items of a program, and the IR for its data.

use crate::body;
use crate::tokens::{Result, Tokens};
use std::collections::{BTreeSet, HashMap};
use std::fmt::Write;

pub enum Chunk<'a> {
    Bytes(Vec<u8>),
    Zeros(u64),
    Pointer(&'a str, u64),
}

pub enum Contents<'a> {
    Function(Vec<&'a str>),
    /// A function that can't be compiled.
    Stub,
    Data { is_constant: bool, align: u64, chunks: Vec<Chunk<'a>> },
    Local { size: u64, align: u64 },
}

pub struct Item<'a> {
    pub text: &'a str,
    pub name: String,
    pub contents: Contents<'a>,
}

pub struct Items<'a> {
    pub list: Vec<Item<'a>>,
    pub by_text: HashMap<&'a str, usize>,
}

impl<'a> Items<'a> {
    pub fn find(&self, text: &str) -> Result<&Item<'a>> {
        self.by_text.get(text).map(|&index| &self.list[index]).ok_or_else(|| format!("there is no {text}"))
    }

    /// A constant expression for what MIR takes to be the item's address.
    pub fn address(&self, text: &str) -> Result<String> {
        if text == "static_item 2001" {
            return Ok("@rattle_inputs".into());
        }
        let name = &self.find(text)?.name;
        // A descriptor here is two words long, and what points to a function still points past it.
        Ok(if is_descriptor(text) { offset(name, 8) } else { format!("@{name}") })
    }
}

fn is_descriptor(text: &str) -> bool {
    text.starts_with("descriptor_item ")
}

fn offset(name: &str, by: u64) -> String {
    if by == 0 { format!("@{name}") } else { format!("getelementptr (i8, ptr @{name}, i64 {by})") }
}

fn chunks<'a>(tokens: &mut Tokens<'a>) -> Result<Vec<Chunk<'a>>> {
    let mut chunks = Vec::new();
    loop {
        chunks.push(match tokens.next()? {
            "end" => return Ok(chunks),
            "zeros" => Chunk::Zeros(tokens.number()?),
            "pointer" => Chunk::Pointer(tokens.next()?, tokens.number()?),
            "bytes" => {
                let mut bytes = Vec::new();
                loop {
                    match tokens.next()? {
                        "end" => break Chunk::Bytes(bytes),
                        byte => bytes.push(byte.parse().map_err(|_| format!("{byte} is no byte"))?),
                    }
                }
            }
            other => return Err(format!("there is no chunk {other}")),
        });
    }
}

pub fn read(text: &str) -> Result<Items<'_>> {
    let mut tokens = Tokens::new(text);
    let mut items = Items { list: Vec::new(), by_text: HashMap::new() };
    let mut missing = Vec::new();
    while let Some(kind) = tokens.try_next() {
        let text = tokens.next()?;
        let contents = match kind {
            "missing" => {
                missing.push(text);
                continue;
            }
            "function" => {
                let mut body = Vec::new();
                loop {
                    match tokens.next()? {
                        "done" => break,
                        token => body.push(token),
                    }
                }
                if body.contains(&"invalid") { Contents::Stub } else { Contents::Function(body) }
            }
            "constant" | "variable" => {
                let align = tokens.number()?;
                Contents::Data { is_constant: kind == "constant", align, chunks: chunks(&mut tokens)? }
            }
            "local" => Contents::Local { size: tokens.number()?, align: tokens.number()? },
            other => return Err(format!("there is no kind of item {other}")),
        };
        let letter = text.chars().next().unwrap_or('x');
        let name = format!("rattle_{letter}{}", items.list.len());
        items.by_text.insert(text, items.list.len());
        items.list.push(Item { text, name, contents });
    }
    if !missing.is_empty() {
        return Err(format!("the program needs, and has no MIR or layout for, {}", missing.join(", ")));
    }
    Ok(items)
}

pub fn stubs(items: &Items) -> String {
    let is_stub = |item: &&Item| matches!(item.contents, Contents::Stub);
    items.list.iter().filter(is_stub).map(|item| format!("{}\n", item.text)).collect()
}

fn data(items: &Items, chunks: &[Chunk]) -> Result<String> {
    let (mut types, mut values) = (Vec::new(), Vec::new());
    for chunk in chunks {
        let (ty, value) = match chunk {
            Chunk::Bytes(bytes) if bytes.is_empty() => continue,
            Chunk::Zeros(0) => continue,
            Chunk::Bytes(bytes) => {
                let text: String = bytes.iter().map(|byte| format!("\\{byte:02X}")).collect();
                (format!("[{} x i8]", bytes.len()), format!("c\"{text}\""))
            }
            Chunk::Zeros(size) => (format!("[{size} x i8]"), "zeroinitializer".into()),
            Chunk::Pointer(item, addend) => {
                let name = &items.find(item)?.name;
                let addend = if is_descriptor(item) { addend + 8 } else { *addend };
                ("ptr".into(), offset(name, addend))
            }
        };
        values.push(format!("{ty} {value}"));
        types.push(ty);
    }
    Ok(format!("<{{ {} }}> <{{ {} }}>", types.join(", "), values.join(", ")))
}

pub fn to_ir(items: &Items, main: &str) -> Result<String> {
    let mut out = String::from(
        "target triple = \"aarch64-unknown-linux-gnu\"\n\
         @rattle_inputs = external hidden global [48 x i8], align 8\n\
         declare void @rattle_enter_thread()\n",
    );
    out.push_str(body::DECLARATIONS);
    let mut declarations = BTreeSet::new();
    for item in &items.list {
        let Item { name, text, contents } = item;
        writeln!(out, "\n; {text}").unwrap();
        match contents {
            Contents::Local { size, .. } => {
                writeln!(out, "@{name} = external hidden global [{size} x i8]").unwrap();
            }
            Contents::Data { chunks, .. } if is_descriptor(text) => {
                // The runtime starts a thread by way of the second word.
                let [Chunk::Pointer(function, 0)] = chunks[..] else { return Err(format!("{text} isn't a pointer")) };
                let function = &items.find(function)?.name;
                writeln!(
                    out,
                    "@{name} = internal constant {{ ptr, ptr }} {{ ptr @{function}, ptr @rattle_enter_thread }}, align 8"
                )
                .unwrap();
            }
            Contents::Data { is_constant, align, chunks } => {
                let kind = if *is_constant { "constant" } else { "global" };
                writeln!(out, "@{name} = internal {kind} {}, align {align}", data(items, chunks)?).unwrap();
            }
            Contents::Stub => {
                writeln!(out, "define internal void @{name}() #0 {{\n  call void @llvm.trap()\n  unreachable\n}}").unwrap();
            }
            Contents::Function(tokens) => {
                let copies = body::copies(text, tokens);
                let name_of = |index: usize| if index == 0 { name.clone() } else { format!("{name}.{index}") };
                for index in 0..copies {
                    let copy = body::Copy {
                        item: text,
                        name: &name_of(index),
                        itself: &name_of((index + 1) % copies),
                        attributes: if index == 0 { "" } else { "alwaysinline " },
                    };
                    let code = body::function(items, &copy, tokens).map_err(|error| format!("{text}: {error}"))?;
                    out.push_str(&code.code);
                    declarations.extend(code.declarations);
                }
            }
        }
    }
    let main = &items.find(main)?.name;
    writeln!(out, "\ndefine hidden i64 @rattle_main() #0 {{\n  %r = call i8 @{main}()\n  %w = zext i8 %r to i64\n  ret i64 %w\n}}").unwrap();
    for declaration in declarations {
        writeln!(out, "{declaration}").unwrap();
    }
    // A frame is touched from the top down, so that it can't skip the page that ends a stack.
    // x18 is Android's, and x26 has the address of the thread's locals.
    out.push_str(
        "\nattributes #0 = { nounwind \"probe-stack\"=\"inline-asm\" \
         \"target-features\"=\"+reserve-x18,+reserve-x26\" }\n",
    );
    out.push_str("attributes #1 = { nounwind }\n");
    out.push_str("!0 = !{!\"x26\"}\n");
    Ok(out)
}
