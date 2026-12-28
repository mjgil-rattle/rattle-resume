#!/usr/bin/env python3
"""Benchmark the Lean 4 and Z3 formalizations on the current host."""

from __future__ import annotations

import json
import os
import platform
import re
import shutil
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
LEAN = ROOT / "lean"
TOOLCHAIN = "leanprover/lean4:v4.29.1"
Z3_PY = ROOT / ".venv-z3/bin/python"
LEAN_BIN_PATH = LEAN / ".lake/build/lib/lean"


def parse_time_v(path: Path) -> dict[str, float]:
    text = path.read_text(errors="replace")
    patterns = {
        "wall_v_s": r"Elapsed \(wall clock\) time.*:\s*(\S+)",
        "user_s": r"User time \(seconds\):\s*([0-9.]+)",
        "sys_s": r"System time \(seconds\):\s*([0-9.]+)",
        "peak_rss_kb": r"Maximum resident set size \(kbytes\):\s*([0-9]+)",
    }

    def seconds(raw: str) -> float:
        parts = raw.strip().split(":")
        if len(parts) == 1:
            return float(parts[0])
        if len(parts) == 2:
            return int(parts[0]) * 60 + float(parts[1])
        return int(parts[0]) * 3600 + int(parts[1]) * 60 + float(parts[2])

    out: dict[str, float] = {}
    for key, pattern in patterns.items():
        match = re.search(pattern, text)
        if not match:
            raise RuntimeError(f"could not parse {key} from {path}")
        out[key] = seconds(match.group(1)) if key == "wall_v_s" else float(match.group(1))
    return out


def run_time_v(cmd, cwd=ROOT, env=None, timeout=None, label=""):
    handle, name = tempfile.mkstemp(prefix="bench-time-", suffix=".txt")
    os.close(handle)
    time_file = Path(name)
    base_env = dict(os.environ)
    if env:
        base_env.update(env)
    t0 = time.perf_counter()
    proc = subprocess.run(
        ["/usr/bin/time", "-v", "-o", str(time_file), *[str(c) for c in cmd]],
        cwd=cwd,
        env=base_env,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        timeout=timeout,
    )
    wall = time.perf_counter() - t0
    parsed = parse_time_v(time_file)
    time_file.unlink(missing_ok=True)
    if proc.returncode != 0:
        raise RuntimeError(
            f"{label or cmd[0]} failed rc={proc.returncode}\n"
            f"stderr:\n{proc.stderr[-4000:]}"
        )
    return {
        "cmd": [str(c) for c in cmd],
        "wall_s": round(wall, 4),
        "cpu_s": round(parsed["user_s"] + parsed["sys_s"], 4),
        "user_s": round(parsed["user_s"], 4),
        "sys_s": round(parsed["sys_s"], 4),
        "peak_rss_kb": parsed["peak_rss_kb"],
        "stdout_tail": proc.stdout[-500:],
        "stderr_tail": proc.stderr[-500:],
    }


def summarize_runs(runs):
    def stats(key):
        values = [run[key] for run in runs]
        return {
            "min": round(min(values), 4),
            "median": round(statistics.median(values), 4),
            "max": round(max(values), 4),
        }

    return {
        "runs": runs,
        "median": {
            "wall_s": round(statistics.median(r["wall_s"] for r in runs), 4),
            "cpu_s": round(statistics.median(r["cpu_s"] for r in runs), 4),
            "peak_rss_kb": round(statistics.median(r["peak_rss_kb"] for r in runs), 1),
        },
        "minmax": {
            "wall_s": stats("wall_s"),
            "cpu_s": stats("cpu_s"),
            "peak_rss_kb": stats("peak_rss_kb"),
        },
    }


def runner_info():
    def cmd(args):
        try:
            return subprocess.run(args, text=True, capture_output=True).stdout.strip()
        except Exception as exc:  # pragma: no cover
            return f"error: {exc}"

    return {
        "uname": cmd(["uname", "-a"]),
        "machine": platform.machine(),
        "cpu_count": os.cpu_count(),
        "lean": cmd(["lean", f"+{TOOLCHAIN}", "--version"]),
        "lake": cmd(["lake", f"+{TOOLCHAIN}", "--version"]),
        "python": sys.version.split()[0],
        "z3": cmd([str(Z3_PY), "-c", "import z3; print(z3.get_version_string())"]),
    }


def lean_cert_runs(cert_path: Path, root: Path, runs: int = 3):
    env = {"LEAN_PATH": str(LEAN_BIN_PATH)}
    out = []
    for _ in range(runs):
        out.append(
            run_time_v(
                ["lean", f"+{TOOLCHAIN}", f"--root={root}", cert_path],
                cwd=LEAN,
                env=env,
                label=f"lean {cert_path.name}",
            )
        )
    return summarize_runs(out)


def z3_runs(args, label: str, runs: int = 3):
    out = []
    for _ in range(runs):
        out.append(
            run_time_v(
                [str(Z3_PY), "z3/ResumeVerify.py", *args],
                cwd=ROOT,
                label=label,
            )
        )
    return summarize_runs(out)


def main() -> int:
    results = {
        "runner": runner_info(),
        "lean_clean_build": [],
        "lean_certificate_resume_after": None,
        "lean_certificate_resume_before": None,
        "lean_certificate_cv_after": None,
        "z3_general": None,
        "z3_tests": None,
    }

    for index in range(2):
        shutil.rmtree(LEAN / ".lake", ignore_errors=True)
        results["lean_clean_build"].append(
            run_time_v(
                ["lake", f"+{TOOLCHAIN}", "-d", "lean", "build"],
                cwd=ROOT,
                label=f"lean build {index + 1}",
            )
        )
    results["lean_clean_build"] = summarize_runs(results["lean_clean_build"])

    results["lean_certificate_resume_after"] = lean_cert_runs(
        ROOT / "bench/Certificate.lean", ROOT / "bench"
    )
    results["lean_certificate_cv_after"] = lean_cert_runs(
        ROOT / "bench/Certificate-cv.lean", ROOT / "bench"
    )

    before_dir = Path(tempfile.mkdtemp(prefix="lean-before-noncomputable-"))
    try:
        original = (ROOT / "bench/Certificate.lean").read_text()
        before = re.sub(r"(?m)^noncomputable def ", "def ", original)
        assert "noncomputable def " not in before
        before_cert = before_dir / "Certificate.lean"
        before_cert.write_text(before)
        results["lean_certificate_resume_before"] = lean_cert_runs(
            before_cert, before_dir
        )
    finally:
        shutil.rmtree(before_dir, ignore_errors=True)

    results["z3_general"] = z3_runs([], "z3 general")
    results["z3_tests"] = z3_runs(["--tests"], "z3 --tests")

    print("RATTLE_LEAN_Z3_BENCH_JSON_BEGIN")
    print(json.dumps(results, indent=2))
    print("RATTLE_LEAN_Z3_BENCH_JSON_END")
    return 0


if __name__ == "__main__":
    sys.exit(main())
