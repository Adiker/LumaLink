# SPDX-License-Identifier: GPL-3.0-only
"""Regression tests for the stage 16 workload and acceptance checks."""
import gzip
import json
from pathlib import Path
import unittest

from budget import workload
from budget_stats import stats, summarize


REPORTS = Path(__file__).resolve().parents[1] / 'docs' / 'budgets'


class ArchiveTests(unittest.TestCase):
    def test_startup_series(self):
        for file in ('warm.json', 'markers.json'):
            series = json.loads((REPORTS / file).read_text())
            self.assertCountEqual([s['mode'] for s in series], ['fresh', 'known', 'no-bus'])
            for item in series:
                rows = item['samples']
                self.assertEqual(len(rows), 30)
                self.assertEqual(item['failures'], 0)
                for key in ('map_ms', 'main_ms', 'interactive_ms'):
                    self.assertEqual(item[key], stats([r[key] for r in rows], 1000))
                for row in rows:
                    self.assertNotIn('failure', row)
                    self.assertTrue(0 < row['map_ms'] <= row['main_ms'] <= row['interactive_ms'])
                    if file == 'markers.json':
                        m = row['markers']
                        self.assertTrue(0 < m['backend_us'] <= m['show_us'] <= m['loop_us'])

    def test_excluded_attempts(self):
        reasons = json.loads((REPORTS / 'exclusions.json').read_text())
        with gzip.open(REPORTS / 'excluded.json.gz', 'rt') as stream:
            rejected = json.load(stream)
        self.assertEqual(set(rejected), {k for k, v in reasons.items() if v != 'empty output'})
        for name, run in rejected.items():
            try:
                reason = summarize(name, run)['outcome']
            except ValueError as exc:
                reason = str(exc)
            self.assertNotIn(reason, ('pass', 'miss'))
            self.assertEqual(reasons[name], reason)


class BudgetTests(unittest.TestCase):
    def idle(self):
        state = dict(width=1200, height=800, scans=1, attempts=0, devices=0,
                     ready=False, workers=0, writes=0, queue=0, requests=0,
                     min=False, wakes=0, max_queue=0)
        return dict(case='I', count=0, scale=1, warmup=60, minimized=False,
                    observer_cpu_s=0, exit=0, before=state.copy(), after=state,
                    max_lag_s=0, samples=[[i, 0, 39, 20, 45] for i in range(301)])

    def test_rank_and_strict_thresholds(self):
        self.assertEqual(stats(range(1, 21), 19)['p95'], 19)
        r = self.idle()
        for row in r['samples'][-15:]:
            row[2] = 40
        self.assertEqual(summarize('idle', r)['outcome'], 'pass')
        r['samples'][-16][2] = 40
        self.assertEqual(summarize('idle', r)['outcome'], 'miss')
        r = self.idle()
        r['samples'][-1][1] = 1.5
        self.assertEqual(summarize('idle', r)['outcome'], 'miss')

    def test_reject_incomplete_or_late_data(self):
        for index, value in ((0, 3.5), (1, -1)):
            r = self.idle()
            r['samples'][3][index] = value
            with self.assertRaises(ValueError):
                summarize('bad', r)
        r = self.idle()
        r['samples'].pop()
        with self.assertRaises(ValueError):
            summarize('short', r)

    def test_reject_stale_session_and_idle_writes(self):
        for key in ('workers', 'queue', 'writes', 'requests', 'attempts'):
            r = self.idle()
            r['after'][key] = 1
            with self.assertRaises(ValueError):
                summarize('idle', r)

    def test_workload(self):
        events = list(workload('U', 1))
        self.assertEqual(len(events), 2065)
        for t in range(0, 300, 60):
            cycle = [(s, c.split()[0]) for s, c in events if t <= s < t+60]
            self.assertEqual(cycle[:400], [(t+i/20, 'rgb' if i < 200 else 'light')
                                            for i in range(400)])
            self.assertEqual(cycle[400:], [(t+20+i, 'effect') for i in range(10)]
                             + [(t+30, 'scene'), (t+35, 'scene'), (t+40, 'home')])
        self.assertEqual(len(list(workload('D', 1))), 300)
        self.assertFalse(list(workload('I', 8)))


if __name__ == '__main__':
    unittest.main()
