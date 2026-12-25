"""Writes crates/pycompat/testdata/ntpath.tsv: what CPython's ntpath makes of awkward Windows paths."""
import itertools
import ntpath
from pathlib import Path

TARGET = Path(__file__).resolve().parent.parent / 'crates/pycompat/testdata/ntpath.tsv'
PATHS = ['', '.', '..', 'a', 'a.b', 'a/b', 'a\\b\\', '..\\a', 'a//b/./c/../d', '/', '\\a', '/a/../../b', 'C:', 'c:', 'C:a', 'c:x',
         'C:/', 'C:\\', 'C:\\a\\b.py', 'c:/a', 'D:\\x', 'D:y', '\\\\server\\share', '\\\\server\\share\\', '//server/share/a/..',
         '\\\\server', '\\\\?\\C:\\a', '\\\\?\\UNC\\server\\share\\a', 'é:\\a', 'naïve.py', 'a:b', ' ', 'a b\\c d']

lines = []
for a, b in itertools.product(PATHS, repeat=2):
    joined = ntpath.join(a, b)
    lines.append('\t'.join([a, b, joined, ntpath.normpath(joined), ntpath.basename(joined)]))
TARGET.parent.mkdir(exist_ok=True)
TARGET.write_text('\n'.join(lines) + '\n')
print(len(lines), 'vectors')
