"""Compares the Rust command-line parsers with upstream's argparse ones.

Run with the oracle interpreter; the presence of its optional packages selects the extras:
    oracle/venv-plain/bin/python tools/argparse_diff.py EXAMPLE_BINARY [--seed N] [--count N] [--show N]
"""
import argparse
import collections
import contextlib
import io
import json
import os
import pathlib
import subprocess
import sys
import tempfile

from argparse_cases import FILES, Generator

from detect_secrets.core.usage import ParserBuilder

FLAT = ('custom_root', 'num_cores', 'baseline')
NESTED = ('plugin', 'disable_plugin', 'filter', 'disable_filter')
LISTS = NESTED + ('exclude_lines', 'exclude_files', 'exclude_secrets', 'path', 'filename', 'filenames')
FLAGS = (
    'only_allowlisted', 'all_files', 'force_use_all_plugins', 'slim', 'list_all_plugins', 'no_verify', 'only_verified',
    'diff', 'stats', 'report', 'only_real', 'only_false', 'json',
)
FLOATS = ('base64_limit', 'hex_limit', 'gibberish_limit')
PLAIN = ('string', 'action', 'word_list_file', 'gibberish_model_file')
I64 = (-2**63, 2**63 - 1)


def build(program: str, argv0: str) -> ParserBuilder:
    sys.argv = [argv0]
    builder = ParserBuilder()
    return builder.add_console_use_arguments() if program == 'console' else builder.add_pre_commit_arguments()


def namespace(parsed: argparse.Namespace) -> dict:
    raw = vars(parsed)
    out = {name: raw.get(name) for name in PLAIN}
    out['verbose'] = raw['verbose'] or 0
    for name in FLAT:
        value = raw.get(name)
        out[name] = value[0] if isinstance(value, list) else value
    out['custom_root'] = out['custom_root'] or ''
    if out['num_cores'] is not None:
        out['num_cores'] = min(max(out['num_cores'], I64[0]), I64[1])
    for name in LISTS:
        value = raw.get(name) or []
        out[name] = [item[0] for item in value] if name in NESTED else value
    for name in FLAGS:
        out[name] = raw.get(name, False)
    for name in FLOATS:
        value = raw.get(name)
        out[name] = None if value is None else repr(value)
    unknown = set(raw) - set(out)
    assert not unknown, unknown
    return out


def expected(case: dict) -> dict:
    for name, value in case['env'].items():
        os.environ.pop(name, None)
        if value is not None:
            os.environ[name] = value
    builder = build(case['program'], case['argv0'])
    stdout, stderr = io.StringIO(), io.StringIO()
    argv = case['argv']
    if case['program'] == 'console' and not argv:
        argv = ['--help']
    try:
        with contextlib.redirect_stdout(stdout), contextlib.redirect_stderr(stderr):
            if 'post_error' in case:
                builder._post_processors = [_fail(case['post_error'])]
                builder._parser.parse_args = lambda _: argparse.Namespace()
                builder.parse_args(argv)
            return {'args': namespace(builder._parser.parse_args(argv))}
    except SystemExit as e:
        return {'code': e.code or 0, 'stdout': stdout.getvalue(), 'stderr': stderr.getvalue()}


def _fail(message: str):
    def fail(_):
        raise argparse.ArgumentTypeError(message)
    return fail


def generate(seed: int, count: int, extras: bool) -> list:
    g = Generator(seed, extras)
    cases = []

    def add(program, argv, env, argv0=None, **more):
        argv0 = argv0 or {'console': 'detect-secrets', 'hook': 'detect-secrets-hook'}[program]
        cases.append({'program': program, 'argv0': argv0, 'argv': argv, 'env': env, 'extras': extras, **more})

    plain = dict.fromkeys(['PYTHON_COLORS', 'NO_COLOR', 'FORCE_COLOR', 'TERM'])
    for columns in range(1, 201):
        for color in (None, '1'):
            env = {**plain, 'COLUMNS': str(columns), 'PYTHON_COLORS': color}
            for program, argv in [
                ('console', ['--help']), ('console', ['scan', '-h']), ('console', ['audit', '-h']), ('hook', ['-h']),
                ('console', ['audit']), ('console', ['--nope']),
            ]:
                add(program, argv, env)
            add('hook', [], env, post_error='bad thing')
            add('console', [], env, post_error='bad thing')
    for _ in range(count):
        program = g.rng.choice(['console', 'console', 'hook'])
        add(program, g.argv(program), g.env(), g.argv0(program))
    return cases


def main() -> int:
    options = argparse.ArgumentParser()
    options.add_argument('binary', type=pathlib.Path)
    options.add_argument('--seed', type=int, default=1)
    options.add_argument('--count', type=int, default=10000)
    options.add_argument('--show', type=int, default=5)
    o = options.parse_args()
    binary = o.binary.resolve()
    extras = '--word-list' in build('hook', 'x')._parser._option_string_actions
    cases = generate(o.seed, o.count, extras)
    kinds = collections.Counter()
    bad = 0
    with tempfile.TemporaryDirectory() as root:
        os.chdir(root)
        os.mkdir('d')
        for name in FILES:
            pathlib.Path(name).touch()
        text = ''.join(json.dumps(c) + '\n' for c in cases)
        run = subprocess.run([binary], input=text.encode(), stdout=subprocess.PIPE, check=True)
        got = [json.loads(r) for r in run.stdout.decode().split('\0')[:-1]]
        assert len(got) == len(cases), (len(got), len(cases))
        for case, actual in zip(cases, got):
            want = expected(case)
            kinds['parsed' if 'args' in want else f'exit {want["code"]}'] += 1
            if want != actual:
                bad += 1
                if bad <= o.show:
                    print('CASE', json.dumps(case, ensure_ascii=False))
                    for key in want.keys() | actual.keys():
                        if want.get(key) != actual.get(key):
                            print(f'  {key}\n   want {want.get(key)!r}\n   got  {actual.get(key)!r}')
        os.chdir('/')
    print(f'extras={extras} seed={o.seed} cases={len(cases)} {dict(kinds)} mismatches={bad}')
    return bad != 0


if __name__ == '__main__':
    sys.exit(main())
