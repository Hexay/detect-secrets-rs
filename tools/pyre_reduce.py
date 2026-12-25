"""Shrink a mismatch reported by pyre_fuzz.py: pyre_reduce.py BINARY PATTERN_REPR FLAGS STRING_REPR."""
import ast
import sys
import warnings

import pyre_fuzz


def mismatch(binary, pattern, flags, line):
    regex, outcome = pyre_fuzz.compile_outcome(pattern, flags)
    if not regex:
        return []
    try:
        want = pyre_fuzz.evaluate(regex, line, True)
    except SystemError:
        return []
    batch = pyre_fuzz.Batch()
    batch.pattern(pattern, flags, outcome)
    batch.lines([line])
    batch.run(pattern, flags, {0: want} if want else {}, True)
    return batch.compare(binary)


def shrink(value, still_bad):
    for size in (12, 8, 5, 4, 3, 2, 1):
        i = 0
        while i < len(value):
            shorter = value[:i] + value[i + size:]
            if still_bad(shorter):
                value = shorter
            else:
                i += 1
    return value


def main():
    warnings.simplefilter("ignore")
    binary, pattern, flags, line = sys.argv[1], ast.literal_eval(sys.argv[2]), int(sys.argv[3]), ast.literal_eval(sys.argv[4])
    before = None
    while before != (pattern, flags, line):
        before = (pattern, flags, line)
        pattern = shrink(pattern, lambda p: mismatch(binary, p, flags, line))
        line = shrink(line, lambda s: mismatch(binary, pattern, flags, s))
        if flags and mismatch(binary, pattern, 0, line):
            flags = 0
    print(*mismatch(binary, pattern, flags, line) or ["no mismatch"])


if __name__ == "__main__":
    main()
