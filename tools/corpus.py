"""Where the tools find the repositories to scan and the Python programs to compare with."""
import os
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
# One directory per repository. Must include Yelp/detect-secrets as Yelp-detect-secrets.
CORPUS = Path(os.environ.get('DETECT_SECRETS_CORPUS', ROOT / 'work/corpus')).resolve()
UPSTREAM = CORPUS / 'Yelp-detect-secrets'

_SCRIPTS = 'Scripts' if sys.platform == 'win32' else 'bin'
PYTHON = ROOT / 'oracle/venv-plain' / _SCRIPTS
PYTHON_EXTRAS = ROOT / 'oracle/venv' / _SCRIPTS
# On Windows, Python would otherwise read files in the local 8-bit encoding.
os.environ['PYTHONUTF8'] = '1'
