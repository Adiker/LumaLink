# SPDX-License-Identifier: GPL-3.0-only
"""Measure a LumaLink window on Linux or Windows from outside the application."""

import argparse
import csv
import os
from pathlib import Path
from queue import Queue, Empty
from threading import Thread
import subprocess
import time

if os.name == "nt":
    import ctypes as ct
    from ctypes import wintypes

    class MemoryCounters(ct.Structure):
        # PROCESS_MEMORY_COUNTERS_EX from psapi.h
        _fields_ = [("cb", wintypes.DWORD), ("faults", wintypes.DWORD)] + [
            (field, ct.c_size_t) for field in (
                "peak", "working_set", "paged_peak", "paged", "nonpaged_peak",
                "nonpaged", "pagefile", "pagefile_peak", "private"
            )
        ]

    MEMORY_COLUMNS = "working_set_mib private_usage_mib peak_mib"
else:
    TICKS = os.sysconf("SC_CLK_TCK")
    MEMORY_COLUMNS = "rss_mib pss_mib peak_mib"


def windows_sample(child):
    # Popen owns this handle until the child is reaped.
    handle = wintypes.HANDLE(int(child._handle))
    counters = MemoryCounters()
    counters.cb = ct.sizeof(counters)
    if not ct.windll.psapi.GetProcessMemoryInfo(handle, ct.byref(counters), counters.cb):
        raise ct.WinError()
    created, ended, kernel, user = (ct.c_uint64() for _ in range(4))
    if not ct.windll.kernel32.GetProcessTimes(
        handle, ct.byref(created), ct.byref(ended), ct.byref(kernel), ct.byref(user)
    ):
        raise ct.WinError()
    return (user.value + kernel.value) / 10_000_000, (
        counters.working_set / 2**20, counters.private / 2**20, counters.peak / 2**20
    )


def sample(child):
    if child.poll() is not None:
        raise RuntimeError(f"Window closed during sampling (exit {child.returncode})")
    if os.name == "nt":
        return windows_sample(child)
    proc = Path("/proc") / str(child.pid)
    stat = (proc / "stat").read_text().rsplit(")", 1)[1].split()
    memory = {}
    for name in ("smaps_rollup", "status"):
        for line in (proc / name).read_text().splitlines():
            if line.startswith(("Rss:", "Pss:", "VmHWM:")):
                key, value, _ = line.split()
                memory[key] = int(value) / 1024
    return (int(stat[11]) + int(stat[12])) / TICKS, (memory["Rss:"], memory["Pss:"], memory["VmHWM:"])


def measure(args, writer, run):
    env = dict(os.environ, SLINT_SCALE_FACTOR=str(args.scale))
    with subprocess.Popen([args.binary, "--probe"], env=env, stdout=subprocess.PIPE,
                          text=True) as child:
        try:
            ready = Queue()
            Thread(target=lambda: ready.put(child.stdout.readline()), daemon=True).start()
            try:
                line = ready.get(timeout=15).strip()
            except Empty as error:
                raise TimeoutError("No window size reported") from error
            if child.poll() is not None or not line:
                raise RuntimeError("Window creation failed")
            renderer, width, height, scale = line.split()
            if (int(width), int(height), float(scale)) != (
                1200 * args.scale, 800 * args.scale, args.scale
            ):
                raise ValueError(f"Unexpected window dimensions: {line}")
            time.sleep(args.warmup)
            start = previous = time.monotonic()
            last_cpu, _ = sample(child)
            for i in range(1, args.seconds + 1):
                time.sleep(max(0, start + i - time.monotonic()))
                now = time.monotonic()
                cpu, mem = sample(child)
                writer.writerow([run, renderer, scale, width, height, i,
                                 round(now - previous, 6), round(cpu - last_cpu, 6),
                                 *mem])
                previous, last_cpu = now, cpu
        finally:
            if child.poll() is None:
                child.terminate()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--scale", type=float, choices=[1, 1.25, 1.5, 2], default=1)
    parser.add_argument("--warmup", type=int, default=60)
    parser.add_argument("--seconds", type=int, default=300)
    parser.add_argument("--runs", type=int, default=5)
    args = parser.parse_args()
    if args.warmup < 0 or min(args.seconds, args.runs) < 1:
        parser.error("Use positive durations and run counts, with non-negative warmup")
    args.binary = args.binary.resolve(strict=True)
    with args.output.open("x", newline="", buffering=1) as output:
        writer = csv.writer(output)
        writer.writerow(("run renderer scale width height sample elapsed_s cpu_s " + MEMORY_COLUMNS).split())
        for run in range(1, args.runs + 1):
            measure(args, writer, run)
            print(f"{args.output} run {run} observer CPU {time.process_time():.3f}s", flush=True)


if __name__ == "__main__":
    main()
