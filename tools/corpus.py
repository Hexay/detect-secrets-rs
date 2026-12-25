"""Where the repositories that the tools scan are cloned, one directory each. Must include Yelp/detect-secrets."""
import os
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CORPUS = Path(os.environ.get('DETECT_SECRETS_CORPUS', ROOT / 'work/corpus')).resolve()
UPSTREAM = CORPUS / 'Yelp-detect-secrets'
