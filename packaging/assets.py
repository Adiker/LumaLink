# SPDX-License-Identifier: GPL-3.0-only
"""Record content outside Cargo license expressions in the distribution."""
import csv
import hashlib
from pathlib import Path
import xml.etree.ElementTree as ET


def record_assets(channel, out, notices, include, dependencies):
    rows = []

    def record(path, scope, license_id):
        rows.append((path.as_posix(), scope, license_id,
                     hashlib.sha256(path.read_bytes()).hexdigest()))

    vendor = Path('vendor')
    inter = vendor/'i-slint-common-1.19.1/sharedfontique/Inter-VariableFont.ttf'
    record(inter, 'source', 'OFL-1.1')
    include(inter.with_suffix('.ttf.license'))
    if channel != 'nsis':
        theme = vendor/'sctk-adwaita-0.10.1/src'
        record(theme/'title/Cantarell-Regular.ttf', 'embedded', 'OFL-1.1')
        record(theme/'lib.rs', 'Wayland decoration', 'MIT AND MPL-2.0')
        for root in dependencies:
            if not root.name.startswith(('wayland-client-', 'wayland-protocols-')):
                continue
            for xml in sorted(root.rglob('*.xml')):
                text = ET.parse(xml).findtext('copyright', '').strip()
                if not text:
                    if xml.name != 'fullscreen-shell.xml':
                        raise ValueError(f'No notice in {xml}')
                    continue
                notices.write(f'\n===== {xml.as_posix()} =====\n{text}\n')
                record(xml, 'protocol input', 'see DEPENDENCIES.txt')
    if channel == 'appimage':
        for path in sorted(Path('packaging/notices/runtime').glob('*.txt')):
            include(path)
        # Upstream x86_64 build job 118293253809. See docs/licensing.md.
        for name, license_id in [('libfuse 3.15.0', 'LGPL-2.1-only'),
                                 ('squashfuse 0.5.2', 'BSD-2-Clause'),
                                 ('musl 1.2.5-r11', 'MIT'), ('mimalloc 2.1.7-r0', 'MIT'),
                                 ('libzstd 1.5.6-r2', 'BSD-3-Clause'), ('zlib 1.3.2-r1', 'Zlib')]:
            rows.append((name, 'type2-runtime link input', license_id, 'see type2-runtime'))
    with (out/'ASSETS.tsv').open('w', encoding='utf-8', newline='') as stream:
        writer = csv.writer(stream, delimiter='\t', lineterminator='\n')
        writer.writerow(('name', 'scope', 'license_or_notice', 'sha256_or_container'))
        writer.writerows(rows)
