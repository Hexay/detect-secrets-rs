"""Repacks the programs and licences of a wheel as an archive for people without Python.

    pack_release.py WHEEL TARGET
"""
import io
import sys
import tarfile
import zipfile
from pathlib import Path

wheel, target = Path(sys.argv[1]), sys.argv[2]
name = f'detect-secrets-rs-{wheel.name.split("-")[1]}-{target}'
out = Path('archives')
out.mkdir(exist_ok=True)

with zipfile.ZipFile(wheel) as source:
    files = {Path(n).name: source.read(n) for n in source.namelist() if '/scripts/' in n or '/licenses/' in n}
assert sum(n.startswith('detect-secrets') for n in files) == 2, sorted(files)

if 'windows' in target:
    with zipfile.ZipFile(out / f'{name}.zip', 'w', zipfile.ZIP_DEFLATED) as archive:
        for file, data in files.items():
            archive.writestr(f'{name}/{file}', data)
else:
    with tarfile.open(out / f'{name}.tar.gz', 'w:gz') as archive:
        for file, data in files.items():
            entry = tarfile.TarInfo(f'{name}/{file}')
            entry.size, entry.mode = len(data), 0o755 if file.startswith('detect-secrets') else 0o644
            archive.addfile(entry, io.BytesIO(data))
print(name, sorted(files))
