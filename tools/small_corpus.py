"""Clones the pinned public repositories that CI scans with Python and with the port."""
import subprocess

from corpus import CORPUS

REPOSITORIES = {
    'Yelp/detect-secrets': '5e141933554a0b74e7341841f318be21e895339c',
    'PyCQA/bandit': 'ed5626eb6027579df2567aefb35c5f78df13ee45',
    'SigmaHQ/pySigma': 'becabfe1816500ae67230c756578f86c995b6e0e',
    'composer/satis': '1fa3d9f113a2fb5755e763cea2e7b36acec591f5',
    'jsvine/pdfplumber': 'af4c1b149d736e876197c345a6b0378d17b3d189',
    'less/less.js': '713331655e437401dfea6cd233893a69762734e1',
    'microsoft/lsif-node': '56406127f7c3dd20f9e92392c34505fbe7134483',
    'nodejs/gyp-next': '8dd23a15af215fb7d40e70d025e951e58f7538fb',
    'prometheus/client_python': 'f97233ee386eb076e4892776f8c538783303cab4',
    'spdx/tools-python': 'cef432adee09dbff2eedf7e33e4aa8be7c11ccfd',
}

for name, commit in REPOSITORIES.items():
    target = CORPUS / name.replace('/', '-')
    if target.exists():
        continue
    target.mkdir(parents=True)
    git = ['git', '-C', str(target)]
    subprocess.run([*git, 'init', '-q'], check=True)
    subprocess.run([*git, 'fetch', '-q', '--depth', '1', f'https://github.com/{name}', commit], check=True)
    subprocess.run([*git, 'checkout', '-q', 'FETCH_HEAD'], check=True)
