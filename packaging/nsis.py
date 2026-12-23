# SPDX-License-Identifier: GPL-3.0-only
"""Build a user-scoped installer and enumerate only owned files for removal."""
from pathlib import Path, PureWindowsPath
import shutil
import subprocess as sp
import sys
import tempfile
import tomllib

version = tomllib.loads(Path('Cargo.toml').read_text())['package']['version']
dest = Path(sys.argv[2]).resolve()
dest.mkdir(parents=True, exist_ok=True)
with tempfile.TemporaryDirectory() as tmp:
    stage = Path(tmp)
    files = stage/'payload'
    sp.run([sys.executable, 'packaging/components.py', 'nsis', files], check=True)
    shutil.copyfile(sys.argv[1], files/'lumalink.exe')
    shutil.copyfile('packaging/installer.nsi', stage/'installer.nsi')
    commands = [f'Delete "$INSTDIR\\{PureWindowsPath(p.relative_to(files))}"'
                for p in sorted(files.rglob('*')) if p.is_file()]
    (stage/'remove.nsh').write_text('\n'.join(commands)+'\n')
    sp.run(['makensis', ('/D' if sys.platform == 'win32' else '-D')+'VERSION='+version, 'installer.nsi'], cwd=stage, check=True)
    shutil.copyfile(stage/f'LumaLink-{version}-x64.exe', dest/f'LumaLink-{version}-x64.exe')
    shutil.copyfile(files/'COMPONENTS.tsv', dest/'COMPONENTS.tsv')
    shutil.copyfile(files/'ASSETS.tsv', dest/'ASSETS.tsv')
