// Copyright 2026 Anthropic PBC
// SPDX-License-Identifier: Apache-2.0

//! The IR for a function's body.
//!
//! Each variable gets an `alloca`, and LLVM moves the ones that it can to registers. An expression is a word: an `i64`,
//! or a `ptr` where the tokens show that it is an address, which tells LLVM more.

use crate::program::{Contents, Items};
use crate::tokens::{Part, Result};
use std::collections::BTreeSet;
use std::fmt::Write;

pub const DECLARATIONS: &str = "\
declare void @llvm.trap() noreturn nounwind
declare void @llvm.memcpy.p0.p0.i64(ptr, ptr, i64, i1)
declare void @llvm.memmove.p0.p0.i64(ptr, ptr, i64, i1)
declare void @llvm.memset.p0.i64(ptr, i8, i64, i1)
declare void @llvm.lifetime.start.p0(i64, ptr)
declare i32 @memcmp(ptr nocapture, ptr nocapture, i64) nounwind willreturn memory(argmem: read)
declare i64 @llvm.ctlz.i64(i64, i1)
declare i64 @llvm.cttz.i64(i64, i1)
declare i64 @llvm.ctpop.i64(i64)
declare i64 @llvm.read_register.i64(metadata)
";

/// The intrinsics and routines that a module declares only once it uses them.
#[derive(Default)]
struct Declared(BTreeSet<String>);

#[derive(Clone)]
enum Value {
    Word(String),
    Pointer(String),
}
use Value::{Pointer, Word};

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Pointer,
    /// So many bits.
    Word(&'static str),
    Memory,
}

#[derive(Clone, Copy)]
struct Home {
    depth: u64,
    size: u64,
    kind: Kind,
}

/// Something in the frame, whose first byte is at this depth.
struct Object {
    depth: u64,
    size: u64,
    name: String,
    is_pointer: bool,
}

/// Which copy of a function to write, and what it calls for itself.
pub struct Copy<'a> {
    pub item: &'a str,
    pub name: &'a str,
    pub itself: &'a str,
    pub attributes: &'a str,
}

struct Writer<'a, 'b> {
    items: &'b Items<'a>,
    copy: &'b Copy<'b>,
    tokens: Part<'b>,
    /// Later ones hide earlier ones.
    frame: Vec<Object>,
    allocas: String,
    code: String,
    count: usize,
    /// Where each enclosing block or loop is left to.
    exits: Vec<usize>,
    result: Kind,
    declared: Declared,
}

const RESULT_DEPTH: u64 = 16;

fn kind(token: &str) -> Result<Kind> {
    Ok(match token {
        "pointer" => Kind::Pointer,
        "8" => Kind::Word("8"),
        "16" => Kind::Word("16"),
        "32" => Kind::Word("32"),
        "64" => Kind::Word("64"),
        "memory" => Kind::Memory,
        other => return Err(format!("there is no kind of value {other}")),
    })
}

fn type_of(kind: Kind) -> String {
    match kind {
        Kind::Pointer => "ptr".into(),
        Kind::Word(width) => format!("i{width}"),
        Kind::Memory => "void".into(),
    }
}

fn padded(size: u64) -> u64 {
    size.div_ceil(8) * 8
}

impl<'b> Writer<'_, 'b> {
    fn fresh(&mut self) -> String {
        self.count += 1;
        format!("%v{}", self.count)
    }

    fn line(&mut self, text: &str) {
        self.code.push_str("  ");
        self.code.push_str(text);
        self.code.push('\n');
    }

    fn define(&mut self, text: &str) -> String {
        let name = self.fresh();
        self.line(&format!("{name} = {text}"));
        name
    }

    fn label(&mut self) -> usize {
        self.count += 1;
        self.count
    }

    fn start(&mut self, label: usize) {
        writeln!(self.code, "b{label}:").unwrap();
    }

    fn jump(&mut self, label: usize) {
        self.line(&format!("br label %b{label}"));
    }

    /// Ends a block whose end is never reached. What follows it in MIR is dead, but needs a block.
    fn never(&mut self) {
        let next = self.label();
        self.start(next);
    }

    fn to_word(&mut self, value: Value) -> String {
        match value {
            Word(it) => it,
            Pointer(it) => self.define(&format!("ptrtoint ptr {it} to i64")),
        }
    }

    fn to_pointer(&mut self, value: Value) -> String {
        match value {
            Pointer(it) => it,
            Word(it) => self.define(&format!("inttoptr i64 {it} to ptr")),
        }
    }

    fn word(&mut self) -> Result<String> {
        let value = self.value()?;
        Ok(self.to_word(value))
    }

    /// An address. A sum's first operand is the one that points to something.
    fn address(&mut self) -> Result<String> {
        if self.tokens.peek()? != "add" {
            let value = self.value()?;
            return Ok(self.to_pointer(value));
        }
        self.tokens.next()?;
        let base = self.address()?;
        let offset = self.word()?;
        Ok(self.define(&format!("getelementptr i8, ptr {base}, i64 {offset}")))
    }

    fn object(&self, depth: u64) -> Result<&Object> {
        let holds = |it: &&Object| depth <= it.depth && depth > it.depth - padded(it.size);
        self.frame.iter().rev().find(holds).ok_or_else(|| format!("nothing is at depth {depth}"))
    }

    fn below(&mut self, depth: u64) -> String {
        // A value of no bytes has no place.
        let Ok(it) = self.object(depth) else { return "inttoptr (i64 16 to ptr)".into() };
        let (name, offset) = (it.name.clone(), it.depth - depth);
        if offset == 0 { name } else { self.define(&format!("getelementptr i8, ptr {name}, i64 {offset}")) }
    }

    fn load(&mut self, width: &str, address: &str) -> String {
        let bits = self.define(&format!("load i{width}, ptr {address}, align 1"));
        self.widen(width, &bits)
    }

    fn widen(&mut self, width: &str, bits: &str) -> String {
        if width == "64" { bits.into() } else { self.define(&format!("zext i{width} {bits} to i64")) }
    }

    fn narrow(&mut self, width: &str, word: &str) -> String {
        if width == "64" { word.into() } else { self.define(&format!("trunc i64 {word} to i{width}")) }
    }

    fn to_float(&mut self, format: &str, word: &str) -> String {
        let bits = if format == "float" { "32" } else { "64" };
        let narrow = self.narrow(bits, word);
        self.define(&format!("bitcast i{bits} {narrow} to {format}"))
    }

    fn from_float(&mut self, format: &str, float: &str) -> String {
        let bits = if format == "float" { "32" } else { "64" };
        let word = self.define(&format!("bitcast {format} {float} to i{bits}"));
        self.widen(bits, &word)
    }

    fn truth(&mut self, test: &str) -> String {
        let bit = self.define(test);
        self.define(&format!("zext i1 {bit} to i64"))
    }

    fn long(&mut self, low: &str, high: &str) -> String {
        let low = self.define(&format!("zext i64 {low} to i128"));
        let high = self.define(&format!("zext i64 {high} to i128"));
        let high = self.define(&format!("shl i128 {high}, 64"));
        self.define(&format!("or i128 {high}, {low}"))
    }

    fn call_declared(&mut self, ty: &str, name: &str, parameters: &str, arguments: &str) -> String {
        self.declared.0.insert(format!("declare {ty} @{name}({parameters})"));
        self.define(&format!("call {ty} @{name}({arguments})"))
    }

    /// Whether the next word may be computed where its value isn't wanted.
    fn is_safe(&self, part: &mut Part) -> Result<bool> {
        Ok(match part.next()? {
            "number" | "below" | "address_of" => {
                part.next()?;
                true
            }
            "thread_pointer" => true,
            "zero_extend" | "sign_extend" => {
                part.next()?;
                self.is_safe(part)?
            }
            "leading_zeros" | "trailing_zeros" | "count_ones" => self.is_safe(part)?,
            "add" | "subtract" | "multiply" | "multiply_high" | "and" | "or" | "xor" | "shift_left" | "shift_right"
            | "shift_right_signed" | "is_equal" | "is_below" | "is_less" => self.is_safe(part)? && self.is_safe(part)?,
            "choose" => self.is_safe(part)? && self.is_safe(part)? && self.is_safe(part)?,
            // A variable is always there.
            "load" => {
                part.next()?;
                part.next()? == "below" && part.next().is_ok()
            }
            _ => false,
        })
    }

    fn value(&mut self) -> Result<Value> {
        let op = self.tokens.next()?;
        Ok(Word(match op {
            "number" => (self.tokens.number()? as i64).to_string(),
            "below" => {
                let depth = self.tokens.number()?;
                return Ok(Pointer(self.below(depth)));
            }
            "address_of" => {
                let item = self.tokens.next()?;
                return Ok(Pointer(self.items.address(item)?));
            }
            "thread_pointer" => self.define("call i64 @llvm.read_register.i64(metadata !0)"),
            "load" => {
                let width = self.tokens.next()?;
                let is_pointer = width == "64"
                    && self.tokens.peek()? == "below"
                    && self.tokens.rest[1].parse().is_ok_and(|depth| {
                        self.object(depth).is_ok_and(|it| it.is_pointer && it.depth == depth)
                    });
                let address = self.address()?;
                if is_pointer {
                    return Ok(Pointer(self.define(&format!("load ptr, ptr {address}, align 1"))));
                }
                self.load(width, &address)
            }
            "zero_extend" | "sign_extend" => {
                let width = self.tokens.next()?;
                let word = self.word()?;
                let narrow = self.narrow(width, &word);
                if width == "64" {
                    narrow
                } else {
                    let op = if op == "zero_extend" { "zext" } else { "sext" };
                    self.define(&format!("{op} i{width} {narrow} to i64"))
                }
            }
            "leading_zeros" | "trailing_zeros" => {
                let word = self.word()?;
                let name = if op == "leading_zeros" { "ctlz" } else { "cttz" };
                self.define(&format!("call i64 @llvm.{name}.i64(i64 {word}, i1 false)"))
            }
            "count_ones" => {
                let word = self.word()?;
                self.define(&format!("call i64 @llvm.ctpop.i64(i64 {word})"))
            }
            "add" | "subtract" => {
                let first = self.value()?;
                let second = self.value()?;
                match (first, second) {
                    (Pointer(base), Word(offset)) => {
                        let offset =
                            if op == "add" { offset } else { self.define(&format!("sub i64 0, {offset}")) };
                        return Ok(Pointer(self.define(&format!("getelementptr i8, ptr {base}, i64 {offset}"))));
                    }
                    (first, second) => {
                        let first = self.to_word(first);
                        let second = self.to_word(second);
                        let op = if op == "add" { "add" } else { "sub" };
                        self.define(&format!("{op} i64 {first}, {second}"))
                    }
                }
            }
            "multiply" | "divide" | "remainder" | "and" | "or" | "xor" => {
                let first = self.word()?;
                let second = self.word()?;
                let op = match op {
                    "multiply" => "mul",
                    "divide" => "udiv",
                    "remainder" => "urem",
                    same => same,
                };
                self.define(&format!("{op} i64 {first}, {second}"))
            }
            "multiply_high" => {
                let first = self.word()?;
                let second = self.word()?;
                let first = self.define(&format!("zext i64 {first} to i128"));
                let second = self.define(&format!("zext i64 {second} to i128"));
                let product = self.define(&format!("mul nuw i128 {first}, {second}"));
                let high = self.define(&format!("lshr i128 {product}, 64"));
                self.define(&format!("trunc i128 {high} to i64"))
            }
            "shift_left" | "shift_right" | "shift_right_signed" => {
                let first = self.word()?;
                let second = self.word()?;
                let amount = self.define(&format!("and i64 {second}, 63"));
                let op = match op {
                    "shift_left" => "shl",
                    "shift_right" => "lshr",
                    _ => "ashr",
                };
                self.define(&format!("{op} i64 {first}, {amount}"))
            }
            "is_equal" | "is_below" | "is_less" => {
                let test = match op {
                    "is_equal" => "eq",
                    "is_below" => "ult",
                    _ => "slt",
                };
                let first = self.value()?;
                let second = self.value()?;
                match (first, second) {
                    (Pointer(first), Pointer(second)) => self.truth(&format!("icmp {test} ptr {first}, {second}")),
                    (first, second) => {
                        let first = self.to_word(first);
                        let second = self.to_word(second);
                        self.truth(&format!("icmp {test} i64 {first}, {second}"))
                    }
                }
            }
            "choose" => return self.choose(),
            "long_quotient" | "long_remainder" => {
                let half = self.tokens.next()?;
                let words = [self.word()?, self.word()?, self.word()?, self.word()?];
                let first = self.long(&words[0], &words[1]);
                let second = self.long(&words[2], &words[3]);
                let op = if op == "long_quotient" { "udiv" } else { "urem" };
                let mut result = self.define(&format!("{op} i128 {first}, {second}"));
                if half == "high" {
                    result = self.define(&format!("lshr i128 {result}, 64"));
                }
                self.define(&format!("trunc i128 {result} to i64"))
            }
            "compare_bytes" => {
                let first = self.address()?;
                let second = self.address()?;
                let count = self.word()?;
                let order = self.define(&format!("call i32 @memcmp(ptr {first}, ptr {second}, i64 {count})"));
                let above = self.truth(&format!("icmp sgt i32 {order}, 0"));
                let below = self.truth(&format!("icmp slt i32 {order}, 0"));
                self.define(&format!("sub i64 {above}, {below}"))
            }
            "atomic_load" => {
                let width = self.tokens.next()?;
                let address = self.address()?;
                let bytes = bytes_in(width)?;
                let bits = self.define(&format!("load atomic i{width}, ptr {address} seq_cst, align {bytes}"));
                self.widen(width, &bits)
            }
            "atomic_update" => {
                let (name, width) = (self.tokens.next()?, self.tokens.next()?);
                let address = self.address()?;
                let word = self.word()?;
                let new = self.narrow(width, &word);
                let old = self.define(&format!("atomicrmw {name} ptr {address}, i{width} {new} seq_cst"));
                self.widen(width, &old)
            }
            "atomic_exchange" => {
                let width = self.tokens.next()?;
                let address = self.address()?;
                let (expected, new) = (self.word()?, self.word()?);
                let (expected, new) = (self.narrow(width, &expected), self.narrow(width, &new));
                let pair = self.define(&format!(
                    "cmpxchg ptr {address}, i{width} {expected}, i{width} {new} seq_cst seq_cst"
                ));
                let old = self.define(&format!("extractvalue {{ i{width}, i1 }} {pair}, 0"));
                self.widen(width, &old)
            }
            _ => match op.strip_prefix("float_") {
                Some(name) => self.float(name)?,
                None => return Err(format!("there is no word {op}")),
            },
        }))
    }

    fn float(&mut self, op: &str) -> Result<String> {
        match op {
            "cast" => {
                let (from, to) = (self.tokens.next()?, self.tokens.next()?);
                let word = self.word()?;
                let old = self.to_float(from, &word);
                let new = match (from, to) {
                    ("float", "double") => self.define(&format!("fpext float {old} to double")),
                    ("double", "float") => self.define(&format!("fptrunc double {old} to float")),
                    _ => old,
                };
                return Ok(self.from_float(to, &new));
            }
            "from" => {
                let (sign, width, format) = (self.tokens.next()?, self.tokens.next()?, self.tokens.next()?);
                let word = self.word()?;
                let narrow = self.narrow(width, &word);
                let op = if sign == "signed" { "sitofp" } else { "uitofp" };
                let float = self.define(&format!("{op} i{width} {narrow} to {format}"));
                return Ok(self.from_float(format, &float));
            }
            "to" => {
                let (sign, width, format) = (self.tokens.next()?, self.tokens.next()?, self.tokens.next()?);
                let word = self.word()?;
                let float = self.to_float(format, &word);
                let op = if sign == "signed" { "fptosi" } else { "fptoui" };
                let name = format!("llvm.{op}.sat.i{width}.{}", suffix(format));
                let bits = self.call_declared(&format!("i{width}"), &name, format, &format!("{format} {float}"));
                return Ok(self.widen(width, &bits));
            }
            _ => {}
        }
        let format = self.tokens.next()?;
        let first = self.word()?;
        let first = self.to_float(format, &first);
        let result = match op {
            "is_nan" => return Ok(self.truth(&format!("fcmp uno {format} {first}, {first}"))),
            "sqrt" | "trunc" | "floor" | "ceil" | "round" | "roundeven" => {
                let name = format!("llvm.{op}.{}", suffix(format));
                self.call_declared(format, &name, format, &format!("{format} {first}"))
            }
            _ => {
                let second = self.word()?;
                let second = self.to_float(format, &second);
                let test = match op {
                    "add" | "sub" | "mul" | "div" => {
                        let result = self.define(&format!("f{op} {format} {first}, {second}"));
                        return Ok(self.from_float(format, &result));
                    }
                    "mul_add" => {
                        let third = self.word()?;
                        let third = self.to_float(format, &third);
                        let result = self.call_declared(
                            format,
                            &format!("llvm.fma.{}", suffix(format)),
                            &[format; 3].join(", "),
                            &format!("{format} {first}, {format} {second}, {format} {third}"),
                        );
                        return Ok(self.from_float(format, &result));
                    }
                    "eq" => "oeq",
                    "ne" => "une",
                    "lt" => "olt",
                    "le" => "ole",
                    "gt" => "ogt",
                    "ge" => "oge",
                    other => return Err(format!("there is no word float_{other}")),
                };
                return Ok(self.truth(&format!("fcmp {test} {format} {first}, {second}")));
            }
        };
        Ok(self.from_float(format, &result))
    }

    fn choose(&mut self) -> Result<Value> {
        let mut ahead = Part { rest: self.tokens.rest };
        self.skip(&mut ahead)?;
        let mut safe = Part { rest: ahead.rest };
        let is_safe = self.is_safe(&mut safe)? && self.is_safe(&mut safe)?;
        let test = self.word()?;
        let test = self.define(&format!("icmp ne i64 {test}, 0"));
        if is_safe {
            let first = self.value()?;
            let second = self.value()?;
            return Ok(match (first, second) {
                (Pointer(first), Pointer(second)) => {
                    Pointer(self.define(&format!("select i1 {test}, ptr {first}, ptr {second}")))
                }
                (first, second) => {
                    let first = self.to_word(first);
                    let second = self.to_word(second);
                    Word(self.define(&format!("select i1 {test}, i64 {first}, i64 {second}")))
                }
            });
        }
        // A block of its own follows each side, since a side may have blocks.
        let labels = [self.label(), self.label(), self.label(), self.label(), self.label()];
        self.line(&format!("br i1 {test}, label %b{}, label %b{}", labels[0], labels[2]));
        self.start(labels[0]);
        let first = self.word()?;
        self.jump(labels[1]);
        self.start(labels[1]);
        self.jump(labels[4]);
        self.start(labels[2]);
        let second = self.word()?;
        self.jump(labels[3]);
        self.start(labels[3]);
        self.jump(labels[4]);
        self.start(labels[4]);
        Ok(Word(self.define(&format!("phi i64 [ {first}, %b{} ], [ {second}, %b{} ]", labels[1], labels[3]))))
    }

    /// Moves past a word.
    fn skip(&self, part: &mut Part) -> Result<()> {
        let (values, words) = match part.next()? {
            "number" | "below" | "address_of" => (1, 0),
            "thread_pointer" => (0, 0),
            "zero_extend" | "sign_extend" | "load" => (1, 1),
            "leading_zeros" | "trailing_zeros" | "count_ones" => (0, 1),
            "choose" | "compare_bytes" => (0, 3),
            "long_quotient" | "long_remainder" => (1, 4),
            _ => (0, 2),
        };
        for _ in 0..values {
            part.next()?;
        }
        for _ in 0..words {
            self.skip(part)?;
        }
        Ok(())
    }

    fn home(&mut self) -> Result<Home> {
        Ok(Home { depth: self.tokens.number()?, size: self.tokens.number()?, kind: kind(self.tokens.next()?)? })
    }

    fn set(&mut self, home: Home, value: Value) -> Result<()> {
        if home.size == 0 {
            return Ok(());
        }
        let to = self.below(home.depth);
        self.store(&(home.size * 8).to_string(), &to, value)
    }

    fn store(&mut self, width: &str, to: &str, value: Value) -> Result<()> {
        match value {
            Pointer(it) if width == "64" => self.line(&format!("store ptr {it}, ptr {to}, align 1")),
            value => {
                bytes_in(width)?;
                let word = self.to_word(value);
                let bits = self.narrow(width, &word);
                self.line(&format!("store i{width} {bits}, ptr {to}, align 1"));
            }
        }
        Ok(())
    }

    fn statement(&mut self) -> Result<()> {
        match self.tokens.next()? {
            "skip" => {}
            "then" => {
                self.statement()?;
                // Bodies are long, so this doesn't recurse for each statement.
                while self.tokens.peek()? == "then" {
                    self.tokens.next()?;
                    self.statement()?;
                }
                self.statement()?;
            }
            "store" => {
                let width = self.tokens.next()?;
                let to = self.address()?;
                let value = self.value()?;
                self.store(width, &to, value)?;
            }
            "store_long" => {
                let to = self.address()?;
                let low = self.word()?;
                let high = self.word()?;
                self.line(&format!("store i64 {low}, ptr {to}, align 1"));
                let next = self.define(&format!("getelementptr i8, ptr {to}, i64 8"));
                self.line(&format!("store i64 {high}, ptr {next}, align 1"));
            }
            "copy" => {
                let size = self.tokens.number()?;
                let to = self.address()?;
                let from = self.address()?;
                if size != 0 {
                    self.line(&format!("call void @llvm.memcpy.p0.p0.i64(ptr {to}, ptr {from}, i64 {size}, i1 false)"));
                }
            }
            "move_bytes" => {
                let to = self.address()?;
                let from = self.address()?;
                let count = self.word()?;
                self.line(&format!("call void @llvm.memmove.p0.p0.i64(ptr {to}, ptr {from}, i64 {count}, i1 false)"));
            }
            "fill_bytes" => {
                let to = self.address()?;
                let byte = self.word()?;
                let count = self.word()?;
                let byte = self.narrow("8", &byte);
                self.line(&format!("call void @llvm.memset.p0.i64(ptr {to}, i8 {byte}, i64 {count}, i1 false)"));
            }
            "spread" => self.spread()?,
            "set" => {
                let home = self.home()?;
                let value = self.value()?;
                self.set(home, value)?;
            }
            "slot" => {
                let (depth, size, align) = (self.tokens.number()?, self.tokens.number()?, self.tokens.number()?);
                self.place(depth, size, align.max(8), false);
                if size != 0 {
                    let name = self.frame.last().map(|it| it.name.clone()).unwrap_or_default();
                    self.line(&format!("call void @llvm.lifetime.start.p0(i64 {size}, ptr {name})"));
                }
            }
            "atomic_store" => {
                let width = self.tokens.next()?;
                let address = self.address()?;
                let word = self.word()?;
                let bits = self.narrow(width, &word);
                let bytes = bytes_in(width)?;
                self.line(&format!("store atomic i{width} {bits}, ptr {address} seq_cst, align {bytes}"));
            }
            "fence" => self.line("fence seq_cst"),
            "routine" => self.routine()?,
            "call" => self.call()?,
            "if" => {
                let test = self.word()?;
                let test = self.define(&format!("icmp ne i64 {test}, 0"));
                let (first, second, end) = (self.label(), self.label(), self.label());
                self.line(&format!("br i1 {test}, label %b{first}, label %b{second}"));
                self.start(first);
                self.statement()?;
                self.jump(end);
                self.start(second);
                self.statement()?;
                self.jump(end);
                self.start(end);
            }
            "block" => {
                let end = self.label();
                self.exits.push(end);
                self.statement()?;
                self.exits.pop();
                self.jump(end);
                self.start(end);
            }
            "loop" => {
                let top = self.label();
                self.jump(top);
                self.start(top);
                self.exits.push(top);
                self.statement()?;
                self.exits.pop();
                self.jump(top);
                self.never();
            }
            "exit" => {
                let depth = self.tokens.number()? as usize;
                let index = self.exits.len().checked_sub(depth + 1).ok_or("an exit leaves too much")?;
                self.jump(self.exits[index]);
                self.never();
            }
            "return" => {
                let value = self.value()?;
                let (ty, it) = (type_of(self.result), self.passed(self.result, value));
                self.line(&format!("ret {ty} {it}"));
                self.never();
            }
            "return_nothing" => {
                self.line("ret void");
                self.never();
            }
            "trap" => {
                self.tokens.next()?;
                self.trap();
            }
            "unreachable" => {
                self.line("unreachable");
                self.never();
            }
            other => return Err(format!("there is no statement {other}")),
        }
        Ok(())
    }

    fn trap(&mut self) {
        self.line("call void @llvm.trap()");
        self.line("unreachable");
        self.never();
    }

    /// The first of `count` elements is there, and becomes all of them.
    fn spread(&mut self) -> Result<()> {
        let to = self.address()?;
        let (size, count) = (self.tokens.number()?, self.tokens.number()?);
        if count < 2 || size == 0 {
            return Ok(());
        }
        let whole = [1, 2, 4, 8].contains(&size);
        let ty = format!("i{}", size * 8);
        let first = if whole { self.define(&format!("load {ty}, ptr {to}, align 1")) } else { String::new() };
        let (before, top, end) = (self.label(), self.label(), self.label());
        self.jump(before);
        self.start(before);
        self.jump(top);
        self.start(top);
        let (index, next) = (self.fresh(), self.fresh());
        self.line(&format!("{index} = phi i64 [ 1, %b{before} ], [ {next}, %b{top} ]"));
        let offset = self.define(&format!("mul nuw i64 {index}, {size}"));
        let at = self.define(&format!("getelementptr i8, ptr {to}, i64 {offset}"));
        if whole {
            self.line(&format!("store {ty} {first}, ptr {at}, align 1"));
        } else {
            self.line(&format!("call void @llvm.memcpy.p0.p0.i64(ptr {at}, ptr {to}, i64 {size}, i1 false)"));
        }
        self.line(&format!("{next} = add nuw i64 {index}, 1"));
        let is_done = self.define(&format!("icmp eq i64 {next}, {count}"));
        self.line(&format!("br i1 {is_done}, label %b{end}, label %b{top}"));
        self.start(end);
        Ok(())
    }

    fn routine(&mut self) -> Result<()> {
        let name = crate::routines::symbol(self.tokens.next()?);
        let count = self.tokens.number()?;
        let mut arguments = Vec::new();
        for _ in 0..count {
            arguments.push(format!("i64 {}", self.word()?));
        }
        let home = self.home()?;
        arguments.resize(6, "i64 0".into());
        let result =
            self.call_declared("i64", &format!("rattle_call_{name}"), &["i64"; 6].join(", "), &arguments.join(", "));
        self.set(home, Word(result))
    }

    fn call(&mut self) -> Result<()> {
        let is_known = self.tokens.peek()? == "address_of";
        let callee = self.tokens.rest[1];
        let is_stub = is_known && matches!(self.items.find(callee)?.contents, Contents::Stub);
        let mut target = self.address()?;
        if is_known && callee == self.copy.item {
            target = format!("@{}", self.copy.itself);
        }
        let count = self.tokens.number()?;
        let mut arguments = Vec::new();
        for _ in 0..count {
            let kind = kind(self.tokens.next()?)?;
            let value = self.value()?;
            let ty = if kind == Kind::Memory { "ptr".into() } else { type_of(kind) };
            arguments.push(format!("{ty} {}", self.passed(kind, value)));
        }
        let home = self.home()?;
        if is_stub {
            self.trap();
            return Ok(());
        }
        if home.kind == Kind::Memory {
            let to = self.below(home.depth);
            arguments.insert(0, format!("ptr {to}"));
            self.line(&format!("call void {target}({}) #1", arguments.join(", ")));
            return Ok(());
        }
        let ty = type_of(home.kind);
        let result = self.define(&format!("call {ty} {target}({}) #1", arguments.join(", ")));
        let result = self.received(home.kind, result);
        self.set(home, result)
    }

    /// A value as a function takes it or gives it.
    fn passed(&mut self, kind: Kind, value: Value) -> String {
        match kind {
            Kind::Word(width) => {
                let word = self.to_word(value);
                self.narrow(width, &word)
            }
            _ => self.to_pointer(value),
        }
    }

    fn received(&mut self, kind: Kind, value: String) -> Value {
        match kind {
            Kind::Word(width) => Word(self.widen(width, &value)),
            _ => Pointer(value),
        }
    }

    fn place(&mut self, depth: u64, size: u64, align: u64, is_pointer: bool) {
        if size == 0 {
            // It may still be pointed to.
            self.frame.push(Object { depth, size, name: format!("inttoptr (i64 {align} to ptr)"), is_pointer });
            return;
        }
        let name = self.fresh();
        writeln!(self.allocas, "  {name} = alloca [{size} x i8], align {align}").unwrap();
        self.frame.push(Object { depth, size, name, is_pointer });
    }
}

fn bytes_in(width: &str) -> Result<u64> {
    match width {
        "8" => Ok(1),
        "16" => Ok(2),
        "32" => Ok(4),
        "64" => Ok(8),
        other => Err(format!("no word has {other} bits")),
    }
}

fn suffix(format: &str) -> &'static str {
    if format == "float" { "f32" } else { "f64" }
}

pub struct Function {
    pub code: String,
    pub declarations: BTreeSet<String>,
}

/// How many copies of a function call each other in a ring, so that LLVM can build all but one into the first. It never
/// builds a function into itself. A small one that calls itself spends most of its time on calls.
pub fn copies(item: &str, tokens: &[&str]) -> usize {
    let calls = tokens.windows(3).filter(|it| it[..] == ["call", "address_of", item]).count();
    if calls == 0 {
        return 1;
    }
    let (mut copies, mut total, mut layer) = (1, tokens.len(), tokens.len());
    loop {
        layer *= calls;
        total += layer;
        if copies == 4 || total > MOST_TOKENS {
            return copies;
        }
        copies += 1;
    }
}

const MOST_TOKENS: usize = 3000;

pub fn function(items: &Items, copy: &Copy, tokens: &[&str]) -> Result<Function> {
    let Copy { name, attributes, .. } = copy;
    let mut tokens = Part { rest: tokens };
    let count = tokens.number()? as usize;
    let result = kind(tokens.next()?)?;
    let mut it = Writer {
        items,
        copy,
        tokens,
        frame: Vec::new(),
        allocas: String::new(),
        code: String::new(),
        count: 0,
        exits: Vec::new(),
        result,
        declared: Declared::default(),
    };
    let mut homes = Vec::new();
    while it.tokens.peek()? != "end" {
        homes.push(it.home()?);
    }
    it.tokens.next()?;
    for home in &homes {
        let align = if home.size >= 16 { 16 } else { 8 };
        it.place(home.depth, home.size, align, home.kind == Kind::Pointer);
    }
    let mut parameters = Vec::new();
    if result == Kind::Memory {
        parameters.push("ptr %result".to_string());
        it.place(RESULT_DEPTH, 8, 8, true);
        let to = it.below(RESULT_DEPTH);
        it.line(&format!("store ptr %result, ptr {to}"));
    }
    for (index, &home) in homes.iter().take(count).enumerate() {
        let value = format!("%p{index}");
        if home.kind == Kind::Memory {
            parameters.push(format!("ptr {value}"));
            if home.size != 0 {
                let to = it.below(home.depth);
                let size = home.size;
                it.line(&format!("call void @llvm.memcpy.p0.p0.i64(ptr {to}, ptr {value}, i64 {size}, i1 false)"));
            }
        } else {
            parameters.push(format!("{} {value}", type_of(home.kind)));
            let value = it.received(home.kind, value);
            it.set(home, value)?;
        }
    }
    it.statement()?;
    if !it.tokens.rest.is_empty() {
        return Err("tokens are left over".into());
    }
    it.line("unreachable");
    let code = format!(
        "define internal {} @{name}({}) #0 {attributes}{{\n{}{}}}\n",
        type_of(result),
        parameters.join(", "),
        it.allocas,
        it.code
    );
    Ok(Function { code, declarations: it.declared.0 })
}
