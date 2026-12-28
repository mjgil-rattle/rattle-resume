#!/usr/bin/env python3
"""Summarize GNU time -v outputs from the Lean/Z3 GitHub Actions benchmark."""

from __future__ import annotations

import json
import re
import statistics
import sys
from pathlib import Path


def parse_seconds(raw: str) -> float:
    raw = raw.strip()
    if ":" not in raw:
        return float(raw)
    parts = raw.split(":")
    if len(parts) == 2:
        minutes, seconds = parts
        return int(minutes) * 60 + float(seconds)
    if len(parts) == 3:
        hours, minutes, seconds = parts
        return int(hours) * 3600 + int(minutes) * 60 + float(seconds)
    raise ValueError(raw)


def parse_time_file(path: Path) -> dict[str, float]:
    text = path.read_text(errors="replace")
    patterns = {
        "wall_s": r"Elapsed \(wall clock\) time.*:\s*(\S+)",
        "user_s": r"User time \(seconds\):\s*([0-9.]+)",
        "sys_s": r"System time \(seconds\):\s*([0-9.]+)",
        "peak_rss_kb": r"Maximum resident set size \(kbytes\):\s*([0-9]+)",
    }
    out: dict[str, float] = {}
    for key, pattern in patterns.items():
        match = re.search(pattern, text)
        if not match:
            raise SystemExit(f"could not parse {key} from {path}")
        raw = match.group(1)
        if key == "wall_s":
            out[key] = parse_seconds(raw)
        else:
            out[key] = float(raw)
    out["cpu_s"] = out["user_s"] + out["sys_s"]
    return out


def summarize(label: str, paths: list[Path]) -> dict:
    runs = [parse_time_file(p) for p in paths]
    medians = {k: statistics.median([r[k] for r in runs]) for k in runs[0]}
    print(f"## {label}")
    print()
    print("| run | wall s | CPU s (user+sys) | peak RSS MB |")
    print("| --- | ---: | ---: | ---: |")
    for index, run in enumerate(runs, 1):
        print(
            f"| {index} | {run['wall_s']:.3f} | {run['cpu_s']:.3f} "
            f"({run['user_s']:.3f}+{run['sys_s']:.3f}) | "
            f"{run['peak_rss_kb'] / 1024:.1f} |"
        )
    print(
        f"| **median** | **{medians['wall_s']:.3f}** | "
        f"**{medians['cpu_s']:.3f}** | "
        f"**{medians['peak_rss_kb'] / 1024:.1f}** |"
    )
    print()
    return {"label": label, "runs": runs, "median": medians}


def main() -> int:
    groups = [
        ("Lean 4 clean library build (lake build)", "bench-lean-build"),
        ("Lean 4 closed regression tests (lean/Tests.lean)", "bench-lean-tests"),
        ("Lean 4 one-page certificate kernel check", "bench-lean-cert"),
        ("Z3 general proofs (2 theorems)", "bench-z3-general"),
        ("Z3 --tests (13 proofs)", "bench-z3-tests"),
    ]
    info = Path("/tmp/runner-info.txt")
    if info.exists():
        print("## Runner")
        print()
        print("```text")
        print(info.read_text(errors="replace").strip())
        print("```")
        print()

    results = []
    for label, prefix in groups:
        paths = sorted(Path("/tmp").glob(f"{prefix}-*.time"))
        if not paths:
            print(f"## {label}\n\n(no results found for {prefix}-*.time)\n")
            continue
        results.append(summarize(label, paths))

    print("RATTLE_BENCH_JSON_BEGIN")
    print(json.dumps(results, indent=2))
    print("RATTLE_BENCH_JSON_END")
    return 0


if __name__ == "__main__":
    sys.exit(main())
