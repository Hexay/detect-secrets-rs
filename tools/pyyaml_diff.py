"""Compare crates/pyyaml with detect-secrets' YAML transformer.

Usage: pyyaml_diff.py {files|other|cases|fuzz} BINARY CORPUS_DIR [LIMIT] [SEED]
Run with oracle/venv-plain/bin/python -I. `files` is every YAML file, `other` is JSON, templates and front matter,
`cases` is pyyaml_cases.py. LIMIT is a stride-sampled file count, or the number of fuzz inputs. SEED also shifts the sample.
"""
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

from detect_secrets.transformers.exceptions import ParsingError
from detect_secrets.transformers.yaml import YAMLTransformer

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from pyyaml_cases import CASES, SNIPPETS  # noqa: E402

YAML = ('.yaml', '.yml', '.eyaml')
OTHER = ('.json', '.md', '.tpl', '.j2', '.properties', '.toml', '.cfg')
TESTS = 'Yelp-detect-secrets/tests/transformers/yaml_transformer_test.py'
SECONDS = 20
HANG_SECONDS = 4
MAX_SIZE = 1_500_000
WORKERS = 6


class Timeout(BaseException):
    pass


def on_alarm(*_):
    raise Timeout


def oracle(text):
    file = io.StringIO(text)
    file.name = 'x.yaml'
    signal.alarm(SECONDS if len(text) > 5000 else HANG_SECONDS)
    try:
        lines = YAMLTransformer().parse_file(file)
    except ParsingError:
        return b'P'
    except (Timeout, MemoryError):
        return b'T'
    except RecursionError:
        return b'CRecursionError: maximum recursion depth exceeded'
    except Exception as e:
        return f'C{type(e).__name__}: {e}'.encode()
    finally:
        signal.alarm(0)
    # A lone surrogate cannot exist in Rust.
    raw = [''.join('\ufffd' if '\ud800' <= c <= '\udfff' else c for c in line).encode() for line in lines]
    return b'L' + b''.join(struct.pack('<I', len(b)) + b for b in raw)


def without_escapes(message):
    """Drops what pycompat's repr leaves unescaped, and the lone surrogates Rust cannot hold."""
    return re.sub(r'\\+(u[0-9a-f]{4}|U[0-9a-f]{8})|[^\x00-\x7f]', '', message.decode())


def compare(job):
    binary, cases = job
    signal.signal(signal.SIGALRM, on_alarm)
    raw = [text.encode() for _, text in cases]
    data = b''.join(struct.pack('<I', len(b)) + b for b in raw)
    out = subprocess.run([binary], input=data, stdout=subprocess.PIPE, check=True).stdout
    stats, bad, at = Counter(), [], 0
    for name, text in cases:
        size, = struct.unpack_from('<I', out, at)
        got = out[at + 4:at + 4 + size]
        at += 4 + size
        want = oracle(text)
        hang = b'never finishes' in got
        kind = 'timeout' if want == b'T' else want[:want.find(b':')].decode() if want[:1] == b'C' else chr(want[0])
        stats[kind] += 1
        if want == b'T' and hang:
            continue
        if got != want and want[:1] == b'C' and without_escapes(got) == without_escapes(want):
            stats['repr only'] += 1
        elif got != want:
            bad.append((name, text, want[:400], got[:400]))
    return stats, bad


def read(path):
    try:
        with open(path, encoding='utf-8') as f:
            return f.read()
    except (UnicodeDecodeError, OSError):
        return None


def corpus(root, suffixes, limit, seed):
    paths = []
    for folder, dirs, names in os.walk(root):
        dirs.sort()
        paths += [os.path.join(folder, n) for n in sorted(names) if n.lower().endswith(suffixes)]
    step = max(1, len(paths) // limit) if limit else 1
    for path in paths[seed % step::step]:
        text = read(path) if os.path.isfile(path) else None
        if text is None or len(text) > MAX_SIZE:
            continue
        if path.endswith('.md'):
            if not text.startswith('---'):
                continue
            text = text[3:].split('\n---', 1)[0]
        yield path, text


def mutate(rng, seeds):
    text = rng.choice(seeds)
    lines = text.splitlines(keepends=True)
    if len(lines) > 30:
        start = rng.randrange(len(lines) - 20)
        lines = lines[start:start + rng.randint(1, 30)]
    for _ in range(rng.randint(1, 5)):
        action = rng.randrange(8)
        if action < 3 and lines:
            i, j = rng.randrange(len(lines)), rng.randrange(len(lines))
            if action == 0:
                del lines[i]
            elif action == 1:
                lines.insert(j, lines[i])
            else:
                lines[i], lines[j] = lines[j], lines[i]
            continue
        text = ''.join(lines)
        i = rng.randint(0, len(text))
        if action == 3:
            text = text[:i] + text[i + rng.randint(1, 3):]
        elif action == 4:
            text = text[:i] + text[i:i + 1] * 2 + text[i + 1:]
        elif action == 5:
            other = rng.choice(seeds)
            j = rng.randint(0, len(other))
            text = text[:i] + other[j:j + rng.randint(1, 80)] + text[i:]
        else:
            text = text[:i] + rng.choice(SNIPPETS) + text[i:]
        lines = text.splitlines(keepends=True)
    return ''.join(lines)


def soup(rng):
    return ''.join(rng.choice(SNIPPETS) for _ in range(rng.randint(1, 14)))


def fuzz(root, count, seed):
    rng = random.Random(seed)
    seeds = [text for _, text in corpus(root, YAML, 400, seed) if len(text) < 6000]
    seeds += [text for text in (read(os.path.join(root, TESTS)) or '').split("'''")[1::2]]
    seeds += CASES * 2
    for i in range(count):
        yield f'fuzz{seed}-{i}', soup(rng) if i % 3 == 0 else mutate(rng, seeds)


def main():
    mode, binary, root = sys.argv[1:4]
    limit = int(sys.argv[4]) if len(sys.argv) > 4 else 0
    seed = int(sys.argv[5]) if len(sys.argv) > 5 else 0
    if mode == 'cases':
        cases = [(f'case{i}', text) for i, text in enumerate(CASES)]
    elif mode == 'fuzz':
        cases = list(fuzz(root, limit or 20000, seed))
    else:
        cases = list(corpus(root, YAML if mode == 'files' else OTHER, limit, seed))
    size = 50 if mode != 'fuzz' else 500
    jobs = [(binary, cases[i:i + size]) for i in range(0, len(cases), size)]
    stats, bad = Counter(), []
    with Pool(WORKERS) as pool:
        for s, b in pool.imap_unordered(compare, jobs):
            stats += s
            bad += b
    print(f'{mode} seed {seed}: {len(cases)} compared, {len(bad)} mismatches', dict(stats))
    for name, text, want, got in sorted(bad, key=lambda b: len(b[1]))[:8]:
        print(f'--- {name}\n{text[:300]!r}\n want {want[:300]}\n  got {got[:300]}')
    sys.exit(bool(bad))


if __name__ == '__main__':
    main()
