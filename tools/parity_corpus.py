"""Compares whole-repository scans of the Rust port with detect-secrets 1.5.0.

    parity_corpus.py oracle  [--jobs N] [--filter TEXT]    run Python once per repository and cache its output
    parity_corpus.py compare [--jobs N] [--filter TEXT]    run the port and diff against the cache; --record fills it,
                                                           --show prints the diffs
    parity_corpus.py self --reference BINARY               diff the port against an older build of itself

Always scans with --no-verify: the corpus may hold live secrets, and verification would send them out.
"""
import argparse
import difflib
import hashlib
import json
import os
import re
import subprocess
import sys
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from corpus import CORPUS, PYTHON, ROOT

CACHE = ROOT / 'work' / 'oracle'
ARGUMENTS = ['scan', '--no-verify']
GENERATED_AT = re.compile(rb'"generated_at": "[^"]*"')


def repositories(text):
    return sorted(p for p in CORPUS.iterdir() if (p / '.git').exists() and text in p.name)


def revision(repo):
    """Commit plus uncommitted changes, so a modified clone does not reuse a stale result."""
    git = ['git', '-C', str(repo)]
    head = subprocess.run([*git, 'rev-parse', 'HEAD'], capture_output=True).stdout
    status = subprocess.run([*git, 'status', '--porcelain', '-uno'], capture_output=True).stdout
    return hashlib.sha1(head + status).hexdigest()[:16]


def run(command, repo):
    start = time.monotonic()
    result = subprocess.run(command, cwd=repo, capture_output=True, env={**os.environ, 'PYTHONHASHSEED': '0'})
    return result.returncode, GENERATED_AT.sub(b'"generated_at": "X"', result.stdout), time.monotonic() - start


def record(repo):
    target = CACHE / f'{repo.name}.{revision(repo)}.json'
    if target.exists():
        return repo.name, None
    code, stdout, seconds = run([PYTHON / 'detect-secrets', '-c', '1', *ARGUMENTS], repo)
    target.write_text(json.dumps({'code': code, 'stdout': stdout.decode(), 'seconds': seconds}))
    return repo.name, seconds


def compare(repo, binary):
    source = CACHE / f'{repo.name}.{revision(repo)}.json'
    if not source.exists():
        return repo.name, 'missing', 0, 0
    expected = json.loads(source.read_text())
    code, stdout, seconds = run([binary, '-c', '2', *ARGUMENTS], repo)
    stdout = stdout.decode()
    if (code, stdout) == (expected['code'], expected['stdout']):
        return repo.name, 'same', expected['seconds'], stdout.count('"hashed_secret"')
    diff = difflib.unified_diff(expected['stdout'].splitlines(), stdout.splitlines(), 'python', 'rust', lineterm='', n=3)
    (CACHE / f'{repo.name}.diff').write_text(f'exit {expected["code"]} vs {code}\n' + '\n'.join(diff))
    return repo.name, 'DIFFERENT', expected['seconds'], 0


def compare_builds(repo, binary, reference):
    old, new = (run([b, '-c', '1', *ARGUMENTS], repo) for b in (reference, binary))
    return repo.name, 'same' if old[:2] == new[:2] else 'DIFFERENT', old[2], new[1].count(b'"hashed_secret"'), new[2]


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('mode', choices=['oracle', 'compare', 'self'])
    parser.add_argument('--jobs', type=int, default=4)
    parser.add_argument('--filter', default='')
    parser.add_argument('--binary', default=str(ROOT / 'target/release/detect-secrets'))
    parser.add_argument('--reference', default=str(ROOT / 'work/reference/detect-secrets'))
    parser.add_argument('--record', action='store_true')
    parser.add_argument('--show', action='store_true')
    args = parser.parse_args()
    CACHE.mkdir(parents=True, exist_ok=True)
    repos = repositories(args.filter)
    with ThreadPoolExecutor(args.jobs) as pool:
        if args.mode == 'oracle' or args.record:
            for done, (name, seconds) in enumerate(pool.map(record, repos), 1):
                if seconds is not None:
                    print(f'{done}/{len(repos)} {name} {seconds:.1f}s', flush=True)
        if args.mode == 'oracle':
            return 0
        if args.mode == 'self':
            results = list(pool.map(lambda repo: compare_builds(repo, args.binary, args.reference), repos))
            for name, status, *_ in results:
                if status != 'same':
                    print(status, name)
            print(f'{sum(r[1] == "same" for r in results)}/{len(results)} identical, {sum(r[3] for r in results)} secrets, '
                  f'wall {sum(r[2] for r in results):.1f}s -> {sum(r[4] for r in results):.1f}s')
            return any(r[1] != 'same' for r in results)
        results = list(pool.map(lambda repo: compare(repo, args.binary), repos))
    for name, status, _, _ in results:
        if status != 'same':
            print(status, name)
            if args.show and status == 'DIFFERENT':
                print((CACHE / f'{name}.diff').read_text()[:4000])
    same = [r for r in results if r[1] == 'same']
    usage = os.times()
    print(f'{len(same)}/{len(results)} identical, {sum(r[3] for r in same)} secrets, '
          f'port CPU {usage.children_user + usage.children_system:.1f}s, python wall {sum(r[2] for r in results):.0f}s')
    return not same or len(same) != len(results)


sys.exit(main())
