"""Builds the repository that parity_options.py runs in: upstream test data, handwritten edge cases, corpus samples."""
import hashlib
import json
import shutil
import subprocess
import sys
from pathlib import Path

from corpus import CORPUS, UPSTREAM
SUFFIXES = ['.py', '.js', '.java', '.go', '.c', '.cpp', '.yaml', '.yml', '.ini', '.cfg', '.conf', '.properties', '.json',
            '.md', '.sh', '.php', '.rb', '.ts', '.html', '.xml', '.toml', '.tf', '.env', '.cs', '.m', '.txt', '']
PER_SUFFIX = 4
MARKERS = (b'password', b'secret', b'token', b'api_key', b'BEGIN')

MADE = {
    'mixed.py': '''import os
password = "hunter2hunter2"
other_password = "hunter2hunter2"  # pragma: allowlist secret
# pragma: allowlist nextline secret
token_secret = "nextlinevalue99"
aws_key = 'AKIAIOSFODNN7EXAMPLZ'
both = "2b00042f7481c7b056c4b410d28f33cf"; secret = "2b00042f7481c7b056c4b410d28f33cf"
number_hex = "11223344556677889900"
password = os.environ["PASSWORD"]
password = get_secret("abc")
basic = "https://user:s3cr3tpw@example.com/path"
unicode_password = "pässwörd→value"
db_password = "İstanbulKELVIN"
key_id = "c3VwZXIgbG9uZyBzdHJpbmcgc2hvdWxkIGNhdXNlIGVub3VnaCBlbnRyb3B5"
''',
    'clean.txt': 'nothing to see\n',
    'empty.txt': '',
    'app.yaml': '''a:
  password: plainvalue123
  secret: "quoted value"
  list: [one, "2b00042f7481c7b056c4b410d28f33cf"]
  binary: !!binary |
    c3VwZXIgbG9uZyBzdHJpbmcgc2hvdWxkIGNhdXNlIGVub3VnaCBlbnRyb3B5
  block: |
    password = "insideblock1"
  allowed_password: "skipme12345"  # pragma: allowlist secret
''',
    'multi.yml': 'a: 1\n---\npassword: "seconddoc12"\n',
    'broken.yaml': 'a: [1\npassword: "brokenyaml12"\n',
    'app.ini': '[db]\npassword = inivalue123\nmulti = 2b00042f7481c7b056c4b410d28f33cf\n  c3VwZXIgbG9uZyBzdHJpbmcg\n',
    'noheader.conf': 'password = noheader123\nkey = 2b00042f7481c7b056c4b410d28f33cf\n',
    'plain.properties': 'db.password=propvalue12\n',
    'crlf.py': 'x = 1\r\npassword = "crlfvalue12"\r\n',
    'separators.py': 'a = 1\x0c\npassword = "formfeed123"\x0b\nsecret = "ls\u2028value12"\r\n',
    'latin1.py': b'password = "caf\xe9 value12"\n',
    'binary.bin': b'\x00\x01password = "inbinary123"\n',
    'nulbyte.py': b'password = "with\x00nul12345"\n',
    'main.go': 'package main\nvar password := "govalue1234"\nfunc f() { secret := `backtick123` }\n',
    'main.c': '#define X\nchar *password = "cvalue12345";\nif (secret[4] == "cvalue99") {}\n',
    'main.cpp': 'std::string password("cppvalue123");\nsecret.assign("cppassign12");\n',
    'token.txt': 'xoxb-123456789012-abcdefabcdef\nghp_' + 'aB3' * 12 + '\nnpm //registry.npmjs.org/:_authToken=npm_' + 'x' * 36
                 + '\neyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dBjftJeZ4CVPmB92K27uhbUJU1p1r_wW1g\n'
                 + '8.8.8.8 10.0.0.1 169.254.169.254\n-----BEGIN RSA PRIVATE KEY-----\n',
    'swagger.json': '{"password": "inswagger12"}\n',
    'package-lock.json': '{"password": "inlockfile1"}\n',
    'naïve.py': 'password = "unicodename1"\n',
    'with space.py': 'password = "spacename123"\n',
    'quote"name.py': 'password = "quotename123"\n',
    'plugin.py': 'from detect_secrets.plugins.base import RegexBasedDetector\nimport re\n\n\n'
                 'class HippoDetector(RegexBasedDetector):\n    secret_type = "Hippo"\n'
                 '    denylist = [re.compile("hunter2[a-z]+")]\n',
    'filters.py': 'def is_short(secret):\n    return len(secret) < 12\n',
    'tiny.model': json.dumps({'charset': 'abcdeghnoprstuw', 'ngram_size': 2, 'counts': {
        a: {b: 10 + 13 * i + 7 * j for j, b in enumerate('abcdeghnoprstuw')} for i, a in enumerate('abcdeghnoprstuw')}}),
    'no_version.json': '{"results": {}}\n',
}

if sys.platform == 'win32':
    del MADE['quote"name.py']

OLD_RESULT = {'made/mixed.py': [{'hashed_secret': hashlib.sha1(b'hunter2hunter2').hexdigest(), 'is_secret': True,
                                 'is_verified': False, 'line_number': 2, 'type': 'Secret Keyword'}]}
OLD_PLUGINS = [{'name': 'AWSKeyDetector'}, {'name': 'Base64HighEntropyString', 'base64_limit': 4.5},
               {'name': 'HexHighEntropyString', 'hex_limit': 3}, {'name': 'KeywordDetector', 'keyword_exclude': None}]
OLD = {
    'v0_11': {'exclude_regex': 'sampled/.*', 'plugins_used': OLD_PLUGINS, 'version': '0.11.4'},
    'v0_12': {'exclude': {'files': None, 'lines': 'nothing'}, 'word_list': {'file': None, 'hash': None},
              'plugins_used': OLD_PLUGINS, 'version': '0.12.0'},
    'v0_14': {'exclude': {'files': 'sampled', 'lines': None}, 'word_list': {'file': None, 'hash': None},
              'custom_plugin_paths': [], 'plugins_used': OLD_PLUGINS, 'version': '0.14.3'},
    'v1_0': {'filters_used': [{'path': 'detect_secrets.filters.heuristic.is_potential_uuid'}],
             'plugins_used': [{'name': 'KeywordDetector', 'keyword_exclude': 'foo'}], 'version': '1.0.3'},
}


def samples():
    """The first small files per extension that mention a secret, taken from different repositories."""
    listing = subprocess.run(['git', '-C', str(CORPUS), 'version'], capture_output=True)
    assert listing.returncode == 0
    counts = dict.fromkeys(SUFFIXES, 0)
    for repo in sorted(CORPUS.iterdir()):
        names = subprocess.run(['git', '-C', str(repo), 'ls-files'], capture_output=True, text=True).stdout.splitlines()
        taken = set()
        for name in names:
            suffix = Path(name).suffix
            path = repo / name
            if suffix in taken or counts.get(suffix, PER_SUFFIX) >= PER_SUFFIX or not path.is_file():
                continue
            if 200 < path.stat().st_size < 12_000 and any(m in path.read_bytes() for m in MARKERS):
                counts[suffix] += 1
                taken.add(suffix)
                yield f'{repo.name}-{Path(name).name}', path


def build(target):
    """Creates the fixture unless it is current, and returns a hash of its definition."""
    source = Path(__file__).read_bytes()
    version = hashlib.sha1(source).hexdigest()
    stamp = target.parent / 'fixture.version'
    if stamp.exists() and stamp.read_text() == version:
        return version
    shutil.rmtree(target, ignore_errors=True)
    (target / 'sampled').mkdir(parents=True)
    shutil.copytree(UPSTREAM / 'test_data', target / 'upstream')
    (target / 'made').mkdir()
    for name, content in MADE.items():
        (target / 'made' / name).write_bytes(content if isinstance(content, bytes) else content.encode())
    for name, baseline in OLD.items():
        text = json.dumps({**baseline, 'generated_at': '2020-01-01T00:00:00Z', 'results': OLD_RESULT}, indent=2)
        (target / 'made' / f'{name}.json').write_text(text + '\n')
    (target / 'made' / 'link.py').symlink_to('mixed.py')
    (target / 'made' / 'linkdir').symlink_to('../upstream', target_is_directory=True)
    (target / 'made' / 'dangling.py').symlink_to('nowhere')
    for name, path in samples():
        shutil.copyfile(path, target / 'sampled' / name)
    git = ['git', '-C', str(target), '-c', 'user.name=x', '-c', 'user.email=x@example.com']
    subprocess.run([*git, 'init', '-q'], check=True)
    subprocess.run([*git, 'add', '-A'], check=True)
    subprocess.run([*git, 'commit', '-qm', 'fixture'], check=True)
    (target / 'made' / 'untracked.py').write_text('password = "untracked123"\n')
    stamp.write_text(version)
    return version
