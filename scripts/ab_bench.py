#!/usr/bin/env python3
"""Same-runner A/B benchmark for perf-enhancements-7 vs rattle-pdf-emission."""

import hashlib
import json
import os
import resource
import shutil
import statistics
import subprocess
import tempfile
import time
from pathlib import Path

REPO_URL = os.environ.get(
    "AB_REPO_URL",
    f"https://github.com/{os.environ.get('GITHUB_REPOSITORY', 'mjgil-rattle/rattle-resume')}.git",
)
BRANCHES = {
    "perf7": "perf-enhancements-7",
    "rattle": "rattle-pdf-emission",
}


def sha256(path: Path) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 16), b""):
            h.update(chunk)
    return h.hexdigest()


def percentile(values, q):
    values = sorted(values)
    idx = min(len(values) - 1, max(0, round((len(values) - 1) * q)))
    return values[idx]


def summary(values):
    return {
        "n": len(values),
        "median": round(statistics.median(values), 4),
        "mean": round(statistics.mean(values), 4),
        "min": round(min(values), 4),
        "p25": round(percentile(values, 0.25), 4),
        "p75": round(percentile(values, 0.75), 4),
        "max": round(max(values), 4),
        "stdev": round(statistics.stdev(values), 4) if len(values) > 1 else 0.0,
    }


def main():
    runs = int(os.environ.get("AB_RUNS", "41"))
    root = Path(tempfile.mkdtemp(prefix="ab-bench-"))
    checkouts = {}
    for key, branch in BRANCHES.items():
        dest = root / key
        print(f"== cloning {branch} into {dest} ==", flush=True)
        subprocess.run(
            ["git", "clone", "--depth", "1", "--branch", branch, REPO_URL, str(dest)],
            check=True,
        )
        print(f"== building {branch} release ==", flush=True)
        subprocess.run(["cargo", "build", "--release", "--locked"], cwd=str(dest), check=True)
        checkouts[key] = dest
    bins = {k: p / "target/release/rattle-resume" for k, p in checkouts.items()}
    inputs = checkouts["perf7"] / "examples"
    checker = checkouts["perf7"] / "prebuilt/resume_rattle_check-linux-x86_64"
    temp = root / "out"
    temp.mkdir()
    env = os.environ.copy()
    env.pop("RATTLE_PDF_EMITTER", None)
    env.pop("RATTLE_CHECKER", None)

    def cmd_for(branch, doc, stage):
        out = temp / f"{branch}-{doc}"
        if stage == "export-rattle":
            return (
                [str(bins[branch]), "export-rattle", "--input", str(inputs / f"{doc}.json"),
                 "--out", str(out) + ".rr1"],
                None,
            )
        if stage == "export-pdf":
            return (
                [str(bins[branch]), "export-pdf", "--input", str(inputs / f"{doc}.json"),
                 "--out", str(out) + ".pdf"],
                None,
            )
        bundle = str(out) + "-bundle"
        if stage == "export":
            return (
                [str(bins[branch]), "export", "--input", str(inputs / f"{doc}.json"),
                 "--out", bundle, "--rattle-checker", str(checker)],
                lambda b=bundle: shutil.rmtree(b, ignore_errors=True),
            )
        if stage == "verify":
            return (
                [str(bins[branch]), "verify", bundle, "--rattle-checker", str(checker)],
                None,
            )
        raise ValueError(stage)

    def run_once(cmd, setup):
        if setup:
            setup()
        before = resource.getrusage(resource.RUSAGE_CHILDREN)
        t0 = time.perf_counter()
        proc = subprocess.run(
            cmd, cwd=str(checkouts["perf7"]), env=env,
            stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
        )
        wall = (time.perf_counter() - t0) * 1000.0
        after = resource.getrusage(resource.RUSAGE_CHILDREN)
        cpu = ((after.ru_utime - before.ru_utime) + (after.ru_stime - before.ru_stime)) * 1000.0
        if proc.returncode != 0:
            raise RuntimeError(f"command failed ({proc.returncode}): {cmd}\n{proc.stderr}")
        return wall, cpu

    results = {
        "runs": runs,
        "host": os.uname().nodename,
        "machine": os.uname().machine,
        "cpu_count": os.cpu_count(),
        "branches": BRANCHES,
        "stages": {},
        "output_parity": {},
    }

    stages = ["export-rattle", "export-pdf", "export", "verify"]
    for doc in ["resume", "cv"]:
        for branch in checkouts:
            cmd, setup = cmd_for(branch, doc, "export")
            if setup:
                setup()
            run_once(cmd, None)
        for stage in stages:
            for branch in checkouts:
                cmd, setup = cmd_for(branch, doc, stage)
                for _ in range(3):
                    run_once(cmd, setup)
        for stage in stages:
            samples = {b: {"wall": [], "cpu": []} for b in checkouts}
            for i in range(runs):
                order = ["perf7", "rattle"] if i % 2 == 0 else ["rattle", "perf7"]
                for branch in order:
                    cmd, setup = cmd_for(branch, doc, stage)
                    wall, cpu = run_once(cmd, setup)
                    samples[branch]["wall"].append(wall)
                    samples[branch]["cpu"].append(cpu)
            entry = {
                b: {
                    "wall_ms": summary(samples[b]["wall"]),
                    "cpu_ms": summary(samples[b]["cpu"]),
                }
                for b in checkouts
            }
            p_wall = entry["perf7"]["wall_ms"]["median"]
            r_wall = entry["rattle"]["wall_ms"]["median"]
            p_cpu = entry["perf7"]["cpu_ms"]["median"]
            r_cpu = entry["rattle"]["cpu_ms"]["median"]
            entry["comparison"] = {
                "rattle_minus_perf7_wall_ms": round(r_wall - p_wall, 4),
                "rattle_over_perf7_wall": round(r_wall / p_wall, 4) if p_wall else None,
                "rattle_minus_perf7_cpu_ms": round(r_cpu - p_cpu, 4),
                "rattle_over_perf7_cpu": round(r_cpu / p_cpu, 4) if p_cpu else None,
                "median_paired_wall_diff_ms": round(
                    statistics.median(
                        [
                            r - p
                            for p, r in zip(
                                samples["perf7"]["wall"], samples["rattle"]["wall"]
                            )
                        ]
                    ),
                    4,
                ),
            }
            results["stages"].setdefault(doc, {})[stage] = entry
        pdf_p = Path(str(temp / f"perf7-{doc}") + ".pdf")
        pdf_r = Path(str(temp / f"rattle-{doc}") + ".pdf")
        if pdf_p.exists() and pdf_r.exists():
            results["output_parity"][doc] = {
                "perf7_pdf_sha256": sha256(pdf_p),
                "rattle_pdf_sha256": sha256(pdf_r),
                "identical": sha256(pdf_p) == sha256(pdf_r),
                "perf7_bytes": pdf_p.stat().st_size,
                "rattle_bytes": pdf_r.stat().st_size,
            }

    print("AB_BENCH_JSON_BEGIN")
    print(json.dumps(results, indent=1))
    print("AB_BENCH_JSON_END")
    print()
    print(
        "| Doc | Stage | perf7 wall ms | rattle wall ms | Δ wall | rattle/perf7 | "
        "perf7 cpu ms | rattle cpu ms | Δ cpu |"
    )
    print("|---|---|---:|---:|---:|---:|---:|---:|---:|")
    for doc in ["resume", "cv"]:
        for stage in stages:
            e = results["stages"][doc][stage]
            c = e["comparison"]
            print(
                f"| {doc} | {stage} | {e['perf7']['wall_ms']['median']:.3f} | "
                f"{e['rattle']['wall_ms']['median']:.3f} | "
                f"{c['rattle_minus_perf7_wall_ms']:+.3f} | "
                f"{c['rattle_over_perf7_wall']:.3f}× | "
                f"{e['perf7']['cpu_ms']['median']:.3f} | "
                f"{e['rattle']['cpu_ms']['median']:.3f} | "
                f"{c['rattle_minus_perf7_cpu_ms']:+.3f} |"
            )
    shutil.rmtree(root, ignore_errors=True)


if __name__ == "__main__":
    main()
