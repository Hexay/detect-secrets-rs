"""Runs the hook from a wheel through pre-commit, on one clean file and one with a secret."""
import json
import subprocess
import sys
import tempfile
from pathlib import Path

wheel = Path(sys.argv[1]).resolve()
hook = {'id': 'detect-secrets', 'name': 'Detect secrets', 'entry': 'detect-secrets-hook', 'language': 'python',
        'additional_dependencies': [str(wheel)]}

with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as directory:
    repo = Path(directory)
    (repo / '.pre-commit-config.yaml').write_text(json.dumps({'repos': [{'repo': 'local', 'hooks': [hook]}]}))

    def run(name, text):
        (repo / name).write_text(text)
        subprocess.run(['git', 'add', '-A'], cwd=repo, check=True)
        result = subprocess.run([sys.executable, '-m', 'pre_commit', 'run', '--files', name], cwd=repo,
                                capture_output=True, text=True)
        print(result.stdout, result.stderr)
        return result

    subprocess.run(['git', 'init', '-q'], cwd=repo, check=True)
    assert run('clean.py', 'x = 1\n').returncode == 0
    found = run('leak.py', 'password = "hunter2hunter2"\n')
    assert found.returncode == 1 and 'leak.py:1' in found.stdout
