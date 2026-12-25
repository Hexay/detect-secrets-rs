"""Compares help and errors when stdout is a real terminal: detected width and colour.

    oracle/venv-plain/bin/python tools/argparse_tty.py EXAMPLE_BINARY
"""
import fcntl
import itertools
import json
import os
import pty
import struct
import subprocess
import sys
import termios

ORACLE = '''
import sys
from detect_secrets.core.usage import ParserBuilder
sys.argv[0] = "detect-secrets"
ParserBuilder().add_console_use_arguments()._parser.parse_args(sys.argv[1:])
'''
NAMES = ('COLUMNS', 'PYTHON_COLORS', 'NO_COLOR', 'FORCE_COLOR', 'TERM')


def run(command: list, env: dict, columns: int, stdin: str = '') -> tuple:
    leader, follower = pty.openpty()
    fcntl.ioctl(follower, termios.TIOCSWINSZ, struct.pack('HHHH', 24, columns, 0, 0))
    attributes = termios.tcgetattr(follower)
    attributes[1] &= ~termios.OPOST
    termios.tcsetattr(follower, termios.TCSANOW, attributes)
    child = subprocess.Popen(command, env=env, stdin=subprocess.PIPE, stdout=follower, stderr=subprocess.PIPE)
    os.close(follower)
    child.stdin.write(stdin.encode())
    child.stdin.close()
    stdout = b''
    while True:
        try:
            chunk = os.read(leader, 65536)
        except OSError:
            break
        if not chunk:
            break
        stdout += chunk
    os.close(leader)
    stderr = child.stderr.read().decode()
    return child.wait(), stdout.decode(), stderr


def main() -> int:
    binary = os.path.abspath(sys.argv[1])
    base = {k: v for k, v in os.environ.items() if k not in NAMES}
    environments = [{'TERM': 'xterm'}, {'TERM': 'dumb'}, {}, {'TERM': 'xterm', 'NO_COLOR': '1'}, {'COLUMNS': '57'}]
    commands = (['--help'], ['scan', '-h'], ['audit'], ['--version'])
    total = bad = 0
    for columns, extra, argv in itertools.product((0, 5, 30, 80, 133), environments, commands):
        env = {**base, **extra}
        want = run([sys.executable, '-c', ORACLE, *argv], env, columns)
        case = {'program': 'console', 'argv0': 'detect-secrets', 'argv': argv, 'extras': False}
        case['env'] = {name: extra.get(name) for name in NAMES}
        _, raw, _ = run([binary], env, columns, json.dumps(case) + '\n')
        got = json.loads(raw.rstrip('\0'))
        got = got['code'], got['stdout'], got['stderr']
        total += 1
        if got != want:
            bad += 1
            print('CASE', columns, extra, argv, f'\n want {want}\n got  {got}')
    print(f'tty cases={total} mismatches={bad}')
    return bad != 0


if __name__ == '__main__':
    sys.exit(main())
