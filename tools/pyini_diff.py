"""Compare crates/pyini with detect-secrets' config transformer.

Usage: pyini_diff.py {files|fuzz} BINARY CORPUS_DIR [LIMIT] [SEED]
Run with oracle/venv-plain/bin/python.
"""
import configparser
import io
import os
import random
import re
import signal
import struct
import subprocess
import sys
from collections import Counter
from multiprocessing import Pool

from detect_secrets.transformers.config import _parse_file

INI_NAME = re.compile(
    r'(\.(ini|cfg|conf|cnf|cf|toml|properties|env\w*|desktop|service|editorconfig|gitconfig|npmrc|pypirc|'
    r'coveragerc|flake8|pylintrc|gitmodules|repo|po|url|inf|reg|example)|/config|rc|\.env\..*)$',
)
CONFIG_TEST = '/srv/agents/work/r3/clones/Yelp-detect-secrets/tests/transformers/config_transformer_test.py'
SNIPPETS = [
    '\n', ' ', '\t', '=', ':', ' = ', '[', ']', '[a]\n', '[DEFAULT]\n', '[global]\n', '#', ';', '%', '%%', '%(a)s',
    '%(', ')s', '"', "'", 'a = b\n', 'a=\n  b\n  c\n', '  ', '\n\n', '\x0b', '\x0c', '\x1c', '\x85', '\u2028',
    '\xa0', '\u3000', 'é', '\\', '# pragma: allowlist nextline secret\n', '; pragma: allowlist-nextline-secret x\n',
    ' # pragma: allowlist secret', '= =', ':=', '\n x', 'key', '\0',
]
PY_TIMEOUT = 10


class Timeout(Exception):
    pass


def on_alarm(*_):
    raise Timeout


def oracle(text, header):
    try:
        lines = _parse_file(io.StringIO(text), add_header=header)
    except configparser.Error:
        return b'P'
    except Timeout:
        return None
    except Exception as e:
        return b'C' + f'{type(e).__name__}: {e}'.encode()
    return b'L' + b''.join(struct.pack('<I', len(b)) + b for b in (line.encode() for line in lines))


def compare(job):
    binary, cases = job
    signal.signal(signal.SIGALRM, on_alarm)
    frames = b''.join(
        struct.pack('<BI', h, len(raw)) + raw for _, text in cases for raw in [text.encode()] for h in (0, 1)
    )
    out = subprocess.run([binary], input=frames, stdout=subprocess.PIPE, check=True).stdout
    stats, bad, pos = Counter(), [], 0
    for name, text in cases:
        for header in (False, True):
            size, = struct.unpack_from('<I', out, pos)
            got = out[pos + 4:pos + 4 + size]
            pos += 4 + size
            signal.alarm(PY_TIMEOUT)
            want = oracle(text, header)
            signal.alarm(0)
            if want is None:
                stats['python timeout'] += 1
                continue
            stats[want[:1].decode()] += 1
            if want != got:
                stats['MISMATCH'] += 1
                bad.append((name, header, text, want[:300], got[:300]))
    return stats, bad[:3]


def walk(root):
    for base, dirs, names in os.walk(root):
        dirs[:] = [d for d in dirs if d != '.git']
        for name in names:
            path = os.path.join(base, name)
            if os.path.isfile(path) and not os.path.islink(path) and os.path.getsize(path) < 2_000_000:
                yield path


def read(path):
    try:
        with open(path, encoding='utf-8') as f:
            return f.read()
    except UnicodeDecodeError:
        return None


def mutate(rng, text, other):
    for _ in range(rng.randint(1, 6)):
        i = rng.randint(0, len(text))
        j = min(len(text), i + rng.choice([0, 0, 1, 2, 5, 30]))
        kind = rng.random()
        if kind < 0.6:
            text = text[:i] + rng.choice(SNIPPETS) + text[j:]
        elif kind < 0.75:
            text = text[:i] + text[j:]
        elif kind < 0.9:
            lines = text.split('\n')
            lines.insert(rng.randint(0, len(lines)), rng.choice(lines))
            text = '\n'.join(lines)
        else:
            k = rng.randint(0, len(other))
            text = text[:i] + other[k:k + 80] + text[i:]
    return text


def cases_for(mode, corpus, limit, seed):
    rng = random.Random(seed)
    paths = sorted(walk(corpus))
    ini = [p for p in paths if INI_NAME.search(p)]
    if mode == 'files':
        rest = sorted(set(paths) - set(ini))
        picked = ini + rng.sample(rest, min(limit, len(rest)))
        print(f'ini-like files={len(ini)} other files={len(picked) - len(ini)} of {len(rest)}')
        return [(p, t) for p in picked if (t := read(p)) is not None]
    seeds = [m[1].replace('\\n', '\n') for m in re.finditer(r"'((?:[^'\\]|\\.)*)'", read(CONFIG_TEST))]
    seeds = [s for s in seeds if len(s) > 3] + ['[a]\nx = 1\ny = %(x)s\n  %(x)s\nz: "q"\n[DEFAULT]\nd = 1\n[b]\nx=2\n']
    good = [t for p in rng.sample(ini, min(1500, len(ini))) if (t := read(p)) and len(t) < 4000]
    pool = [t for t in good if oracle(t, False) != b'P' or oracle(t, True) != b'P'] + seeds * 20
    print(f'fuzz seeds={len(pool)}')
    return [(f'fuzz{i}', mutate(rng, rng.choice(pool), rng.choice(pool))) for i in range(limit)]


def main():
    mode, binary, corpus = sys.argv[1:4]
    limit = int(sys.argv[4]) if len(sys.argv) > 4 else 20000
    seed = int(sys.argv[5]) if len(sys.argv) > 5 else 1
    cases = cases_for(mode, corpus, limit, seed)
    jobs = [(binary, cases[i:i + 200]) for i in range(0, len(cases), 200)]
    stats, bad = Counter(), []
    with Pool(4) as pool:
        for part, failures in pool.imap_unordered(compare, jobs):
            stats += part
            bad += failures
    print(f'cases={len(cases)} results={dict(stats)}')
    for name, header, text, want, got in sorted(bad, key=lambda b: len(b[2]))[:5]:
        print(f'\n{name} header={header}\n text={text[:400]!r}\n want={want!r}\n  got={got!r}')
    sys.exit(bool(bad))


if __name__ == '__main__':
    main()
