# SPDX-License-Identifier: GPL-3.0-only
"""Collect finished Linux runs and preserve invalid and failed attempts separately."""
import argparse
import gzip
import json
from pathlib import Path

from budget_stats import report, summarize, stats


def archive(source, destination):
    destination.mkdir(parents=True, exist_ok=True)
    valid, excluded, reasons = {}, {}, {}
    for path in sorted((source / 'raw').glob('*.json')):
        name = path.stem
        if 'smoke' in name:
            continue
        if not path.stat().st_size:
            reasons[name] = 'empty output'
            continue
        run = json.loads(path.read_text())
        # Only export numeric counters. UI messages can contain system details.
        for point in [*run.values(), *run['checkpoints'].values()]:
            if isinstance(point, dict):
                point.pop('status', None)
        try:
            result = summarize(name, run)
            if result['outcome'] in ('pass', 'miss'):
                valid[name] = run
                continue
            reasons[name] = result['outcome']
        except ValueError as exc:
            reasons[name] = str(exc)
        excluded[name] = run
    for name, payload in [('samples', valid), ('excluded', excluded)]:
        raw = json.dumps(payload, sort_keys=True, separators=(',', ':')).encode()
        (destination / f'{name}.json.gz').write_bytes(gzip.compress(raw, mtime=0))
    (destination / 'exclusions.json').write_text(json.dumps(reasons, indent=2)+'\n')
    report(destination / 'samples.json.gz', destination / 'runs.csv')
    for file in ('warm.json', 'markers.json'):
        starts(source / file, destination / file)


def starts(path, output):
    warm = json.loads(path.read_text())
    for series in warm:
        rows = series['samples']
        series['failures'] = sum('failure' in row for row in rows)
        for key in ('map_ms', 'main_ms', 'interactive_ms'):
            values = [row[key] for row in rows if key in row]
            series[key] = stats(values, 1000) if values else None
    output.write_text(json.dumps(warm, indent=2)+'\n')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('source', type=Path)
    parser.add_argument('destination', type=Path)
    options = parser.parse_args()
    archive(options.source, options.destination)
