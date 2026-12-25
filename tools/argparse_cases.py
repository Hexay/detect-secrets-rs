"""Random command lines for argparse_diff.py."""
import random

FILES = ['a.py', 'base.json', 'sp ace.py', '-dash.py', 'é.txt', 'd/b.py']
PATHS = FILES + ['missing', 'd', '.', '', '-', '/dev/null', './a.py', 'a.py\n']
NUMBERS = [
    '0', '4.5', '8', '8.0', '8.01', '-1', '-0', '-.5', '-1e3', 'nan', 'inf', '-inf', '1_0', '1__0', '_1', '1_', ' 3 ',
    '\t3\n', '٣', '٣.٥', '1e1', '1e', '.5', '5.', '.', '0x1', '+2', '++2', 'abc', '', "it's", 'a"b\'', '\x07', 'é',
    '1e400', '-٣', '9' * 30, '7.999999999999999999', '3\u2009', '１.２', '1_0e-1_0', 'Infinity', 'infinit', '12.', '3 4',
]
FILTERS = [
    'detect_secrets.filters.common.is_invalid_file', 'a.py::f', 'file://a.py::f', 'file://a.py', 'a.py', 'missing::f',
    'http://x/y', 'http://x::f', 'file:a.py::f', 'FILE://a.py::f', 'file:///dev/null::f', 'd/b.py::g', 'file://d/b.py::g',
    'd/b.py::g::h', 'file://[::1', 'http://[::1]/::f', '[::1]::f', '//[x]/a', 'a.py?x::f', 'a.py#x::f', 'd/b.py::f#g',
    'd/b.py::f?g', ' a.py::f', 'a.py\t::f', '', '::', ':', 'x:y', '1:y::z', 'é.txt::f', '//a：b/c::d', 'sp ace.py::f',
    '/dev/null::f', '//[v1.a]/x', '//[1.2.3.4]/x', '//[::1%e]/x', '//a[::1]/x', 'https:a::b', 'd/b.py;x::f',
    '//[::ffff:1.2.3.4]/x', '//[::1]x/y', '//u@[::1]:80/y', '//[]/x', '//[v.a]/x', 'a.b-c+d:e::f',
]
PLUGINS = ['KeywordDetector', 'Base64HighEntropyString', 'keyworddetector', 'IPPublicDetector', '', 'Nope', 'A B']
TEXTS = ['foo', 'a b', '-x', '--', '-', '', '.*\\.py$', '-1', 'scan', 'audit', 'é\u200b', "o'k", '-a b', '--foo bar', '=']
JUNK = [
    '--', '-', '-x', '--nope', '--nope=1', '-1', '-1.5', '-.5', '-٣', '--no', '---', '-é', '-vx', '-xv', '-=', '--=',
    '-h1', '-v=', '-v=v', '-vv=1', '-v-', '-v-n', '-vé', '-c=3', '-c3=', '-nv', '-vnf', '-ncx', '-vC', '-C', '-hv', '-vh',
    '--help=1', '--verbose=', '--version=2', '-x y', '--no-verify=1', '--only', '-only', '-f=a.py::f', '-pa.py', '-p=a.py',
    '-1x', '-1 2', '-vc', '-vc2', '-vvvC.', '-n=n', '-né', '-n\n',
]
SCAN_FLAGS = ['--only-allowlisted', '--all-files', '--force-use-all-plugins', '--slim']
SHARED_FLAGS = ['--list-all-plugins', '-n', '--no-verify', '--only-verified']
AUDIT_FLAGS = ['--diff', '--stats', '--report', '--only-real', '--only-false', '--json']
BASE_FLAGS = ['-v', '-vv', '--verbose', '-vvv']
VALUED = {
    '--baseline': PATHS, '-p': PATHS, '--plugin': PATHS, '--base64-limit': NUMBERS, '--hex-limit': NUMBERS,
    '--disable-plugin': PLUGINS, '--exclude-lines': TEXTS, '--exclude-files': TEXTS, '--exclude-secrets': TEXTS,
    '-f': FILTERS, '--filter': FILTERS, '--disable-filter': TEXTS,
}
EXTRA_VALUED = {'--word-list': PATHS, '--gibberish-model': PATHS, '--gibberish-limit': NUMBERS}
BASE_VALUED = {'-C': PATHS + TEXTS, '-c': NUMBERS, '--cores': NUMBERS}
GOOD = {
    id(PATHS): ['a.py', 'base.json', 'sp ace.py', 'd/b.py'], id(NUMBERS): ['0', '4.5', '8', '3', ' 3 '],
    id(PLUGINS): PLUGINS[:2], id(TEXTS): ['foo', 'a b', '.*'], id(FILTERS): ['a.b.c', 'd/b.py::g', 'file://a.py::f'],
}


class Generator:
    def __init__(self, seed: int, extras: bool) -> None:
        self.rng = random.Random(seed)
        self.valued = {**VALUED, **(EXTRA_VALUED if extras else {})}

    def abbreviate(self, flag: str, rate: float) -> str:
        if flag.startswith('--') and self.rng.random() < rate:
            return flag[:self.rng.randint(3, len(flag))]
        return flag

    def option(self, flags: list, valued: dict, valid: bool) -> list:
        r = self.rng
        if r.random() < 0.5:
            flag = self.abbreviate(r.choice(flags), 0.05 if valid else 0.3)
            return [flag if valid or r.random() < 0.95 else flag + '=x']
        flag = r.choice(list(valued))
        pool = valued[flag]
        value = r.choice(GOOD.get(id(pool), ['3'] if pool is NUMBERS else ['a.py']) if valid else pool)
        short = len(flag) == 2
        flag = self.abbreviate(flag, 0.05 if valid else 0.3)
        style = r.random()
        if style < 0.25:
            return [flag + ('' if short else '=') + value]
        if not valid and style < 0.33:
            return [flag]
        if not valid and style < 0.38:
            return [flag, value, r.choice(pool)]
        return [flag, value]

    def sequence(self, flags: list, valued: dict, positionals: list, valid: bool) -> list:
        r = self.rng
        out = []
        for _ in range(r.choice([0, 1, 1, 2, 3, 4, 6])):
            roll = r.random()
            if roll < 0.25:
                out.append(r.choice(positionals))
            elif roll < 0.35 and not valid:
                out.append(r.choice(JUNK))
            else:
                out += self.option(flags, valued, valid)
        if not valid and r.random() < 0.08:
            out.insert(r.randint(0, len(out)), r.choice(['-h', '--help', '--version', '--he', '--vers', '--ver']))
        return out

    def argv(self, program: str) -> list:
        r = self.rng
        valid = r.random() < 0.4
        positionals = ['a.py', 'base.json', 'x y', 'scan'] if valid else PATHS + TEXTS
        shared = SHARED_FLAGS[:3] if valid else SHARED_FLAGS
        if program == 'hook':
            return self.sequence(
                BASE_FLAGS + shared + ['--json'], {**BASE_VALUED, **self.valued}, positionals, valid)
        out = []
        for _ in range(r.choice([0, 0, 0, 1, 2])):
            out += self.option(BASE_FLAGS, BASE_VALUED, valid)
        if not valid and r.random() < 0.15:
            out.append(r.choice(JUNK + TEXTS + ['-h', '--version', '--ver']))
        roll = r.random()
        if roll < 0.6:
            out.append('scan')
            valued = {'--string': TEXTS, **self.valued}
            out += self.sequence(SCAN_FLAGS + shared + ['--string'], valued, positionals, valid)
        elif roll < 0.95:
            out.append('audit')
            flags = AUDIT_FLAGS[:4] if valid else AUDIT_FLAGS + ['-v', '--only']
            out += self.sequence(flags, {'--diff': TEXTS} if not valid else {'--report': ['a.py']}, positionals, valid)
            if valid:
                out.append('base.json')
        return out

    def env(self) -> dict:
        r = self.rng
        columns = None if r.random() < 0.1 else str(r.randint(20, 200))
        if r.random() < 0.05:
            columns = r.choice(['0', '-5', '1', '7', '12', 'x', '', ' 90 ', '1_00', '٩٠', '1000', '9' * 25])
        env = dict.fromkeys(['PYTHON_COLORS', 'NO_COLOR', 'FORCE_COLOR', 'TERM'])
        for name, values in {
            'PYTHON_COLORS': ['0', '1', '', '2'], 'NO_COLOR': ['', '1'], 'FORCE_COLOR': ['', '1', '0'],
            'TERM': ['dumb', 'xterm'],
        }.items():
            if r.random() < 0.25:
                env[name] = r.choice(values)
        return {'COLUMNS': columns, **env}

    def argv0(self, program: str) -> str:
        name = {'console': 'detect-secrets', 'hook': 'detect-secrets-hook'}[program]
        roll = self.rng.random()
        if roll < 0.8:
            return name
        return self.rng.choice([f'/usr/local/bin/{name}', './x', 'é-tool', 'a b', 'p' * 40, 'n' * 90, 'dir/', '__main__.py'])
