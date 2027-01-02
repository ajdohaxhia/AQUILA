# Copyright (C) 2026 AQUILA contributors
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

"""Runs every test of a CI job: `test.py program` or `test.py aq` (see crates.py); without a word, those of the whole workspace.

A busy runner can make a test with a time limit fall. When no more than three tests fell, each of them runs once more,
alone: one that falls again is a real failure, one that passes is named in the run's notes. Everything else fails at
once: more than three, a test program that crashed, code that does not compile.
"""
import re
import subprocess
import sys

from crates import arguments

WHICH = arguments(sys.argv[1]) if len(sys.argv) > 1 else ["--workspace"]
TEST = ["cargo", "test", *WHICH, "--lib", "--bins", "--tests", "--locked", "--no-fail-fast"]
MOST = 3


def run(command):
    """Shows the output as it comes. Returns the exit code and the lines, without their colours."""
    child = subprocess.Popen(command, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    lines = []
    for raw in child.stdout:
        sys.stdout.buffer.write(raw)
        sys.stdout.buffer.flush()
        lines.append(re.sub(r"\x1b\[[0-9;]*m", "", raw.decode("utf-8", "replace")).strip())
    return child.wait(), lines


def fallen(lines):
    """The tests that failed, or none when something else went wrong too."""
    names, here, programs = [], [], 0
    for line in lines:
        test = re.fullmatch(r"test (\S+)(?: - should panic)? \.\.\. FAILED", line)
        if test:
            here.append(test[1])
        elif line.startswith("Running "):
            here = []
        elif line.startswith("error: test failed, to rerun pass"):
            if not here:
                return []
            names += here
            here, programs = [], programs + 1
        elif "process didn't exit successfully" in line:
            return []
    return names if programs else []


def main():
    code, lines = run(TEST)
    names = fallen(lines) if code else []
    if not names or len(names) > MOST:
        return code
    for name in names:
        print(f"\n{name} fell. Once more, alone:", flush=True)
        code, lines = run(TEST + ["--", "--exact", name, "--test-threads=1"])
        if code or f"test {name} ... ok" not in lines:
            print(f"::error title=A test fell twice::{name}", flush=True)
            return code or 1
        print(f"::warning title=A test passed only alone::{name}", flush=True)
    return 0


if __name__ == "__main__":
    sys.exit(main())
