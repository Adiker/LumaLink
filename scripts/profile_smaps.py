# SPDX-License-Identifier: GPL-3.0-only
"""Profile LumaLink RSS/PSS breakdown from /proc/<pid>/smaps across DPI scales."""

import argparse
from collections import defaultdict
import os
from pathlib import Path
import subprocess
import tempfile
import time


def parse_smaps(pid: int):
    smaps_path = Path(f"/proc/{pid}/smaps")
    categories = defaultdict(lambda: [0, 0, 0])  # rss_kb, pss_kb, private_dirty_kb
    libs = defaultdict(int)
    current_name = "[anon]"
    current_perms = ""
    for line in smaps_path.read_text(encoding="utf-8", errors="replace").splitlines():
        if "-" in line.split()[0] and len(line.split()) >= 5:
            parts = line.split(None, 5)
            current_perms = parts[1]
            current_name = parts[5].strip() if len(parts) > 5 else "[anon]"
            continue
        if line.startswith(("Rss:", "Pss:", "Private_Dirty:")):
            key, val, _ = line.split()
            kb = int(val)
            if kb == 0:
                continue
            cat = classify(current_name, current_perms)
            idx = 0 if key == "Rss:" else (1 if key == "Pss:" else 2)
            categories[cat][idx] += kb
            if idx == 0 and ".so" in current_name:
                libs[Path(current_name).name] += kb
    return categories, libs


def classify(name: str, perms: str) -> str:
    lower = name.lower()
    if any(k in lower for k in ("wl_shm", "memfd", "sysv", "/dev/shm", "shm", "xshm", "softbuffer")):
        return "framebuffer / shm"
    if name.endswith("lumalink") or "/lumalink" in name:
        return "binary (lumalink)"
    if name == "[heap]":
        return "heap ([heap])"
    if name == "[stack]" or name.startswith("[stack:"):
        return "thread stacks"
    if any(k in lower for k in (".ttf", ".otf", ".ttc", "fontconfig", "/fonts/", "cache-7", "cache-8", "cache-9")):
        return "fonts & fontconfig"
    if ".so" in name:
        return "shared libraries (.so)"
    if name in ("[anon]", "") or name.startswith("[anon:"):
        return "anonymous rw (heap/buffers)" if "w" in perms else "anonymous ro"
    return "other"


def read_summary(pid: int):
    proc = Path(f"/proc/{pid}")
    rollup = {}
    for line in (proc / "smaps_rollup").read_text().splitlines():
        if line.startswith(("Rss:", "Pss:", "Private_Dirty:", "Private_Clean:", "Shared_Clean:", "Shared_Dirty:")):
            k, v, _ = line.split()
            rollup[k.rstrip(":")] = int(v)
    status = {}
    for line in (proc / "status").read_text().splitlines():
        if line.startswith(("VmHWM:", "Threads:")):
            parts = line.split()
            status[parts[0].rstrip(":")] = int(parts[1])
    threads = []
    for t in sorted((proc / "task").iterdir(), key=lambda p: int(p.name)):
        try:
            threads.append((t / "comm").read_text().strip())
        except OSError:
            pass
    return rollup, status, threads


def profile_once(binary: Path, scale: float, wait_s: float, probe: bool, display_mode: str):
    with tempfile.TemporaryDirectory(prefix="lumalink-smaps-") as tmp:
        env = dict(os.environ)
        env["SLINT_SCALE_FACTOR"] = str(scale)
        env["XDG_CONFIG_HOME"] = tmp
        env["DBUS_SYSTEM_BUS_ADDRESS"] = "unix:path=/nonexistent"
        if display_mode == "x11":
            env.pop("WAYLAND_DISPLAY", None)
        elif display_mode == "wayland":
            env.pop("DISPLAY", None)
        cmd = [str(binary)] + (["--probe"] if probe else [])
        proc = subprocess.Popen(cmd, env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        try:
            time.sleep(wait_s)
            if proc.poll() is not None:
                err = proc.stderr.read()
                raise RuntimeError(f"Process exited early ({proc.returncode}): {err}")
            rollup, status, threads = read_summary(proc.pid)
            categories, libs = parse_smaps(proc.pid)
        finally:
            if proc.poll() is None:
                proc.terminate()
                try:
                    proc.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    proc.kill()
        print(f"\n=== {binary.name} | {display_mode} | scale={scale} ({'probe' if probe else 'full'}) ===")
        print(
            f"RSS={rollup.get('Rss',0)/1024:.2f} MiB | PSS={rollup.get('Pss',0)/1024:.2f} MiB | "
            f"VmHWM={status.get('VmHWM',0)/1024:.2f} MiB | PrivDirty={rollup.get('Private_Dirty',0)/1024:.2f} MiB | "
            f"Threads={status.get('Threads',0)} {threads}"
        )
        for cat, (rss, pss, pd) in sorted(categories.items(), key=lambda kv: -kv[1][0]):
            print(f"  {cat:<28} RSS={rss/1024:6.2f} MiB  PSS={pss/1024:6.2f} MiB  PrivDirty={pd/1024:6.2f} MiB")
        top_libs = sorted(libs.items(), key=lambda kv: -kv[1])[:6]
        if top_libs:
            formatted = ", ".join(f"{name}={kb/1024:.2f}M" for name, kb in top_libs)
            print(f"  top .so: {formatted}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--scale", type=float, action="append", dest="scales")
    parser.add_argument("--wait", type=float, default=3.0)
    parser.add_argument("--probe", action="store_true")
    parser.add_argument("--display", choices=["x11", "wayland", "auto"], default="x11")
    args = parser.parse_args()
    scales = args.scales or [1.0, 1.5, 2.0]
    for scale in scales:
        profile_once(args.binary.resolve(strict=True), scale, args.wait, args.probe, args.display)


if __name__ == "__main__":
    main()
