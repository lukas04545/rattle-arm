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

rm -rf $out.new
mkdir -p $out.new
cp -rs "$PWD/$from/src" $out.new/src
(cd $here/src && find . -name '*.antt') | while read -r module; do
  ln -sfn "$PWD/$here/src/$module" "$out.new/src/$module"
done

# The ELF header differs only in the machine's number.
header=$out.new/src/Linker/Header.antt
sed 's/\[ 3, 62 \]  -- position-independent, for x86-64/[ 3, 183 ]  -- position-independent, for AArch64/' \
  $from/src/Linker/Header.antt > $out.new/header && mv $out.new/header $header
grep -q '\[ 3, 183 \]' $header || { echo "error: $from's ELF header has changed" >&2; exit 1; }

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
