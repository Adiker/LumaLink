# SPDX-License-Identifier: GPL-3.0-only
"""Toggle an isolated, unpacked source tree between RC fixture and release."""
from pathlib import Path
import re
import sys
import tomllib

if not Path('REVISION').exists() or Path('.git').exists():
    raise SystemExit('Run only in extracted source')
version = tomllib.loads(Path('Cargo.toml').read_text())['package']['version']
base = version.removesuffix('-rc.1')
if not re.fullmatch(r'\d+\.\d+\.\d+', base):
    raise SystemExit('Expected stable version')
new = {'rc': base+'-rc.1', 'release': base}[sys.argv[1]]
for path in (Path('Cargo.toml'), Path('Cargo.lock')):
    text = path.read_text()
    old = f'name = "lumalink"\nversion = "{version}"'
    if text.count(old) != 1:
        raise SystemExit(f'Unexpected version in {path}')
    path.write_text(text.replace(old, f'name = "lumalink"\nversion = "{new}"'))
print(new)
