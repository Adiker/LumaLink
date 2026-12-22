# SPDX-License-Identifier: GPL-3.0-only
"""Group five fresh processes per series. Keep exploratory runs separate."""

from collections import defaultdict
import csv
from pathlib import Path
from statistics import median
import sys


def groups(rows):
    grouped = defaultdict(list)
    for row in rows:
        name = row['run']
        if name.startswith('new-'):
            _, variant, server, scale, job, _ = name.split('-')
            if variant.startswith('min'):
                variant = 'min'
        elif name.startswith('retry'):
            variant, server, scale, job = 'OA21', 'x11', '1', name.split('-')[1]+'1'
        else:
            continue
        grouped[variant, server, scale, job].append(row)
    for key, series in sorted(grouped.items()):
        rss = [float(r['p95']) for r in series]
        yield dict(zip(('variant', 'server', 'scale', 'job'), key),
                   runs=len(series), misses=sum(r['outcome'] == 'miss' for r in series),
                   p95_min=min(rss), p95_median=median(rss), p95_max=max(rss),
                   peak=max(float(r['peak']) for r in series),
                   cpu_max=max(float(r['cpu_pct']) for r in series),
                   writes=sum(int(r['writes']) for r in series),
                   attempts=sum(int(r['attempts']) for r in series),
                   wakes_min=min(int(r['wakes']) for r in series),
                   wakes_max=max(int(r['wakes']) for r in series))


def missing(results):
    expected = {(variant, server, scale, job)
                for server in ('wl', 'x11') for scale in ('1', '1.5', '2')
                for variant, cases in (
                    ('bench', 'I0 I1 I2 I4 I8 U1 U2 U4 U8 empty0 adapter0 portal0 loss1 timeout1 D1'),
                    ('min', 'I0'))
                for job in cases.split()}
    expected.update({('OA21', 'x11', '1', job) for job in ('I1', 'U1')})
    expected.add(('size', 'x11', '2', 'I0'))
    expected.update({('size', 'wl', scale, 'I0') for scale in ('1.5', '2')})
    return sorted(expected - {(r['variant'], r['server'], r['scale'], r['job'])
                              for r in results if r['runs'] == 5})


if __name__ == '__main__':
    folder = Path(sys.argv[1])
    with (folder / 'runs.csv').open() as stream:
        results = list(groups(csv.DictReader(stream)))
    with (folder / 'summary.csv').open('w', newline='') as stream:
        writer = csv.DictWriter(stream, fieldnames=list(results[0]), lineterminator='\n')
        writer.writeheader()
        writer.writerows(results)
    pending = missing(results)
    if pending:
        sys.exit(f'{len(pending)} incomplete series: {pending}')
