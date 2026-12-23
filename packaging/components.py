# SPDX-License-Identifier: GPL-3.0-only
"""Stage component records and attribution from the vendored release tree."""
import sys
sys.dont_write_bytecode = True
from assets import record_assets
import argparse
import csv
import json
from pathlib import Path
import shutil
import tomllib

parser = argparse.ArgumentParser()
parser.add_argument('channel', choices=['aur', 'deb', 'appimage', 'nsis'])
parser.add_argument('output', type=Path)
args = parser.parse_args()
out = args.output
out.mkdir(parents=True, exist_ok=True)
for path in ('COPYING', 'THIRD_PARTY_NOTICES.md', 'REVISION'):
    shutil.copyfile(path, out/path)
shutil.copytree('LICENSES', out/'LICENSES', dirs_exist_ok=True)
platform = 'windows' if args.channel == 'nsis' else 'linux'
lock = tomllib.loads(Path('Cargo.lock').read_text())['package']
checksums = {(p['name'], p['version']): p['checksum'] for p in lock if 'checksum' in p}
fallback = {'accesskit': 'accesskit', 'lyon_': 'lyon_path', 'bluez-': 'bluez-async',
            'rspolib': 'rspolib', 'taffy': 'taffy', 'clipboard-win': 'clipboard-win'}
version = tomllib.loads(Path('Cargo.toml').read_text())['package']['version']
rev = (out/'REVISION').read_text().strip()
items = [('lumalink', version, args.channel, 'GPL-3.0-only', rev, 'COPYING')]
seen = set()
dependencies = []
with (out/'DEPENDENCIES.txt').open('w', encoding='utf-8', newline='\n') as notices:
    def include(path):
        data = path.read_bytes()
        if data not in seen:
            seen.add(data)
            notices.write(f'\n===== {path.as_posix()} =====\n')
            notices.write(data.decode('utf-8')+'\n')

    for extra in sorted(Path('LICENSES').iterdir()):
        include(extra)
    for row in csv.DictReader(Path('docs/license-baseline.tsv').read_text().splitlines(), delimiter='\t'):
        role = row[platform]
        if role == '-':
            continue
        name, ver = row['package'], row['version']
        root = Path('vendor')/f'{name}-{ver}'
        dependencies.append(root)
        checksum = checksums[name, ver]
        if json.loads((root/'.cargo-checksum.json').read_text())['package'] != checksum:
            raise SystemExit(f'Wrong source for {root}')
        paths = sorted(p for p in root.rglob('*') if p.is_file() and
                       (p.name.lower().startswith(('license','licence','copying','notice','copyright','ofl'))
                        or p.parent.name == 'LICENSES'))
        if not paths:
            prefix = next(key for key in fallback if name.startswith(key))
            paths = sorted(Path('packaging/notices').glob(fallback[prefix]+'-*'))
        if not paths:
            raise SystemExit(f'Missing notices for {root}')
        for path in paths:
            include(path)
        items.append((name,ver,role,row['license'],checksum,'DEPENDENCIES.txt'))
    record_assets(args.channel, out, notices, include, dependencies)
    if args.channel == 'appimage':
        include(Path('packaging/notices/AppImage-runtime-MIT'))
        items.append(('type2-runtime','fedfad51acc2860b2916a1eef32ba4a500ff31ef','runtime','MIT',
                      '617aa77314d57c8b8e4fae9c3f0b35af7b30d5529cb69e98f64f92510ed98a46','DEPENDENCIES.txt'))
with (out/'COMPONENTS.tsv').open('w', encoding='utf-8', newline='') as stream:
    writer = csv.writer(stream, delimiter='\t', lineterminator='\n')
    writer.writerow(('name','version','role','license_expression','sha256_or_revision','notice'))
    writer.writerows(items)
print(args.channel, len(items), 'components')
