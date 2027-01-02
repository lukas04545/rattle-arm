# Rattle benchmark

An Android app that does the same work in three languages and shows the times side by side:

| | What it is |
|---|---|
| Rust | [src/main.rt](src/main.rt) from `rustc` with full optimization, like the native code of a fast app |
| Java | [src/Bench.java](src/Bench.java) in Android's own runtime, which compiles it while it runs. Most ordinary apps are Java or Kotlin. |
| Rattle | The same `src/main.rt` from stage 0, [with LLVM](../../../../bootstrap/arm64/README.md#with-llvm) for its code. Nothing is proved about that code. |

Since Rust and Rattle share a source file, their difference is only the compiler's. Both use the same version of LLVM. An x86-64 build of the app has Rattle's plain code instead, which is far slower.

```sh
ANTT=build/cargo/release/antt D8=path/to/build-tools/d8 tools/android/examples/benchmark/build.sh benchmark.apk
build/android/release/rattle-android install --launch org.example.benchmark benchmark.apk
```

[build.sh](build.sh) says what it needs. It takes about ten minutes. `adb logcat -d -s rattle` has the same table as text.

## What it measures

| Test | Work |
|---|---|
| Calls | Fibonacci numbers by recursion |
| Byte array | Finds prime numbers with a sieve |
| Sorting | A shell sort of 4096 numbers |
| Matrix | Multiplies two matrices of 32 × 32 floating-point numbers |
| Fractal | The Mandelbrot set, which is floating point without memory |
| Checksum | CRC-32 of 32 KiB |

Each language's tests run in a process of their own. The app asks for a test through a pipe, as many passes of it as take 40 milliseconds, and measures the time until the result comes, so all have the same clock. Before that, each test runs for half a second, so that Android can compile Java's code. The fastest of 16 batches in two rounds counts. If the languages' results differ, the app shows no times.

It doesn't measure how fast an app starts, draws or uses Android's services, nor more than one thread. For steady times, let the phone cool down, turn off battery saving, and keep the app in front. Times from an emulator say nothing about a phone.

## Results

On a phone, an A142 with Android 16:

| Microseconds | Rust | Java | Rattle |
|---|---|---|---|
| Calls | 96.0 | 47.5 | 11.4 |
| Byte array | 129 | 129 | 129 |
| Sorting | 317 | 419 | 293 |
| Matrix | 12.6 | 33.9 | 11.6 |
| Fractal | 321 | 435 | 320 |
| Checksum | 130 | 132 | 129 |
| Times as long as Rust, on average | 1 | 1.16 | 0.68 |
| The same without Calls | 1 | 1.37 | 0.97 |

Rattle is ahead in Calls because its compiler builds a few levels of a small recursive function into each other, which `rustc` doesn't. That is not a faster way to call. The ARM code of the loops in Checksum and Fractal is nearly the same as Rust's. Differences of some percent are noise.

These tests use little of the library. Another program, run in QEMU, which is only a rough guide, took this many times as long as with Rust's library and allocator for musl, and gave the same results:

| Hash map | Tree map | Vectors | Sorting | Text | Formatting | Boxes |
|---|---|---|---|---|---|---|
| 1.3 to 1.7 | 0.7 to 0.8 | 0.7 to 0.8 | 1.1 to 1.3 | 1.0 to 1.2 | 0.4 | 0.4 to 0.6 |

The last two mostly show that musl's allocator is slow.

### Without LLVM

On the same phone, when the app still had stage 0's plain code:

| Microseconds | Rust | Java | Rattle |
|---|---|---|---|
| Calls | 95.7 | 47.1 | 1934 |
| Byte array | 128 | 131 | 7156 |
| Sorting | 316 | 419 | 20061 |
| Matrix | 12.6 | 34.3 | 7440 |
| Fractal | 319 | 428 | 8382 |
| Checksum | 129 | 132 | 14893 |
| Times as long as Rust, on average | 1 | 1.2 | 71 |

In an emulated ARM64 Android it was 16 to 19 times, so an emulator makes slow code look much better than it is.
