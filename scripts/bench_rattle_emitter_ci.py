#!/usr/bin/env python3
"""Same-runner CI A/B benchmark for the Rattle PDF emitter.

Builds two Rattle emitters with the pinned preview.2 kit on the CI runner:
  * baseline: the rattle-pdf-emission branch (pre-performance-pass emitter)
  * optimized: the current checkout

Then runs scripts/bench_rattle_pdf.py (10 runs per example, including the CLI
export-pdf and full-bundle paths) against both emitters. Krilla/Typst stage
numbers are measured in the same job by scripts/bench_ci.py.
"""

import hashlib
import json
import os
import pathlib
import subprocess
import sys
import tarfile
import lzma
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
KIT_URL = (
    "https://github.com/rattle-foundation/rattle/releases/download/"
    "v0.1.0-preview.2/rattle-x86_64-linux.tar.xz"
)
BASELINE_REF = os.environ.get("EMITTER_BASELINE_REF", "rattle-pdf-emission")
RUNS = int(os.environ.get("EMITTER_BENCH_RUNS", "10"))


def sha256_file(path: pathlib.Path) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 16), b""):
            h.update(chunk)
    return h.hexdigest()


def run_checked(cmd, cwd=None, env=None):
    proc = subprocess.run(
        [str(c) for c in cmd],
        cwd=str(cwd) if cwd else None,
        env=env,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    )
    if proc.returncode != 0:
        print("command failed:", " ".join(str(c) for c in cmd), flush=True)
        print(proc.stdout[-4000:], flush=True)
        print(proc.stderr[-4000:], flush=True)
        raise SystemExit(proc.returncode)
    return proc


def fetch_kit(temp: pathlib.Path) -> pathlib.Path:
    override = os.environ.get("RATTLE_KIT_DIR")
    if override:
        return pathlib.Path(override)
    kitroot = temp / "rattle-kit-preview.2"
    unpack = kitroot / "unpack"
    unpack.mkdir(parents=True, exist_ok=True)
    archive = kitroot / "rattle-x86_64-linux.tar.xz"
    print("== fetching Rattle preview.2 kit ==", flush=True)
    run_checked(["curl", "-fsSL", KIT_URL, "-o", str(archive)])
    with lzma.open(archive) as stream:
        data = stream.read()
    import io

    with tarfile.open(fileobj=io.BytesIO(data)) as tar:
        tar.extractall(unpack)
    kit = next(unpack.rglob("cargo-rattle")).parent
    return kit


def build_emitter(project: pathlib.Path, kit: pathlib.Path) -> pathlib.Path:
    print(f"== building resume_pdf_emit in {project} ==", flush=True)
    run_checked(
        [
            sys.executable,
            str(kit / "cargo-rattle"),
            "build",
            "--release",
            "--bin",
            "resume_pdf_emit",
            "--compiler",
            str(kit),
        ],
        cwd=project,
    )
    return project / "target/release/resume_pdf_emit"


def benchmark_emitter(emitter: pathlib.Path, bundles, cli: pathlib.Path, checker: pathlib.Path):
    cmd = [
        sys.executable,
        str(ROOT / "scripts/bench_rattle_pdf.py"),
        "--emitter",
        str(emitter),
        "--bundle",
        f"resume={bundles['resume']}",
        "--bundle",
        f"cv={bundles['cv']}",
        "--cli",
        str(cli),
        "--checker",
        str(checker),
        "--runs",
        str(RUNS),
    ]
    env = os.environ.copy()
    env.pop("RATTLE_PDF_EMITTER", None)
    env.pop("RATTLE_CHECKER", None)
    proc = run_checked(cmd, cwd=ROOT, env=env)
    return json.loads(proc.stdout)


def main():
    temp = pathlib.Path(tempfile.mkdtemp(prefix="emitter-bench-"))
    kit = fetch_kit(temp)

    cli = ROOT / "target/release/rattle-resume"
    checker = ROOT / "prebuilt/resume_rattle_check-linux-x86_64"
    if not cli.is_file():
        raise SystemExit(f"missing CLI binary: {cli}")

    # Bundles only supply plan.json/profile.json/fonts/*.otf to bench_rattle_pdf.py.
    bundles = {}
    for name in ("resume", "cv"):
        bundle = temp / f"bundle-{name}"
        run_checked(
            [
                cli,
                "export",
                "--input",
                ROOT / "examples" / f"{name}.json",
                "--out",
                bundle,
                "--rattle-checker",
                checker,
            ],
            cwd=ROOT,
        )
        bundles[name] = bundle

    optimized_emitter = build_emitter(ROOT, kit)

    repo_url = os.environ.get("BENCH_REPO_URL")
    if not repo_url:
        server = os.environ.get("GITHUB_SERVER_URL", "https://github.com")
        repo = os.environ.get("GITHUB_REPOSITORY", "mjgil-rattle/rattle-resume")
        repo_url = f"{server}/{repo}.git"
    baseline_dir = temp / "baseline"
    print(f"== cloning baseline {BASELINE_REF} ==", flush=True)
    run_checked(
        ["git", "clone", "--quiet", "--depth", "1", "--branch", BASELINE_REF, repo_url, str(baseline_dir)],
        cwd=temp,
    )
    baseline_emitter = build_emitter(baseline_dir, kit)

    print("== benchmark optimized emitter ==", flush=True)
    optimized = benchmark_emitter(optimized_emitter, bundles, cli, checker)
    print("== benchmark baseline emitter ==", flush=True)
    baseline = benchmark_emitter(baseline_emitter, bundles, cli, checker)

    docs = {}
    for doc in ("resume", "cv"):
        entry = {}
        for stage in ("emitter", "cli_export_pdf", "cli_full_bundle"):
            b = baseline[doc][stage]
            o = optimized[doc][stage]
            entry[stage] = {
                "baseline": b,
                "optimized": o,
                "speedup_wall_median": round(
                    b["wall"]["median_ms"] / o["wall"]["median_ms"], 4
                ),
                "speedup_cpu_median": round(
                    b["cpu"]["median_ms"] / o["cpu"]["median_ms"], 4
                ),
                "delta_wall_median_ms": round(
                    o["wall"]["median_ms"] - b["wall"]["median_ms"], 3
                ),
                "delta_cpu_median_ms": round(
                    o["cpu"]["median_ms"] - b["cpu"]["median_ms"], 3
                ),
                "pdf_identical": b["sha256"] == o["sha256"],
                "size_bytes": o["size_bytes"],
            }
        docs[doc] = entry

    summary = {
        "host": os.uname().nodename,
        "machine": os.uname().machine,
        "cpu_count": os.cpu_count(),
        "runs": RUNS,
        "baseline_ref": BASELINE_REF,
        "baseline_emitter_sha256": sha256_file(baseline_emitter),
        "optimized_emitter_sha256": sha256_file(optimized_emitter),
        "docs": docs,
        "raw": {"baseline": baseline, "optimized": optimized},
    }
    print("RATTLE_EMITTER_BENCH_JSON_BEGIN")
    print(json.dumps(summary, indent=1))
    print("RATTLE_EMITTER_BENCH_JSON_END")
    print()
    print("| Doc | Stage | base wall ms (min/med/max) | opt wall ms (min/med/max) | wall speedup | base cpu ms (med) | opt cpu ms (med) | cpu speedup | PDF identical |")
    print("|---|---|---:|---:|---:|---:|---:|---:|---|")
    for doc in ("resume", "cv"):
        for stage in ("emitter", "cli_export_pdf", "cli_full_bundle"):
            e = docs[doc][stage]
            b = e["baseline"]
            o = e["optimized"]
            bw = b["wall"]
            ow = o["wall"]
            print(
                f"| {doc} | {stage} | {bw['min_ms']:.3f} / {bw['median_ms']:.3f} / {bw['max_ms']:.3f} | "
                f"{ow['min_ms']:.3f} / {ow['median_ms']:.3f} / {ow['max_ms']:.3f} | "
                f"{e['speedup_wall_median']:.2f}× | {b['cpu']['median_ms']:.3f} | "
                f"{o['cpu']['median_ms']:.3f} | {e['speedup_cpu_median']:.2f}× | "
                f"{'yes' if e['pdf_identical'] else 'NO'} |"
            )


if __name__ == "__main__":
    main()
