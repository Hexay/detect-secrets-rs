"""Compares command-line behaviour of the Rust port with detect-secrets 1.5.0 on a small fixture repository.

    parity_options.py [oracle|compare] [--filter TEXT] [--jobs N] [-v]

Every case (see parity_cases.py) gets a fresh fixture. Compared: exit codes, stdout, stderr unless Python printed a
traceback, and all files left behind. Python's results are cached.
"""
import argparse
import difflib
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import parity_cases
import parity_fixture
from corpus import PYTHON, PYTHON_EXTRAS, ROOT

WORK = ROOT / 'work' / 'options'
# A dead proxy: verification must never send fixture secrets anywhere.
OFFLINE = 'http://127.0.0.1:9'
# Windows programs do not start without some of these.
INHERITED = ('PATH', 'PATHEXT', 'SYSTEMROOT', 'COMSPEC', 'TEMP', 'TMP', 'USERPROFILE', 'PYTHONUTF8')
GENERATED_AT = re.compile(r'"generated_at": "[^"]*"')


def mask(data):
    return GENERATED_AT.sub('"generated_at": "X"', data.decode('utf-8', 'surrogateescape'))


def launcher(program, binaries):
    name, module = {'scan': ('detect-secrets', 'main'), 'hook': ('detect-secrets-hook', 'pre_commit_hook')}[program]
    if sys.platform == 'win32' and binaries in (PYTHON, PYTHON_EXTRAS):
        # The installed launcher puts its own path in usage messages, which the port does not imitate.
        start = f'import sys; from detect_secrets.{module} import main; sys.argv[0] = {name!r}; sys.exit(main())'
        return [binaries / 'python', '-c', start]
    return [binaries / name]


def run_step(step, repo, binaries, seed, extra):
    program, args, options = step
    args = [a.replace('{repo}', str(repo)) for a in args]
    if program == 'edit':
        path = repo / args[0]
        text = path.read_text(encoding='utf-8')
        assert args[1] in text, step
        path.write_text(text.replace(args[1], args[2]), encoding='utf-8')
        return []
    command = ['git'] if program == 'git' else launcher(program, binaries)
    environment = {**{k: os.environ[k] for k in INHERITED if k in os.environ}, 'HOME': str(WORK), 'PYTHONHASHSEED': str(seed), 'COLUMNS': '100',
                   'TERM': 'dumb', 'LANG': 'C.UTF-8', 'HTTPS_PROXY': OFFLINE, 'HTTP_PROXY': OFFLINE,
                   'DETECT_SECRETS_PYTHON': str(PYTHON / 'python'),
                   **extra, **options.get('env', {})}
    result = subprocess.run([*command, *args], cwd=repo / options.get('cwd', '.'), env=environment,
                            input=options.get('stdin', '').encode(), capture_output=True, timeout=300)
    if 'to' in options:
        (repo / options['to']).write_bytes(result.stdout)
    stderr = mask(result.stderr).replace('\r\n', '\n')
    return [program, result.returncode, mask(result.stdout), 'Traceback' if 'Traceback' in stderr else stderr]


def remove(directory):
    def make_writable(function, path, _):
        os.chmod(path, 0o700)
        function(path)
    if directory.exists():
        shutil.rmtree(directory, onexc=make_writable)


def run_case(name, binaries, seed=0):
    extra = {'DETECT_SECRETS_EXTRAS': 'word_list,gibberish'} if name.startswith('extras_') else {}
    base = WORK / name
    remove(base)
    repo = base / 'repo'
    shutil.copytree(WORK / 'fixture', repo, symlinks=True)
    steps = [run_step(step, repo, binaries, seed, extra) for step in parity_cases.cases()[name]]
    files = {}
    for path in sorted(repo.rglob('*')):
        relative = path.relative_to(repo)
        if path.is_file() and relative.parts[0] != '.git':
            content = mask(path.read_bytes())
            keep = path.suffix in ('.json', '.baseline')
            files[str(relative)] = content if keep else hashlib.sha1(content.encode('utf-8', 'replace')).hexdigest()
    remove(base)
    return {'steps': steps, 'files': files}


def difference(expected, actual):
    out = []
    for number, (old, new) in enumerate(zip(expected['steps'], actual['steps'])):
        for label, a, b in zip(('program', 'exit', 'stdout', 'stderr'), old, new):
            if a != b and not (label == 'stderr' and a == 'Traceback'):
                out += [f'step {number} {label}:', *diff(str(a), str(b))]
    for path in sorted(expected['files'].keys() | actual['files'].keys()):
        a, b = expected['files'].get(path, ''), actual['files'].get(path, '')
        if a != b:
            out += [f'file {path}:', *diff(a, b)]
    return out


def diff(a, b):
    return list(difflib.unified_diff(a.split('\n'), b.split('\n'), 'python', 'rust', lineterm='', n=1))[:40]


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('mode', choices=['oracle', 'compare'])
    parser.add_argument('--filter', default='')
    parser.add_argument('--jobs', type=int, default=4)
    parser.add_argument('--binaries', type=Path, default=ROOT / 'target/release')
    parser.add_argument('-v', action='store_true')
    args = parser.parse_args()

    version = parity_fixture.build(WORK / 'fixture')
    cache = WORK / 'cache'
    cache.mkdir(parents=True, exist_ok=True)

    def expected(name):
        key = hashlib.sha1(json.dumps([version, parity_cases.cases()[name]]).encode()).hexdigest()[:16]
        path = cache / f'{name}.{key}.json'
        if not path.exists():
            path.write_text(json.dumps(run_case(name, PYTHON_EXTRAS if name.startswith('extras_') else PYTHON)))
        return json.loads(path.read_text())

    def check(name):
        reference = expected(name)
        if args.mode == 'oracle':
            return name, []
        actual = run_case(name, args.binaries)
        lines = difference(reference, actual)
        if lines and name in parity_cases.ORDER_DEPENDENT:
            # Upstream's answer depends on hash randomisation, so any answer it can give is right.
            for seed in range(1, 40):
                if not difference(run_case(name, PYTHON, seed), actual):
                    return name, []
        return name, lines

    names = [name for name in parity_cases.cases() if args.filter in name]
    with ThreadPoolExecutor(args.jobs) as pool:
        results = list(pool.map(check, names))
    bad = [(name, lines) for name, lines in results if lines]
    for name, lines in bad:
        print(f'DIFFERENT {name}')
        if args.v:
            print('\n'.join(line[:300] for line in lines[:60]))
    print(f'{len(results) - len(bad)}/{len(results)} cases {"recorded" if args.mode == "oracle" else "identical"}')
    return bool(bad)


sys.exit(main())
