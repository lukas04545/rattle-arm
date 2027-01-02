#!/bin/bash
# Copyright 2026 Anthropic PBC
# SPDX-License-Identifier: Apache-2.0

# build.sh OUTPUT.apk [PACKAGE OPTION..]: builds the benchmark app. ABI is arm64-v8a, by default, or x86_64.
#
# It needs rustc with the musl target for that, javac, D8 from Android's build tools, which makes Android's bytecode of
# Java's, and what ../../glue/build.sh needs. ANTT is an antt, D8 that tool, and WORK a folder to keep stage 0's steps in,
# for an interrupted build to go on from. It has to be a new one after a change to main.rt.

set -euo pipefail
output=$(realpath -m "${1:?no APK is given}")
shift
work=$(mktemp -d)
trap 'rm -r "$work"' EXIT
steps=$(realpath -m "${WORK:-$work/steps}")
ANTT=$(realpath "${ANTT:?has to name an antt}")
D8=$(realpath "$(command -v "${D8:-d8}")")
export ANTT
cd "$(dirname "$0")"
root=$PWD/../../../..

abi=${ABI:-arm64-v8a}
# Only the backend for AArch64 can optimize.
if [ "$abi" = x86_64 ]; then machine=x86_64 optimize=; else machine=aarch64 optimize=--optimize; fi
rust() {
  rustc --edition 2024 -C opt-level=3 -C panic=abort -C strip=symbols -C linker=rust-lld --target $machine-unknown-linux-musl "$@"
}

cat > "$work/crates" <<END
core $root/library/core/src/lib.rt
os $root/bootstrap/arm64/system/src/lib.rt
benchmark $PWD/src/main.rt os
END
WORK=$steps "$root/reference/stage0/stage0.sh" --unproved --target $machine-linux $optimize "$work/crates" "$work/rattle"

# rustc has no `dialect` attribute, and no `u8` as main's result.
sed -E 's/^#!\[dialect\(Rust\)\]$//; s/^fn main\(\) -> u8 \{/fn main() -> std::process::ExitCode { status().into() }\nfn status() -> u8 {/' \
  src/main.rt > "$work/main.rs"
rust --crate-type rlib --crate-name os -o "$work/libos.rlib" src/os.rs
rust --extern os="$work/libos.rlib" -o "$work/rust" "$work/main.rs"
rust -o "$work/app" src/app.rs

javac --release 11 -d "$work/classes" src/Bench.java
"$D8" --release --min-api 24 --output "$work/java.jar" "$work"/classes/*.class

"${RATTLE_ANDROID:-$root/build/android/release/rattle-android}" package --id org.example.benchmark --name "Rattle benchmark" \
  --file rattle="$work/rattle" --file rust="$work/rust" --file java="$work/java.jar" "$@" --output "$output" "$work/app"
