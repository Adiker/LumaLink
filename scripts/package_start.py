# SPDX-License-Identifier: GPL-3.0-only
"""Validate warm-start evidence from budget_start.py and the NSIS test."""
import argparse
import json
import math
from pathlib import Path
import statistics


def report(platform, mode, values, field):
    if len(values) != 30 or not all(type(v) in (float, int) and math.isfinite(v)
                                    and 0 < v <= 11000 for v in values):
        raise ValueError(f'Invalid {platform} {mode} samples')
    print(f'{platform},{mode},{field},{statistics.median(values):.3f},'
          f'{sorted(values)[28]:.3f},{max(values):.3f}')


def main(root):
    print('channel,mode,metric,median,p95,max')
    for platform in ('aur', 'deb', 'appimage'):
        data = json.loads((root/f'{platform}.json').read_text())
        if [row['mode'] for row in data] != ['fresh', 'known', 'no-bus']:
            raise ValueError('Missing Linux scenario')
        for row in data:
            if row['main'] == row['settings'] or any(
                    'failure' in s or not 0 < s['map_ms'] <= s['main_ms'] <= s['interactive_ms']
                    for s in row['samples']):
                raise ValueError('Failed interaction')
            for field in ('main_ms', 'interactive_ms'):
                report(platform, row['mode'], [s[field] for s in row['samples']], field)
    data = json.loads((root/'startup.json').read_text())
    if len(data) != 60:
        raise ValueError('Incomplete Windows samples')
    for mode in ('fresh', 'known'):
        runs = [r for r in data if r['mode'] == mode]
        if [r['run'] for r in runs] != list(range(1, 31)):
            raise ValueError('Invalid Windows run sequence')
        report('nsis', mode, [r['responsive_ms'] for r in runs], 'responsive_ms')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('directory', type=Path)
    main(parser.parse_args().directory)
