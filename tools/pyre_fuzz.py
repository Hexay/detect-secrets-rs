"""Differential test of crates/pyre against CPython `re`.

    cargo build --release -p pyre --example pyre_diff
    oracle/venv-plain/bin/python tools/pyre_fuzz.py BINARY real --corpus DIR [--lines N]
    oracle/venv-plain/bin/python tools/pyre_fuzz.py BINARY random|syntax [--patterns N]
    oracle/venv-plain/bin/python tools/pyre_fuzz.py BINARY unicode

`real` runs detect-secrets' own patterns over lines from DIR and over near-matches made for each pattern.
"""
import argparse
import multiprocessing
import os
import random
import re
import signal
import subprocess
import warnings

from pyre_generate import SYNTAX_TOKENS, PatternMaker, Sampler, mutate, text
from pyre_patterns import detect_secrets_patterns

PATTERN_BUDGET = 0.5


class Timeout(Exception):
    pass


def on_alarm(*_):
    raise Timeout


def escape(s):
    return s.replace("\\", "\\\\").replace("\n", "\\n").replace("\r", "\\r")


def show(match, offsets):
    spans = (match.span(i) for i in range(match.re.groups + 1))
    return ",".join("-" if a < 0 else f"{offsets[a]}:{offsets[b]}" for a, b in spans)


def byte_offsets(s):
    if s.isascii():
        return range(len(s) + 1)
    out = [0]
    for c in s:
        out.append(out[-1] + len(c.encode()))
    return out


def evaluate(regex, line, everything):
    found = list(regex.finditer(line))
    if not (everything or found):
        return None
    offsets = byte_offsets(line)
    if not everything:
        return ";".join(show(m, offsets) for m in found)
    search, start = regex.search(line), regex.match(line)
    half = regex.search(line, 0, len(line) // 2)
    out = "|".join((search and show(search, offsets) or "", start and show(start, offsets) or "",
                    ";".join(show(m, offsets) for m in found), str(int(bool(half)))))
    return None if out == "|||0" else out


def expected(regex, lines, everything):
    """{index: result}, or None when the pattern is too slow or trips CPython's own span check."""
    signal.setitimer(signal.ITIMER_REAL, PATTERN_BUDGET if everything else 60)
    try:
        results = ((i, evaluate(regex, line, everything)) for i, line in enumerate(lines))
        return {i: r for i, r in results if r is not None}
    except (Timeout, SystemError):
        return None
    finally:
        signal.setitimer(signal.ITIMER_REAL, 0)


class Batch:
    def __init__(self):
        self.commands, self.checks = [], []

    def lines(self, lines):
        self.commands.append("C")
        self.commands.extend("L" + escape(line) for line in lines)
        self.current = lines

    def pattern(self, pattern, flags, outcome):
        self.commands.append(f"P{flags} {escape(pattern)}")
        self.checks.append(("P", pattern, flags, outcome, None))

    def run(self, pattern, flags, results, everything):
        self.commands.append("R" if everything else "I")
        self.checks.append(("R", pattern, flags, results, self.current))

    def compare(self, binary):
        """Mismatch descriptions."""
        data = "\n".join(self.commands) + "\n"
        proc = subprocess.run([binary], input=data.encode(), capture_output=True, timeout=300)
        if proc.returncode:
            return [f"exit {proc.returncode}: {proc.stderr.decode()[-600:]}"]
        out, bad = iter(proc.stdout.decode().split("\n")), []
        for kind, pattern, flags, want, lines in self.checks:
            if kind == "P":
                got = next(out)
                if got != want:
                    bad.append(f"compile {pattern!r} flags={flags}\n  python {want}\n  rust   {got}")
                continue
            got = {}
            while (row := next(out)) != ".":
                index, _, result = row.partition(" ")
                got[int(index)] = result
            wrong = [i for i in {*got, *want} if got.get(i) != want.get(i)]
            if wrong:
                i = min(wrong, key=lambda i: len(lines[i]))
                bad.append(f"{pattern!r} flags={flags} on {lines[i]!r} ({len(wrong)} lines)\n"
                           f"  python {want.get(i)}\n  rust   {got.get(i)}")
        return bad


def compile_outcome(pattern, flags):
    try:
        regex = re.compile(pattern, flags)
        return regex, f"ok {regex.groups}"
    except (re.PatternError, ValueError, OverflowError) as error:
        return None, f"err {escape(str(error))}"


def random_worker(job):
    binary, seed, count = job
    rng = random.Random(seed)
    maker, batch = PatternMaker(rng), Batch()
    stats = {"patterns": 0, "errors": 0, "skipped": 0, "strings": 0, "matched": 0}
    for _ in range(count):
        pattern, flags = maker.make()
        regex, outcome = compile_outcome(pattern, flags)
        stats["patterns"] += 1
        if not regex:
            stats["errors"] += 1
            batch.pattern(pattern, flags, outcome)
            continue
        sampler = Sampler(rng, pattern, flags)
        lines = [text(rng, 14) for _ in range(12)]
        lines += [text(rng, 4) + mutate(rng, sampler.sample())[:60] + text(rng, 4) for _ in range(12)]
        results = expected(regex, lines, True)
        if results is None:
            stats["skipped"] += 1
            continue
        stats["strings"] += len(lines)
        stats["matched"] += len(results)
        batch.pattern(pattern, flags, outcome)
        batch.lines(lines)
        batch.run(pattern, flags, results, True)
    return stats, batch.compare(binary)


def syntax_worker(job):
    """Compile outcomes only, for token soup that is mostly invalid."""
    binary, seed, count = job
    rng = random.Random(seed)
    batch, stats = Batch(), {"patterns": 0, "errors": 0}
    for _ in range(count):
        pattern = "".join(rng.choice(SYNTAX_TOKENS) for _ in range(rng.randrange(1, 9)))
        flags = rng.choice((0, 0, 2, 64, 256))
        regex, outcome = compile_outcome(pattern, flags)
        stats["patterns"] += 1
        stats["errors"] += regex is None
        batch.pattern(pattern, flags, outcome)
    return stats, batch.compare(binary)


def unicode_worker(job):
    """Classes and case folding over every code point."""
    binary, part, parts = job
    points = [chr(c) for c in range(0x110000) if not 0xD800 <= c < 0xE000]
    cased = [c for c in points if c.lower() != c or c.upper() != c or c.title() != c]
    singles = [(re.escape(c), flags) for c in cased for flags in (2,)]
    ranges = [(f"[{a}-{b}x]", 2) for a, b in zip(cased, cased[7:])] + [(f"[^{c}1]", 2) for c in cased]
    narrow = (singles + ranges)[part::parts]
    classes = [r"\d", r"\w", r"\s", r"[^\W\d]", r"\b", ".", "[\u0370-\U00010450]", "[^\u1000-\U00010450]", "[k-s]"]
    wide = [(c, flags) for c in classes for flags in (0, 2, 256, 258)][part::parts]
    batch, stats = Batch(), {"patterns": 0, "characters": 0}
    for patterns, corpus in ((narrow, ["".join(cased)]), (wide, ["".join(points)])):
        batch.lines(corpus)
        for pattern, flags in patterns:
            regex, outcome = compile_outcome(pattern, flags)
            batch.pattern(pattern, flags, outcome)
            batch.run(pattern, flags, expected(regex, corpus, False), False)
            stats["patterns"] += 1
            stats["characters"] += len(corpus[0])
    return stats, batch.compare(binary)


def real_worker(job):
    binary, seed, lines, patterns = job
    rng = random.Random(seed)
    batch = Batch()
    stats = {"evaluations": 0, "matched": 0, "skipped": 0}
    made = []
    for pattern, flags in patterns:
        sampler = Sampler(rng, pattern, flags)
        for _ in range(max(20, len(lines) // 400)):
            host = rng.choice(lines)
            cut = rng.randrange(len(host) + 1)
            made.append(host[:cut][-80:] + mutate(rng, sampler.sample()) + host[cut:][:80])
    for corpus in (lines, made):
        batch.lines(corpus)
        for pattern, flags in patterns:
            regex, outcome = compile_outcome(pattern, flags)
            results = expected(regex, corpus, False)
            if results is None:
                stats["skipped"] += 1
                continue
            batch.pattern(pattern, flags, outcome)
            batch.run(pattern, flags, results, False)
            stats["evaluations"] += len(corpus)
            stats["matched"] += len(results)
    return stats, batch.compare(binary)


def sample_lines(root, wanted, rng):
    files = [os.path.join(d, f) for d, _, names in os.walk(root) if "/.git" not in d for f in names]
    rng.shuffle(files)
    out = {}
    for path in files:
        if not os.path.isfile(path) or os.path.getsize(path) > 2_000_000:
            continue
        with open(path, encoding="utf-8", errors="replace") as handle:
            lines = [line for line in handle.read().split("\n") if line.strip() and len(line) < 2000]
        for line in rng.sample(lines, min(len(lines), 200)):
            out[line] = None
        if len(out) >= wanted:
            break
    return list(out)[:wanted]


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("binary")
    parser.add_argument("mode", choices=("real", "random", "syntax", "unicode"))
    parser.add_argument("--corpus")
    parser.add_argument("--lines", type=int, default=100_000)
    parser.add_argument("--patterns", type=int, default=60_000)
    parser.add_argument("--seed", type=int, default=1)
    parser.add_argument("--jobs", type=int, default=4)
    parser.add_argument("--show", type=int, default=8)
    args = parser.parse_args()
    warnings.simplefilter("ignore")
    signal.signal(signal.SIGALRM, on_alarm)
    chunks = args.jobs * 4
    seeds = [args.seed * 1000 + i for i in range(chunks)]
    if args.mode == "random":
        worker, jobs = random_worker, [(args.binary, s, args.patterns // chunks) for s in seeds]
    elif args.mode == "syntax":
        worker, jobs = syntax_worker, [(args.binary, s, args.patterns // chunks) for s in seeds]
    elif args.mode == "unicode":
        worker, jobs = unicode_worker, [(args.binary, i, chunks) for i in range(chunks)]
    else:
        patterns = detect_secrets_patterns()
        lines = sample_lines(args.corpus, args.lines, random.Random(args.seed))
        print(len(lines), "distinct lines,", len(patterns), "patterns")
        worker, jobs = real_worker, [(args.binary, s, lines[i::chunks], patterns) for i, s in enumerate(seeds)]
    totals, bad = {}, []
    # fork keeps the signal handler and the warning filter.
    with multiprocessing.get_context("fork").Pool(args.jobs) as pool:
        for stats, mismatches in pool.imap_unordered(worker, jobs):
            bad += mismatches
            for key, value in stats.items():
                totals[key] = totals.get(key, 0) + value
    print(totals)
    print(len(bad), "mismatches")
    for item in sorted(bad, key=len)[:args.show]:
        print(item)
    raise SystemExit(bool(bad))


if __name__ == "__main__":
    main()
