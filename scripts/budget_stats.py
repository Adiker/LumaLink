# SPDX-License-Identifier: GPL-3.0-only
"""Validate the raw measurements and summarize individual runs, never pooled."""

import argparse
import csv
import gzip
import json
from math import ceil
from pathlib import Path
from statistics import median


def stats(values, limit):
    ordered = sorted(values)
    return dict(median=median(values), p95=ordered[ceil(.95*len(values))-1],
                maximum=ordered[-1], over=sum(x >= limit for x in values))


def summarize(name, run):
    case = run['case']
    n = run['count']
    rows = run['samples']
    result = dict(run=name, samples=max(0, len(rows)-1), observer_s=run['observer_cpu_s'])
    if run.get('failure') or run['exit']:
        return dict(result, outcome=run.get('failure', 'abnormal exit'))
    duration = 1800 if case == 'D' else 300
    if len(rows) != duration+1 or run['warmup'] < 60:
        raise ValueError(f'{name}: incomplete duration')
    if run['max_lag_s'] >= .05:
        raise ValueError(f'{name}: missed input interval')
    if any(abs(row[0]-i) >= .5 for i, row in enumerate(rows)):
        raise ValueError(f'{name}: missed sample')
    if any(b[1] < a[1] for a, b in zip(rows, rows[1:])):
        raise ValueError(f'{name}: non-monotonic CPU')
    before, after = run['before'], run['after']
    if (after['width'], after['height']) != (1200*run['scale'], 800*run['scale']):
        raise ValueError(f'{name}: invalid dimensions')
    if after['scans'] != 1 or after['devices'] != n:
        raise ValueError(f'{name}: unexpected scan result')
    if after['queue'] or after['requests'] or after['min'] != run['minimized']:
        raise ValueError(f'{name}: unexpected end state')
    if case in ('I', 'U'):
        if not (after['workers'] == n == after['attempts'] and after['ready'] == bool(n)):
            raise ValueError(f'{name}: incorrect session count')
        if before['workers'] != n or before['writes']:
            raise ValueError(f'{name}: unexpected warmup state')
        if case == 'U':
            points = run['checkpoints']
            if (not n or run['events'] != 2065
                    or set(map(int, points)) != set(range(45, 300, 60))
                    or any(not p['ready'] or p['workers'] != n for p in points.values())
                    or after['writes'] < 2000*n):
                raise ValueError(f'{name}: incomplete workload')
            if run['hardware'] and run.get('off', {}).get('writes') != after['writes']+1:
                raise ValueError(f'{name}: power off not confirmed by transport')
        if case == 'I' and after['writes']:
            raise ValueError(f'{name}: unexpected idle write')
    else:
        if not after['idle'] or after['tasks'] or after['workers']:
            raise ValueError(f'{name}: failed to drain')
        if case == 'D':
            expected = {t+i for t in range(0, 1800, 30) for i in (8, 13, 25)}
            if set(map(int, run['checkpoints'])) != expected or run['events'] != 300:
                raise ValueError(f'{name}: missing soak checkpoints')
            if after['attempts'] != 60*n or after['writes'] != 360*n:
                raise ValueError(f'{name}: incomplete soak')
            for t, point in run['checkpoints'].items():
                cycle, offset = divmod(int(t), 30)
                if point['writes'] != n*(cycle*6 + (3 if offset == 8 else 6)):
                    raise ValueError(f'{name}: incorrect scene progress at {t}')
                if offset == 25 and any(point[k] for k in ('workers','tasks','queue','requests')):
                    raise ValueError(f'{name}: outstanding work at {t}')
        elif run['events'] != 1 or after['attempts'] != n or after['writes'] != int(case == 'loss'):
            raise ValueError(f'{name}: error scenario mismatch')
    elapsed = rows[-1][0]-rows[0][0]
    cpu = 100*(rows[-1][1]-rows[0][1])/elapsed
    limit = 40 if case == 'I' else 60
    rss = stats([r[2] for r in rows[1:]], limit)
    ok = rss['p95'] < limit and (case != 'I' or cpu < .5)
    cpu_samples = [100*(b[1]-a[1])/(b[0]-a[0]) for a, b in zip(rows, rows[1:])]
    result.update({f'cpu_{key}': round(value, 6)
                   for key, value in stats(cpu_samples, .5).items()})
    result.update(aux_p95=stats([r[3] for r in rows[1:]], limit)['p95'],
                  outcome='pass' if ok else 'miss', **rss, peak=max(r[4] for r in rows),
                  cpu_pct=round(cpu, 6), elapsed_s=round(elapsed, 4),
                  attempts=after['attempts'], writes=after['writes'],
                  wakes=after['wakes']-before['wakes'], max_queue=after['max_queue'],
                  max_lag_ms=round(1000*run['max_lag_s'], 2))
    if case == 'D' and len(rows[0]) >= 7:
        result.update(rss_change_mib=round(median(r[2] for r in rows[-300:])-
                                           median(r[2] for r in rows[1:301]), 4),
                      fd_start=rows[0][5], fd_end=rows[-1][5],
                      tasks_end=after['tasks'], queue_end=after['queue'],
                      threads_start=rows[0][6], threads_end=rows[-1][6])
    return result


def report(source, output):
    with gzip.open(source, 'rt', encoding='utf-8') as stream:
        raw = json.load(stream)
    results = [summarize(k, v) for k,v in sorted(raw.items())]
    with output.open('w', newline='', encoding='utf-8') as stream:
        fields = dict.fromkeys(k for row in results for k in row)
        writer = csv.DictWriter(stream, fieldnames=list(fields), lineterminator='\n')
        writer.writeheader()
        writer.writerows(results)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('source', type=Path)
    parser.add_argument('output', type=Path)
    options = parser.parse_args()
    report(options.source, options.output)
