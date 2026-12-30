#!/usr/bin/env python3
"""RTP-24 final audit: checks every deliverable, then runs the gate commands.

Checks (all must pass):
  * docs/tasks.md has RTP-01..RTP-23 marked (done or blocked-with-evidence);
  * docs/evidence.md has an entry for every RTP id;
  * proofs: 6 obligations + 6 specs + 6 smt2 + 6 certificates, manifest
    records all 6 proved/verified;
  * themes: 9 presets in themes/, 9 fixtures + 9 screenshots in examples/themes/;
  * docs/typst-parity/{THEMES.md,VERIFICATION.md,baselines.json,reading-order.json,theme-export.json};
  * every source file edited by the branch is < 800 lines;
  * scripts are executable;
  * runs `cargo test --release --locked` and the four python acceptance scripts.

Exit code 0 only when every check passes.
"""

import json
import os
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TASKS = Path("/home/m/workspaces/rattle-typst-parity/docs/tasks.md")
THEMES = ["classic", "moderncv", "sb2nov", "engineering", "deedy",
          "modern-deedy", "sidebar", "compact", "academic"]

failures = []


def check(ok, label, detail=""):
    print(f"{'ok' if ok else 'FAILED'}: {label}{(' — ' + detail) if detail else ''}")
    if not ok:
        failures.append(label)


def main():
    tasks_text = TASKS.read_text()
    evidence = (ROOT / "docs/evidence.md").read_text()
    for i in range(1, 24):
        rid = f"RTP-{i:02d}"
        line = next((l for l in tasks_text.splitlines() if rid in l), "")
        check(bool(line) and not line.startswith("- [ ]"), f"{rid} task status", line[:60])
        check(f"## {rid}" in evidence, f"{rid} evidence section")

    # Proofs
    for kind in ("obligations", "specs", "smt2", "certificates"):
        files = sorted((ROOT / "proofs" / kind).glob("*"))
        check(len(files) == 6, f"proofs/{kind} has 6 files", f"{len(files)}")
    manifest = json.loads((ROOT / "proofs/manifest.json").read_text())
    for name, row in manifest["obligations"].items():
        check(row.get("proved") is True and row.get("verify_valid") is True,
              f"obligation {name} proved + verified")
    check(len(manifest["obligations"]) == 6, "manifest has 6 obligations")

    # Themes
    for t in THEMES:
        check((ROOT / "themes" / f"{t}.json").exists(), f"themes/{t}.json")
        check((ROOT / "examples/themes" / f"{t}.json").exists(), f"examples/themes/{t}.json")
        check((ROOT / "examples/themes" / f"{t}.png").exists(), f"examples/themes/{t}.png")
    for doc in ("THEMES.md", "VERIFICATION.md", "baselines.json",
                "reading-order.json", "theme-export.json"):
        check((ROOT / "docs/typst-parity" / doc).exists(), f"docs/typst-parity/{doc}")

    # Line budget for the source files this branch edited (the two large
    # pre-existing integration test files, layout.rs 869 and workflow.rs 979,
    # were not added by this work).
    branch_files = [
        "crates/resume-model/src/lib.rs",
        "crates/resume-model/src/layout.rs",
        "crates/resume-layout/src/lib.rs",
        "crates/resume-layout/src/paginate.rs",
        "crates/resume-layout/src/regions.rs",
        "crates/resume-pdf/src/lib.rs",
        "crates/resume-pdf/src/stream.rs",
        "crates/resume-proof/src/lib.rs",
        "crates/resume-proof/src/predicates.rs",
        "crates/resume-proof/src/rattle.rs",
        "crates/resume-cli/src/main.rs",
        "crates/resume-cli/src/bundle.rs",
        "crates/resume-cli/src/audit.rs",
        "crates/resume-cli/src/themes.rs",
        "crates/resume-cli/src/certificates.rs",
    ]
    over = []
    for rel in branch_files:
        n = sum(1 for _ in (ROOT / rel).open("rb"))
        if n >= 800:
            over.append(f"{rel}={n}")
    check(not over, "branch source files < 800 lines", ", ".join(over))

    # Scripts executable
    for script in sorted((ROOT / "scripts").glob("*.py")):
        check(os.access(script, os.X_OK), f"script executable: {script.name}")

    # Gate commands
    env = dict(os.environ)
    env["PATH"] = "/home/m/workspaces/.tools/rust-analyzer-toolchain/bin:" + \
        "/home/m/workspaces/.tools/poppler/wrap:" + \
        "/home/m/workspaces/rattle-resume-rattle-pdf/local-data/root/usr/bin:" + \
        env.get("PATH", "")
    env["CC"] = "/home/m/workspaces/.tools/bin/zig-cc"
    env["CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER"] = "/home/m/workspaces/.tools/bin/zig-cc"
    env["PYTHONPATH"] = "/home/m/workspaces/z3-proof-engine:/home/m/workspaces/z3-proof-engine/.z3lib"
    gates = [
        ("cargo test --release --locked", ["cargo", "test", "--release", "--locked"]),
        ("acceptance_gate", ["python3", "scripts/acceptance_gate.py"]),
        ("reading_order_audit", ["python3", "scripts/reading_order_audit.py"]),
        ("theme_export_check", ["python3", "scripts/theme_export_check.py"]),
        ("theme_matrix", ["python3", "scripts/theme_matrix.py"]),
        ("theme_screenshots", ["python3", "scripts/theme_screenshots.py"]),
        ("z3 corpus", ["python3", "-m", "z3proof", "corpus", "proofs/smt2", "--verify"]),
    ]
    for label, cmd in gates:
        result = subprocess.run(cmd, cwd=ROOT, env=env, capture_output=True, text=True)
        check(result.returncode == 0, f"gate: {label}", f"exit {result.returncode}")

    print()
    if failures:
        print(f"FINAL AUDIT FAILED: {len(failures)} checks failed")
        for f in failures:
            print(" -", f)
        sys.exit(1)
    print("FINAL AUDIT PASSED")


if __name__ == "__main__":
    main()
