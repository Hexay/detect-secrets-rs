"""Time detect-secrets' patterns in CPython and in crates/pyre over the same lines.

    cargo build --release -p pyre --example pyre_bench
    oracle/venv-plain/bin/python tools/pyre_bench.py BINARY CORPUS_DIR SCRATCH_FILE
"""
import random
import re
import subprocess
import sys
import time

from pyre_fuzz import escape, sample_lines
from pyre_patterns import detect_secrets_patterns


def main():
    binary, corpus, scratch = sys.argv[1:]
    lines = sample_lines(corpus, 20_000, random.Random(5))
    with open(scratch, "w", encoding="utf-8", newline="") as handle:
        handle.write("\n".join(lines))
    patterns = detect_secrets_patterns()
    data = "".join(f"{flags} {escape(pattern)}\n" for pattern, flags in patterns)
    out = subprocess.run([binary, scratch], input=data, capture_output=True, text=True, check=True).stdout
    totals, rows = [0.0, 0.0], []
    for (pattern, flags), row in zip(patterns, out.splitlines(), strict=True):
        rust = float(row.split()[0])
        regex = re.compile(pattern, flags)
        start = time.perf_counter()
        for line in lines:
            for _ in regex.finditer(line):
                pass
        python = (time.perf_counter() - start) * 1e9 / len(lines)
        totals[0] += python
        totals[1] += rust
        rows.append((rust, python, pattern))
    for rust, python, pattern in sorted(rows, reverse=True)[:25]:
        print(f"{rust:9.1f} {python:9.1f} {python / rust:6.1f}x  {pattern[:90]!r}")
    print(f"total ns/line: python {totals[0]:.0f}, rust {totals[1]:.0f}, {totals[0] / totals[1]:.1f}x")


if __name__ == "__main__":
    main()
