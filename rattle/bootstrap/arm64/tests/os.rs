// Copyright 2026 Anthropic PBC
// SPDX-License-Identifier: Apache-2.0

//! ../system for rustc on x86-64 Linux, so that check.sh can compile the test with it too.

use std::io::Write;

unsafe extern "C" {
    fn syscall(number: i64, a: u64, b: u64, c: u64, d: u64) -> i64;
    fn __errno_location() -> *const i32;
}

unsafe fn call(number: i64, a: u64, b: u64, c: u64, d: u64) -> isize {
    unsafe {
        let result = syscall(number, a, b, c, d);
        if result < 0 { -(*__errno_location() as isize) } else { result as isize }
    }
}

pub unsafe fn openat(directory: u32, path: *const u8, flags: u32, mode: u32) -> isize {
    unsafe { call(257, directory as u64, path as u64, flags as u64, mode as u64) }
}

pub unsafe fn close(file: u32) -> isize {
    unsafe { call(3, file as u64, 0, 0, 0) }
}

pub unsafe fn read(file: u32, bytes: *mut u8, size: usize) -> isize {
    unsafe { call(0, file as u64, bytes as u64, size as u64, 0) }
}

pub fn write_all(_: u32, bytes: &[u8]) -> bool {
    std::io::stdout().write_all(bytes).is_ok()
}

pub unsafe fn spawn<T: 'static>(entry: unsafe fn(*mut T), argument: *mut T, _: u64) -> bool {
    let argument = argument as usize;
    std::thread::spawn(move || unsafe { entry(argument as *mut T) });
    true
}

pub unsafe fn wait(_: *const u32, _: u32) {
    std::thread::yield_now();
}

pub fn wake_all(_: *const u32) {}
