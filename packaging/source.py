# SPDX-License-Identifier: GPL-3.0-only
"""Capture one clean Git revision and its locked crates for offline builds."""
import hashlib
import os
from pathlib import Path
import shutil
import subprocess as sp
import tempfile
import tomllib


def git(*args):
    return sp.check_output(['git', *args], text=True).strip()


def main():
    if git('status', '--porcelain'):
        raise SystemExit('A clean source tree is required')
    version = tomllib.loads(Path('Cargo.toml').read_text())['package']['version']
    if os.getenv('GITHUB_REF_TYPE') == 'tag' and os.environ['GITHUB_REF_NAME'] != 'v'+version:
        raise SystemExit('Tag and Cargo.toml disagree')
    dest = Path('target/source').resolve()
    dest.mkdir(parents=True, exist_ok=True)
    name = 'lumalink-'+version
    archive = dest / (name+'.tar.gz')
    rev = git('rev-parse', 'HEAD')
    with tempfile.TemporaryDirectory(dir=dest) as folder:
        root = Path(folder)/name
        root.mkdir()
        for filename in sp.check_output(['git','ls-files','-z']).split(b'\0')[:-1]:
            path = Path(os.fsdecode(filename))
            (root/path).parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(path, root/path)
        (root/'REVISION').write_text(rev+'\n')
        (root/'.cargo').mkdir(exist_ok=True)
        with (root/'.cargo/config.toml').open('w') as stream:
            sp.run(['cargo','vendor','--locked','--versioned-dirs','vendor'],
                   cwd=root, stdout=stream, check=True)
        sp.run(['cargo','metadata','--frozen','--format-version=1'], cwd=root,
               stdout=sp.DEVNULL, check=True)
        sp.run(['tar','--sort=name','--owner=0','--group=0','--numeric-owner',
                '--mtime=@'+git('show','-s','--format=%ct',rev),'-czf',archive,name],
               cwd=folder, check=True)
    with archive.open('rb') as stream:
        checksum = hashlib.file_digest(stream, 'sha256').hexdigest()
    (dest/'SHA256SUMS').write_text(f'{checksum}  {archive.name}\n'+hashlib.sha256(Path('CHANGELOG.md').read_bytes()).hexdigest()+'  CHANGELOG.md\n')
    shutil.copyfile('CHANGELOG.md', dest/'CHANGELOG.md')
    print(rev, archive.name, checksum)


if __name__ == '__main__':
    main()
