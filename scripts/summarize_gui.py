# SPDX-License-Identifier: GPL-3.0-only
"""Validate and summarize complete five-minute idle runs, one row per process."""

import argparse
import csv
from itertools import groupby
from math import ceil
from pathlib import Path
import sys


def summarize(path):
    with path.open(newline="") as source:
        reader = csv.DictReader(source)
        resident = "rss_mib" if "rss_mib" in reader.fieldnames else "working_set_mib"
        runs = [(int(k), list(g)) for k, g in groupby(reader, lambda r: r["run"])]
    if [n for n, _ in runs] != list(range(1, 6)):
        raise ValueError(f"{path}: expected five runs")
    for run, rows in runs:
        if [int(r["sample"]) for r in rows] != list(range(1, 301)):
            raise ValueError(f"{path}: incomplete run {run}")
        elapsed = sum(float(r["elapsed_s"]) for r in rows)
        cpu = sum(float(r["cpu_s"]) for r in rows)
        values = sorted(float(r[resident]) for r in rows)
        p95 = values[ceil(0.95 * len(values)) - 1]
        peak = max(float(r["peak_mib"]) for r in rows)
        yield (path.stem, run, resident, round(p95, 4), round(peak, 4),
               round(100 * cpu / elapsed, 5), round(elapsed, 3))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("files", type=Path, nargs="+")
    args = parser.parse_args()
    output = csv.writer(sys.stdout, lineterminator="\n")
    output.writerow("series run metric p95_mib peak_mib cpu_percent elapsed_s".split())
    for path in args.files:
        output.writerows(summarize(path))
