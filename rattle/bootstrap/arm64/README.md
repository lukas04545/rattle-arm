# A backend for AArch64

This makes [stage 0](../../reference/stage0/README.md) compile Rattle to static executables for 64-bit ARM Linux, which also run on Android. The [Android tool](../../tools/android/README.md) packs one into an app.

```sh
reference/stage0/stage0.sh --unproved --target aarch64-linux crates ./app
```

**Nothing is proved about it**, unlike the x86-64 backend. Only stage 0 has it: the `rattle` command and its optimizer still make x86-64 code only, so programs are slow, with every variable in memory. They are also only as checked as [stage 0's](../../reference/stage0/README.md) are.

## How it works

The front end, the MIR and the layouts of types are those of `x86_64-linux`, since both targets have 64-bit pointers in the same byte order. The backend in [`../backend`](../backend) lowers MIR to a few x86-64 instructions, and most of its modules stay as they are. The ones in `src/` replace its own and write each instruction as one or more of A64's. `lay-out.sh` puts them together in `build/arm64`.

| x86-64 | A64 |
|---|---|
| `rax`, `rcx`, `rdx`, `rbx` | `x9` to `x12` |
| `rsp` | `x13`. The real `sp` isn't used. |
| `rbp`, `rsi` | `x14`, `x15` |
| `rdi`, `r8` to `r13` | `x19` to `x25` |
| `r14`, the thread's locals, and `r15`, the stack's limit | `x26`, `x27` |
| Scratch | `x0` to `x8`, `x16`, `x17` |

`x18` stays free, since Android keeps it for itself. A function saves its return address where `rsp` points, so frames look as on x86-64. Atomic operations are loops of `ldaxr` and `stlxr`, which every ARMv8 processor has. ARM orders memory more weakly than x86-64, so each atomic access is an acquire or release one, and fences are `dmb ish`.

## System calls

A program makes x86-64's calls, and the assembler gives each one AArch64's number. It also rewrites calls that AArch64 lacks, such as `open` to `openat`, the flags of `open` that have other bits, and `struct stat`. `src/Runtime/Numbers.antt` has the numbers, and `renumber.py` writes it from Linux's headers. A call that isn't translated fails with `ENOSYS`. That goes for `poll`, `select`, `dup2`, `epoll_ctl`, `epoll_wait` and `openat2` among others. `fcntl` doesn't translate the flags that it reads or sets.

## Limits

- What [stage 0](../../reference/stage0/README.md) and [its backend](../BACKEND.md) leave out. This one also has square roots, rounding, `mul_add`, `is_nan` and casts between floats and integers, which the other lacks.
- Android's emulator on an x86-64 computer translates ARM's code, and its translator doesn't start these programs. Compile for `x86_64-linux` there.

A program works with pages of 4 KiB and of 16 KiB, which some newer Android devices have.

## Programs without `std`

The first program that uses `std` takes about a quarter of an hour on 4 cores with 16 GB. For quicker tries, [`system`](system/src/lib.rt) has a few system calls and threads. A program that uses only it and `core` takes about ten minutes, or one or two when `WORK` has `core` already:

```sh
cat > crates <<END
core library/core/src/lib.rt
os bootstrap/arm64/system/src/lib.rt
paint tools/android/examples/paint/src/main.rt os
END
```

It has to be listed as `os`, since only a crate named like one of the library's may declare system calls. So it can't be used along with `std`.

## Tests

`tests/check.sh` compiles one program with this backend and with rustc for x86-64, and compares what they print. The first runs in QEMU, or on a device if `RUN` is `rattle-android run`. It takes about ten minutes on 4 cores.

The same program has also run on the kernels of Google's ARM64 images for Android 11 (4 KiB pages) and Android 15 (16 KiB pages), in QEMU. So have two programs with `std`, on the latter. On a whole ARM64 Android 16, emulated without a translator, the program and one with `std` give the right output, and [apps](../../tools/android/README.md#tests) work. On a real phone with Android 16, a [benchmark](../../tools/android/examples/benchmark/README.md#results) gives the same results as Rust and Java, but this program has not run on one. QEMU on x86-64 also orders memory more strictly than ARM's processors may, so it can't show a missing barrier.
