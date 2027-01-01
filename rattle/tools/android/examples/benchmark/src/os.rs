// Copyright 2026 Anthropic PBC
// SPDX-License-Identifier: Apache-2.0

//! What main.rt uses of bootstrap/arm64/system, for rustc.

use std::io::{Read, Write, stdin, stdout};

pub fn read_all(_: u32, bytes: &mut [u8]) -> bool {
    stdin().read_exact(bytes).is_ok()
}

pub fn write_all(_: u32, bytes: &[u8]) -> bool {
    let mut output = stdout();
    output.write_all(bytes).is_ok() && output.flush().is_ok()
}
