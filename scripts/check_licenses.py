# SPDX-License-Identifier: GPL-3.0-only
"""Compare active Cargo packages with the approved software-renderer audit."""

import argparse
import csv
import difflib
from pathlib import Path
import subprocess
import sys

TARGETS = {
    "x86_64-unknown-linux-gnu": "linux",
    "x86_64-pc-windows-msvc": "windows",
}


def packages(target, edges):
    tree = subprocess.check_output(
        ["cargo", "tree", "--locked", "--target", target, "--edges", edges,
         "--prefix", "none", "--format", "{p}|{l}"],
        encoding="utf-8",
    )
    result = {}
    for line in tree.splitlines()[1:]:  # Skip the local package.
        package, license_id = line.removesuffix(" (*)").split("|")
        name, version, *_ = package.split()
        result[name, version.removeprefix("v")] = license_id
    return result


def main():
    version = subprocess.check_output(["rustc", "-vV"], text=True)
    host = next(line.split()[1] for line in version.splitlines() if line.startswith("host:"))
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target", choices=TARGETS, default=host)
    target = parser.parse_args().target
    if target not in TARGETS:
        parser.error("Pass --target for a supported Linux or Windows target.")
    platform = TARGETS[target]
    if host != target:
        if TARGETS.get(host) != "linux" or platform != "windows":
            parser.error("Only Linux to Windows cross-compilation has an audit baseline.")
        platform = "windows-cross"
    with Path("docs/license-baseline.tsv").open(encoding="utf-8") as source:
        expected = sorted(
            f"{row['package']}\t{row['version']}\t{row[platform]}\t{row['license']}"
            for row in csv.DictReader(source, delimiter="\t") if row[platform] != "-"
        )

    all_deps = packages(target, "normal,build")
    normal = packages(target, "normal,no-proc-macro")
    actual = sorted(
        f"{name}\t{version}\t{'R' if (name, version) in normal else 'B'}\t{license_id}"
        for (name, version), license_id in all_deps.items()
    )
    report = Path("target/reports") / platform
    report.mkdir(parents=True, exist_ok=True)
    (report / "licenses.tsv").write_text(
        "package\tversion\trole\tlicense\n" + "\n".join(actual) + "\n", encoding="utf-8"
    )
    print(f"{target}: {len(actual)} packages, {len(normal)} normal without proc macros")
    if actual != expected:
        print("\n".join(difflib.unified_diff(expected, actual, "audit", target, lineterm="")))
        sys.exit("Review all differences and document their disposition in docs/licensing.md.")


if __name__ == "__main__":
    main()
