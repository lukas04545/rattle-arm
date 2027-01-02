#!/bin/bash
# Copyright 2026 Anthropic PBC
# SPDX-License-Identifier: Apache-2.0

# lay-out.sh: writes build/arm64/backend, which is ../backend with the modules in src/ in place of its own,
# and build/arm64/stage0, which is ../../reference/stage0 on top of that.
#
# It keeps the library's name, so that the modules that both share are the same files.

set -euo pipefail
cd "$(dirname "$0")/../.."
here=bootstrap/arm64 from=bootstrap/backend out=build/arm64/backend
mkdir -p build/arm64

# Another run may be at the same.
exec {lock}> build/arm64/lock
flock $lock

rm -rf $out.new
mkdir -p $out.new
cp -rs "$PWD/$from/src" $out.new/src
(cd $here/src && find . -name '*.antt') | while read -r module; do
  mkdir -p "$(dirname "$out.new/src/$module")"
  ln -sfn "$PWD/$here/src/$module" "$out.new/src/$module"
done

# adapt MODULE COUNT SCRIPT: writes a module with changes by sed, which have to be on so many lines.
adapt() {
  sed "$3" "$from/src/$1" > $out.new/module
  [ "$(diff "$from/src/$1" $out.new/module | grep -c '^>')" = "$2" ] ||
    { echo "error: $from/src/$1 isn't as this script expects" >&2; exit 1; }
  mv $out.new/module "$out.new/src/$1"
}

# The ELF header has another machine's number. Sections start at multiples of 16 KiB, since some kernels
# have pages of that size. A local's alignment stays, and ../assemble.sh lays out the same sections.
adapt Linker/Header.antt 5 's/\[ 3, 62 \]  -- position-independent, for x86-64/[ 3, 183 ]  -- position-independent, for AArch64/
  s/\b4096\b/16384/'
adapt Linker/Directory.antt 5 '/LocalsAlign/! s/\b4096\b/16384/g'
adapt Linker.antt 1 's/8 \* 4096/8 * 16384/'


# The modules that only the optimizing build runs.
adapt Lib.antt 1 '$a pub mod Flow'

sed 's|"\.\./\.\./|"../../../|' $from/antt-project.json > $out.new/antt-project.json

stage0=build/arm64/stage0
rm -rf $stage0.new
mkdir $stage0.new
cp -rs "$PWD/reference/stage0/src" $stage0.new/src
sed 's|"\.\./\.\./bootstrap/backend"|"../backend"|; s|"\.\./\.\./|"../../../|
  s|"\.\."|"../../../reference"|; s|"\.\./mounts|"../../../reference/mounts|' reference/stage0/antt-project.json > $stage0.new/antt-project.json

# An unchanged folder stays, since another antt may be reading it.
for folder in $out $stage0; do
  if diff --recursive --brief $folder.new $folder > /dev/null 2>&1; then
    rm -r $folder.new
  else
    rm -rf $folder
    mv $folder.new $folder
  fi
done
