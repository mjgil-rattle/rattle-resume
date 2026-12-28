#!/usr/bin/env python3
"""Measure native build, test, checker, and CLI timings for this checkout.

Requires a built checkout (target/release/rattle-resume), Poppler, and a
runnable prebuilt/checker path. Intended for a native host (no qemu).

This is the older standalone timing helper. For the same-host Rattle-vs-Typst
comparison with separate layout, PDF, and bundle stages, see bench_ci.py.
"""

import json
import os
import platform
import re
import resource
import shutil
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BIN = ROOT / "target/release/rattle-resume"
CHECKER = ROOT / "prebuilt/resume_rattle_check-linux-x86_64"


def run_timed(cmd, cwd=ROOT):
    t0 = time.perf_counter()
    proc = subprocess.run(
        ["/usr/bin/time", "-v", *cmd],
        cwd=cwd,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
    )
    wall = time.perf_counter() - t0
    text = proc.stderr

    def field(name):
        m = re.search(rf"^\s*{re.escape(name)}:\s*(.+)$", text, re.M)
        return m.group(1).strip() if m else None

    return {
        "cmd": [str(c) for c in cmd],
        "rc": proc.returncode,
        "wall_s": round(wall, 3),
        "user_s": float(field("User time (seconds)") or "nan"),
        "sys_s": float(field("System time (seconds)") or "nan"),
        "max_rss_kb": int(field("Maximum resident set size (kbytes)") or 0),
        "stdout_tail": proc.stdout[-400:],
    }


def measure_loop(cmd, runs, cwd=ROOT):
    walls = []
    cpus = []
    rc = 0
    for _ in range(runs):
        before = resource.getrusage(resource.RUSAGE_CHILDREN)
        t0 = time.perf_counter()
        proc = subprocess.run(
            cmd, cwd=cwd, text=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE
        )
        walls.append(time.perf_counter() - t0)
        after = resource.getrusage(resource.RUSAGE_CHILDREN)
        cpus.append((after.ru_utime - before.ru_utime) + (after.ru_stime - before.ru_stime))
        rc = proc.returncode

    def summary(values):
        return {
            "min": round(min(values), 6),
            "median": round(statistics.median(values), 6),
            "max": round(max(values), 6),
        }

    return {
        "cmd": [str(c) for c in cmd],
        "runs": runs,
        "rc": rc,
        "wall_ms": {k: round(v * 1000, 3) for k, v in summary(walls).items()},
        "cpu_ms": {k: round(v * 1000, 3) for k, v in summary(cpus).items()},
    }


def main():
    if not BIN.is_file():
        sys.exit(f"missing {BIN}; run cargo build --release --locked first")
    if not CHECKER.is_file():
        sys.exit(f"missing {CHECKER}")
    temp = Path(tempfile.mkdtemp(prefix="rattle-resume-bench-"))
    try:
        results = {
            "machine": platform.machine(),
            "rustc": subprocess.run(["rustc", "--version"], text=True, capture_output=True).stdout.strip(),
            "cargo": subprocess.run(["cargo", "--version"], text=True, capture_output=True).stdout.strip(),
        }
        if "--build" in sys.argv:
            results["cargo_build_release"] = run_timed(
                ["cargo", "build", "--release", "--locked"]
            )
        if "--tests" in sys.argv:
            results["cargo_test_release"] = run_timed(
                ["cargo", "test", "--release", "--locked"]
            )
        for name in ["resume", "cv"]:
            rr1 = temp / f"{name}.rr1"
            results[f"export_rattle_{name}"] = run_timed(
                [BIN, "export-rattle", "--input", f"examples/{name}.json", "--out", rr1]
            )
            results[f"export_pdf_{name}"] = run_timed(
                [BIN, "export-pdf", "--input", f"examples/{name}.json", "--out", temp / f"{name}.pdf"]
            )
            results[f"checker_{name}"] = measure_loop([CHECKER, rr1], 20)
            results[f"checker_{name}_time_v"] = run_timed([CHECKER, rr1])
            results[f"check_{name}"] = measure_loop(
                [BIN, "check", "--input", rr1, "--rattle-checker", CHECKER], 10
            )
            bundle = temp / f"bundle-{name}"
            results[f"export_bundle_{name}"] = run_timed(
                [
                    BIN,
                    "export",
                    "--input",
                    f"examples/{name}.json",
                    "--out",
                    bundle,
                    "--rattle-checker",
                    CHECKER,
                ]
            )
            results[f"verify_bundle_{name}"] = run_timed(
                [BIN, "verify", bundle, "--rattle-checker", CHECKER]
            )
        print(json.dumps(results, indent=1))
    finally:
        shutil.rmtree(temp, ignore_errors=True)


if __name__ == "__main__":
    main()
