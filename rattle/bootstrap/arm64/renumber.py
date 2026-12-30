#!/usr/bin/env python3
# Copyright 2026 Anthropic PBC
# SPDX-License-Identifier: Apache-2.0

"""Writes src/Runtime/Numbers.antt, AArch64's numbers for x86-64's system calls.

Run it on x86-64 Linux, with the kernel's headers in /usr/include.
"""

import pathlib
import re

here = pathlib.Path(__file__).resolve().parent
routines = (here / "../../compiler/backend/runtime/src/calls.rt").read_text()
used = {int(n) for n in re.findall(r'\("[a-z_0-9]+", (\d+), \d+\)', routines)}
# Those that the runtime's own routines make.
used |= {9, 11, 13, 14, 24, 25, 28, 56, 60, 97, 99, 202, 231, 328}

# Their structs differ, so Runtime/Calls.antt translates or refuses them.
NEWLINE = "\n"
DIFFERENT = {5, 233, 262, 281, 437, 441}


def numbers(header, prefix):
    lines = pathlib.Path("/usr/include", header).read_text().splitlines()
    found = (re.match(rf"#define {prefix}_(\w+)\s+(\d+)\s*$", line) for line in lines)
    return [(match[1], int(match[2])) for match in found if match]


x86 = {number: name for name, number in numbers("x86_64-linux-gnu/asm/unistd_64.h", "__NR")}
arm = dict(numbers("asm-generic/unistd.h", "__NR3264"))
arm.update(numbers("asm-generic/unistd.h", "__NR"))

rows = []
for number in sorted(used - DIFFERENT):
    # From 424 on, all architectures share their numbers.
    if number >= 424:
        rows.append((number, number))
    elif x86[number] in arm:
        rows.append((number, arm[x86[number]]))

(here / "src/Runtime/Numbers.antt").write_text(f"""\
-- Copyright 2026 Anthropic PBC
-- SPDX-License-Identifier: Apache-2.0

-- AArch64's numbers for the system calls that take the same arguments as on x86-64, by x86-64's.
-- `renumber.py` writes this file from Linux's headers.

from Prim.Native.Nat use ℕ
from native.Bool use eqb
from std.Bool use false, true
from std.List use List, [], ◌∷◌
from std.Option use Option, none, some

abbrev pub find : List (ℕ × ℕ) → ℕ → Option ℕ
find [] _ = none
find ((from, to) ∷ rest) wanted = elim (eqb from wanted) [
  | true ↦ some to
  | false ↦ find rest wanted
]

abbrev pub renumber : ℕ → Option ℕ
renumber = find [
{NEWLINE.join(f"  ({a}, {b})," for a, b in rows)[:-1]}
]
""")
