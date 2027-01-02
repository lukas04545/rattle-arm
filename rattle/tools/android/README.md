# Android apps without Java

`rattle-android` packs a native program into an Android app and installs it. The part of the app that talks to Android is [a Rattle program](#the-glue) too. Neither its apps nor the tool have any Java in them, and building them needs no Android SDK or NDK. The program can be a Rattle one that is [compiled for AArch64](../../bootstrap/arm64/README.md), or any other static executable.

```sh
cargo build --release --target-dir build/android --manifest-path tools/android/Cargo.toml
ANTT=build/cargo/release/antt tools/android/glue/build.sh build/android/release/glue   # about ten minutes

build/android/release/rattle-android package --id org.example.paint --name Paint --output paint.apk ./paint
build/android/release/rattle-android install --launch org.example.paint paint.apk
```

| Command | What it does |
|---|---|
| `package` | Writes a signed APK. `--help` lists its options. |
| `install` | Installs or updates any APK, not only this tool's |
| `uninstall`, `launch` | Take an app's id |
| `run` | Runs a program on the device as adb's shell user, with this terminal's input and output and its exit status. The program needs no APK. With `--screen` it gets the device's screen instead, [without Java](#without-androids-java). |
| `devices` | Lists what adb's server sees |

`install` and the others talk to adb's server, so turn on USB debugging or wireless debugging. The `adb` program is native too, and is only needed to start that server. With `--here` they run on the device itself instead. Android lets only its shell user or root install that way, so this works in `adb shell` or a rooted terminal, and not in an ordinary terminal app. For the device, build the tool as a static program and copy it there:

```sh
rustup target add aarch64-unknown-linux-musl
CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld cargo build --release --target aarch64-unknown-linux-musl \
  --target-dir build/android --manifest-path tools/android/Cargo.toml
```

An update has to have the same signing key as the app that it replaces. `package` makes a key at `~/.android/rattle.key` if there is none, so back that file up.

## How an app runs

The APK has a manifest, `libmain.so` and the program, named `libprogram.so` because Android only unpacks files that are named like libraries. Android's own `NativeActivity` loads `libmain.so`, which is [the glue](#the-glue). It starts the program as a process with pipes, in the app's data folder, and shows what it writes. Its standard error goes to Android's log with the tag `rattle`. The process ends with the app.

**Text.** Whatever a program prints is shown in a small ASCII font, and stays when it ends.

**Frames.** If the output starts with the bytes `RTF1`, it is a list of pictures, and the program draws the whole screen. All numbers are little-endian.

| Bytes | Meaning |
|---|---|
| 4 | `RTF1` |
| 4, 4 | The width and the height, up to 8192 each. Android scales the picture to the window. |
| width × height × 4 | The pixels in rows from the top, as red, green, blue and an unused byte |

Such a program reads events from its standard input. Each has 16 bytes: a kind and three signed numbers.

| Kind | Event | Numbers |
|---|---|---|
| 1 | The window has a new size | Width, height |
| 2, 3, 4 | A finger goes down, moves, goes up | x and y in the last frame's pixels, and the finger |
| 5, 6 | A key goes down, goes up | Android's key code |
| 7, 8 | The app is paused, goes on | |

The input ends when the app closes. If a program reads too slowly, events are dropped. So are touches from before the first frame. When it ends, so does the app. [examples/paint](examples/paint/src/main.rt) is a whole program. [examples/benchmark](examples/benchmark/README.md) shows text, and compares the speed of Rattle with that of Rust and Java.

**More files.** `package --file NAME=FILE` puts a file beside the program, as `libNAME.so`. The program finds the folder from `/proc/self/exe`, and may also start programs from there, which Android forbids in the app's data folder.

## Without Android's Java

The files above have no Java, but Android starts every app in a process that has its Java runtime, and gives it a window through a Java class. [glue/src/screen.rt](glue/src/screen.rt) is a runtime that uses neither. It gets its surface straight from Android's compositor and its touches from the kernel, both of which are native. It isn't an app to Android, so it needs special rights:

- **As an app, on a rooted phone:** `package --root` makes one. Its icon opens an ordinary app process, which asks for root with `su`, starts the runtime and ends. From then on no process of the app has Java in it. The runtime is root, but the program runs as the app's own user, in the app's data folder. Without root the app only says that it needs it.
- **From a computer, without root:** `run --screen PROGRAM` starts the runtime as adb's shell user. It ends with the command.

Programs are the same for both, and can show text or frames. What differs from an ordinary app:

- The program covers the whole screen, with the status bar. It closes with the Back key, the power key, a swipe in from the left or right edge, or one up from the bottom edge. Android's own gestures don't work meanwhile, and calls or alarms are hidden behind it. If the touch screen seems stuck, press the power key.
- Android doesn't see the touches meanwhile, and the kernel only tells it what changes. If its first touch afterwards starts at the very x or y where the last one here ended, Android puts that one point in the wrong place.
- There are no pause events (7 and 8), and the screen doesn't turn off by itself.
- Installing and opening the app still go through Android's package and activity managers, which are Java in processes of their own.
- The compositor has no public interface for this. The runtime uses private C++ functions, found by name when it starts. Google's images of Android 11 to 16 all have them. Another version or a phone maker's changes may break it. It then says what is missing.

## The glue

`libmain.so` and `libscreen.so` are one Rattle program, [glue/src](glue/src/main.rt), which stage 0 compiles without a proof. [glue/build.sh](glue/build.sh) puts the finished executable into both files with its layout as it was, so the code runs from where Android loads it. For ARM, [LLVM makes the code](../../bootstrap/arm64/README.md#with-llvm). It needs Clang, LLD, `cargo`, `rustc` and an `antt` ([building one](../../README.md#building-from-source)).

Some of it can't be Rattle, which has no assembly, and whose stage 0 can't call or be called by C. [glue/start-aarch64.S](glue/start-aarch64.S) and [glue/start-x86_64.S](glue/start-x86_64.S) do that in assembly:

- They have the function that `NativeActivity` calls. It starts the Rattle program on a thread of its own, and passes on the activity's callbacks through a pipe.
- They call one C function by its address, with arguments that Rattle gives. Rattle looks each of Android's functions up by name.

Between a `fork` and an `exec`, the glue may only use functions that it looked up before. The lookup takes a lock, and another thread may have held that at the fork.

## Limits

- Android 7 (API 24) and later, with 64-bit ARM or x86-64.
- An app has no icon of its own, no sound, no on-screen keyboard and no access to Android's Java interfaces, so it can't ask for permissions that a user has to grant. `--permission` is enough for ones like `android.permission.INTERNET`.
- Android kills a process that makes a system call outside its list for apps. See also [what isn't translated](../../bootstrap/arm64/README.md#system-calls).
- On an x86-64 emulator, pack a program for x86-64. Its translator for ARM doesn't start static programs reliably.
- APKs have signature scheme v2 only. Google Play wants an app bundle, which this doesn't write.

## Tests

`cargo test` checks the files that `package` writes. The rest was tried by hand in emulators without hardware acceleration:

| Android | Processor | What worked |
|---|---|---|
| 16 | ARM64 | Install, update, refusal of an update with another key, launch, touch, Back, uninstall, `run`, and install with `--here` as the shell user |
| 16 | x86-64 | Install, launch, touch |
| 11 | x86-64 | All of what is listed for ARM64 |

The [runtime without Java](#without-androids-java):

| Android | Processor | What worked |
|---|---|---|
| 16 | ARM64 | Drawing, touch and closing by a swipe, from an app's icon. Drawing and touch as adb's shell user, with SELinux enforcing |
| 16 | x86-64 | The same, and the power key, text, a new display size, a longer time than the screen's timeout, and an app without root |
| 11 | x86-64 | Drawing, touch and turning the screen, as adb's shell user |

The rows about drawing, touch, Back and the runtime were all tried with the glue in Rattle. On ARM64, an ordinary app, text and an app with `--root` were tried again with the glue from LLVM.

For the icon, a stand-in took the place of `su`, with SELinux permissive. Magisk and KernelSU are untested.

Android 16 was Google's `aosp_atd` image, which has 4 KiB pages. On a real phone, an A142 with Android 16, only the [benchmark](examples/benchmark/README.md#results) is known to have run, as an ordinary app. No app has run on a whole Android with 16 KiB pages.

Google's emulator doesn't start an ARM64 image on an x86-64 computer, and its QEMU gets some vector code wrong there, which crashes Android's own Java runtime. If you see such crashes in an ARM64 image on x86-64, they aren't the app's.
