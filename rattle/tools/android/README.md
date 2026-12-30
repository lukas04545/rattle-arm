# Android apps without Java

`rattle-android` packs a native program into an Android app and installs it. Neither its apps nor the tool have any Java in them, and building them needs no Android SDK or NDK. The program can be a Rattle one that is [compiled for AArch64](../../bootstrap/arm64/README.md), or any other static executable.

```sh
cargo build --release --target-dir build/android --manifest-path tools/android/Cargo.toml
tools/android/glue/build.sh build/android/release/glue   # needs Clang and LLD

build/android/release/rattle-android package --id org.example.paint --name Paint --output paint.apk ./paint
build/android/release/rattle-android install --launch org.example.paint paint.apk
```

| Command | What it does |
|---|---|
| `package` | Writes a signed APK. `--help` lists its options. |
| `install` | Installs or updates any APK, not only this tool's |
| `uninstall`, `launch` | Take an app's id |
| `run` | Runs a program on the device as adb's shell user, with this terminal's input and output and its exit status. The program needs no APK. |
| `devices` | Lists what adb's server sees |

`install` and the others talk to adb's server, so turn on USB debugging or wireless debugging. The `adb` program is native too, and is only needed to start that server. With `--here` they run on the device itself instead. Android lets only its shell user or root install that way, so this works in `adb shell` or a rooted terminal, and not in an ordinary terminal app. For the device, build the tool as a static program and copy it there:

```sh
rustup target add aarch64-unknown-linux-musl
CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld cargo build --release --target aarch64-unknown-linux-musl \
  --target-dir build/android --manifest-path tools/android/Cargo.toml
```

An update has to have the same signing key as the app that it replaces. `package` makes a key at `~/.android/rattle.key` if there is none, so back that file up.

## How an app runs

The APK has a manifest, `libmain.so` and the program, named `libprogram.so` because Android only unpacks files that are named like libraries. Android's own `NativeActivity` loads `libmain.so`, which is [the glue](glue/glue.c). It starts the program as a process with pipes, in the app's data folder, and shows what it writes. Its standard error goes to Android's log with the tag `rattle`. The process ends with the app.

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

The input ends when the app closes. If a program reads too slowly, events are dropped. When it ends, so does the app. [examples/paint](examples/paint/src/main.rt) is a whole program.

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

Android 16 was Google's `aosp_atd` image, which has 4 KiB pages. No app has run on a real device yet, nor on a whole Android with 16 KiB pages.

Google's emulator doesn't start an ARM64 image on an x86-64 computer, and its QEMU gets some vector code wrong there, which crashes Android's own Java runtime. If you see such crashes in an ARM64 image on x86-64, they aren't the app's.
