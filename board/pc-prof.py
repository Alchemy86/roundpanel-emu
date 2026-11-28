#!/usr/bin/env python3
"""Name the samples `board/pcprof.rs` prints: where core 0's time went.

  board/pc-prof.py LOG ELF [--mark NAME] [--top N] [--addr2line PATH]

LOG is the serial log of a profiling build; ELF the image it ran. Every
`rp-prof: ADDR N` line is a 32-byte bucket of code and how often core 1 found
core 0 there. Buckets are summed (all of them, or only those after an
`echo mark NAME` line containing --mark), named with addr2line (the innermost
inlined function), and printed as shares of the samples.

Use the Xtensa addr2line from the esp toolchain, e.g.
~/.rustup/toolchains/esp/xtensa-esp-elf/*/xtensa-esp-elf/bin/xtensa-esp32s3-elf-addr2line
"""

import argparse
import collections
import re
import subprocess


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("log")
    ap.add_argument("elf")
    ap.add_argument("--mark", help="only samples after a marker containing this")
    ap.add_argument("--top", type=int, default=30)
    ap.add_argument("--addr2line", default="addr2line")
    a = ap.parse_args()

    mark, counts = "", collections.Counter()
    with open(a.log, errors="replace") as f:
        for line in f:
            m = re.search(r"echo mark (\S+)", line)
            if m:
                mark = m.group(1)
                continue
            m = re.search(r"rp-prof: ([0-9a-f]{8}) (\d+)\s*$", line)
            if m and (a.mark is None or a.mark in mark):
                counts[int(m.group(1), 16)] += int(m.group(2))
    if not counts:
        raise SystemExit("no rp-prof samples in that log")

    addrs = sorted(counts)
    out = subprocess.run(
        [a.addr2line, "-f", "-C", "-e", a.elf] + [hex(x + 16) for x in addrs],
        capture_output=True, text=True, timeout=120, check=True,
    ).stdout.splitlines()
    names = dict(zip(addrs, out[0::2]))

    by = collections.Counter()
    for x, c in counts.items():
        n = names.get(x, "?")
        while True:
            m = re.sub(r"<[^<>]*>", "", n)
            if m == n:
                break
            n = m
        by[n[:100]] += c
    total = sum(counts.values())
    print(f"{total} samples" + (f" after {a.mark}" if a.mark else ""))
    for n, c in by.most_common(a.top):
        print(f"{100 * c / total:5.1f}%  {n}")


if __name__ == "__main__":
    main()
