# SPDX-License-Identifier: GPL-3.0-only
"""Inspect a trusted Packages run on Linux. No publication or installation."""
import argparse
import hashlib
from pathlib import Path
import re
import subprocess as sp
import sys
import tempfile
import tomllib


def check(ok, message):
    if not ok:
        raise ValueError(message)


def digest(path):
    with path.open('rb') as f:
        return hashlib.file_digest(f, 'sha256').hexdigest()


def manifest(folder):
    lines = (folder/'SHA256SUMS').read_text().splitlines()
    files = {f.name for f in folder.iterdir()} - {'SHA256SUMS'}
    for line in lines:
        match = re.fullmatch(r'([a-f0-9]{64}) [ *]([^/]+)', line)
        check(match and match[2] in files, f'Invalid or duplicate entry {line}')
        files.remove(match[2])
        check(digest(folder/match[2]) == match[1], f'Checksum mismatch {line}')
    check(not files, f'Unlisted files {files}')


def sections(path):
    # Windows and POSIX Path objects have different sort orders.
    return sorted(path.read_bytes().split(b'\n===== '))


def runtime_sources(inputs):
    # Each fetch has one pinned digest and one or more mirror URLs.
    entries = re.findall(r'^fetch ([\w.-]+\.tar\.\w+) ([a-f0-9]{64}) \\$', inputs, re.M)
    check(len(entries) == len(set(name for name, _ in entries)) == 7,
          'Incomplete or duplicate runtime source declarations')
    return entries


def verify(root, revision, work):
    for channel in ['source', 'aur', 'appimage', 'deb', 'nsis']:
        manifest(root/channel)
    archive, = (root/'source').glob('lumalink-*.tar.gz')
    sp.run(['tar', 'xzf', archive], cwd=work, check=True)
    src = work/archive.name.removesuffix('.tar.gz')
    version = tomllib.loads((src/'Cargo.toml').read_text())['package']['version']
    check(src.name == f'lumalink-{version}', 'Version mismatch')
    check((src/'REVISION').read_text().strip() == revision, 'Wrong revision')
    check(digest(src/'CHANGELOG.md') == digest(root/'source/CHANGELOG.md'), 'Wrong notes')
    sp.run(['cargo', 'metadata', '--format-version=1', '--frozen'], cwd=src,
           check=True, stdout=sp.DEVNULL)
    inputs = (src/'packaging/runtime-sources.sh').read_text()
    sources = runtime_sources(inputs)
    for name, checksum in sources:
        check(digest(root/'appimage'/name) == checksum, name)
    for recipe in ['PKGBUILD', '.SRCINFO']:
        text = (root/'aur'/recipe).read_text()
        check(archive.name in text and digest(archive) in text, recipe)
    for channel in ['aur', 'appimage', 'deb', 'nsis']:
        folder = root/channel
        dest = work/channel
        dest.mkdir()
        if channel == 'nsis':
            cmd = ['7z', 'x', folder/f'LumaLink-{version}-x64.exe']
        elif channel == 'deb':
            cmd = ['dpkg-deb', '-x', folder/f'lumalink_{version}_amd64.deb', '.']
        elif channel == 'aur':
            cmd = ['tar', '--zstd', '-xf', folder/f'lumalink-{version}-1-x86_64.pkg.tar.zst']
        else:
            image = folder/f'LumaLink-{version}-x86_64.AppImage'
            offset = int(sp.check_output([image, '--appimage-offset']))
            with image.open('rb') as f:
                # appimagetool stamps the 16-byte .digest_md5 field of this
                # pinned runtime. Compare the original input separately from the image.
                prefix = bytearray(f.read(offset))
                check(len(prefix) == 944632, 'Unexpected runtime size')
                prefix[0xe3900:0xe3910] = bytes(16)
                runtime = hashlib.sha256(prefix).hexdigest()
            check(runtime in (folder/'COMPONENTS.tsv').read_text(), 'Unexpected runtime')
            cmd = [image, '--appimage-extract']
        sp.run(cmd, check=True, cwd=dest, stdout=sp.DEVNULL)
        if channel == 'appimage':
            dest = dest/'squashfs-root'
        info = dest if channel == 'nsis' else dest/'usr/share/licenses/lumalink'
        exe = dest/'lumalink.exe' if channel == 'nsis' else dest/'usr/bin/lumalink'
        binary = exe.read_bytes()
        check(revision.encode() in binary, f'Wrong binary revision in {channel}')
        for font, embedded in [('Cantarell-Regular.ttf', channel != 'nsis'),
                               ('Inter-VariableFont.ttf', False)]:
            file, = (src/'vendor').rglob(font)
            check((file.read_bytes() in binary) == embedded, f'{channel} {font}')
        expected = work/f'expected-{channel}'
        sp.run([sys.executable, 'packaging/components.py', channel, expected], cwd=src, check=True)
        for file in expected.rglob('*'):
            if file.is_file():
                actual = info/file.relative_to(expected)
                compare = sections if file.name == 'DEPENDENCIES.txt' else digest
                check(compare(actual) == compare(file), f'{channel} {actual}')
        for table in ['COMPONENTS.tsv', 'ASSETS.tsv']:
            check(digest(folder/table) == digest(info/table), f'{channel} {table}')
        print(channel, digest(exe), 'OK')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('artifacts', type=Path)
    parser.add_argument('revision')
    args = parser.parse_args()
    check(re.fullmatch('[a-f0-9]{40}', args.revision), 'Expected full Git commit')
    with tempfile.TemporaryDirectory() as work:
        verify(args.artifacts.resolve(), args.revision, Path(work))
