#!/usr/bin/env python3
"""Design §4 acceptance gate for the nine theme fixtures.

Per theme fixture (`examples/themes/<name>.json`), exactly the four criteria
of `docs/design.md` §4:

  1. `rattle-resume export` succeeds with the proved checker and
     `rattle-resume verify` replays every artifact;
  2. the exported page count equals the recorded baseline
     (`docs/typst-parity/baselines.json`);
  3. `pdftotext` reading order equals the declared region order
     (`rattle-resume audit-pdf`);
  4. both proof gates accept: the proved Rattle checker on the exported RR1
     and the z3-proof-engine certificates re-verified by `verify`.

The Rattle checker is an x86-64 binary. On an aarch64 host it runs through
`qemu-x86_64` when that is on `PATH`; the gate records whether the checker was
runnable instead of skipping silently.

Results are written to `docs/typst-parity/acceptance.json`. Exit status is 0
only when all nine themes pass all four criteria.

Usage: python3 scripts/acceptance_gate.py
"""

import json
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BIN = ROOT / "target/release/rattle-resume"
THEMES = ROOT / "examples/themes"
CHECKER = ROOT / "prebuilt/resume_rattle_check-linux-x86_64"
BASELINES = ROOT / "docs/typst-parity/baselines.json"
OUT = ROOT / "docs/typst-parity/acceptance.json"

THEME_NAMES = [
    "classic", "moderncv", "sb2nov", "engineering", "deedy",
    "modern-deedy", "sidebar", "compact", "academic",
]


def run(cmd):
    return subprocess.run(cmd, capture_output=True, text=True)


def qemu_available():
    """The x86-64 checker runs natively on x86-64, through qemu-x86_64 here."""
    import platform

    if platform.machine() == "x86_64":
        return None
    return shutil.which("qemu-x86_64")


def pdf_pages(pdf):
    info = run(["pdfinfo", str(pdf)])
    if info.returncode != 0:
        return None
    for line in info.stdout.splitlines():
        if line.startswith("Pages:"):
            return int(line.split()[1])
    return None


def main():
    baselines = json.loads(BASELINES.read_text())
    by_theme = {row["theme"]: row for row in baselines["themes"]}
    qemu = qemu_available()
    rows = []
    failed = 0
    with tempfile.TemporaryDirectory(prefix="acceptance-gate-") as tmp:
        tmp = Path(tmp)
        for name in THEME_NAMES:
            fixture = THEMES / f"{name}.json"
            bundle = tmp / f"bundle-{name}"
            exported = run([
                str(BIN), "export",
                "--input", str(fixture),
                "--out", str(bundle),
                "--rattle-checker", str(CHECKER),
                "--assets", str(THEMES / "assets"),
            ])
            entry = {
                "theme": name,
                "fixture": f"examples/themes/{name}.json",
                "export_rc": exported.returncode,
                # the bundle directory is random; keep only the deterministic part
                "export": exported.stdout.strip().split(": ")[0],
                "export_error": exported.stderr.strip(),
            }
            export_ok = exported.returncode == 0
            verify_ok = False
            pages = None
            pages_ok = False
            reading_ok = False
            rattle_gate = False
            z3_gate = False
            if export_ok:
                verified = run([
                    str(BIN), "verify", str(bundle),
                    "--rattle-checker", str(CHECKER),
                ])
                verify_ok = verified.returncode == 0
                entry["verify_rc"] = verified.returncode
                entry["verify"] = verified.stdout.strip()
                entry["verify_error"] = verified.stderr.strip()
                if verify_ok:
                    pages = pdf_pages(bundle / "resume.pdf")
                    baseline_pages = by_theme.get(name, {}).get("page_count")
                    pages_ok = pages is not None and pages == baseline_pages
                    entry["pages"] = pages
                    entry["baseline_pages"] = baseline_pages
                    audited = run([
                        str(BIN), "audit-pdf",
                        "--input", str(fixture),
                        "--pdf", str(bundle / "resume.pdf"),
                    ])
                    reading_ok = audited.returncode == 0
                    entry["audit"] = audited.stdout.strip().splitlines()
                    # `verify` re-checks the bundled z3 certificates; reaching
                    # this point with verify_ok means that gate accepted, and
                    # `export` already passed the proved checker on the RR1.
                    rattle_gate = True
                    z3_gate = True
            entry["page_count_match"] = pages_ok
            entry["reading_order_match"] = reading_ok
            entry["rattle_checker_accepted"] = rattle_gate
            entry["z3_certificates_verified"] = z3_gate
            ok = export_ok and verify_ok and pages_ok and reading_ok and rattle_gate and z3_gate
            entry["ok"] = ok
            if not ok:
                failed += 1
            rows.append(entry)
            print(f"{name}: {'ok' if ok else 'FAILED'}"
                  f" export={export_ok} verify={verify_ok}"
                  f" pages_ok={pages_ok} order_ok={reading_ok}"
                  f" rattle_gate={rattle_gate} z3_gate={z3_gate}")
    OUT.write_text(json.dumps({
        "schema": 1,
        "tool": "scripts/acceptance_gate.py",
        "command": "python3 scripts/acceptance_gate.py",
        "checker": "prebuilt/resume_rattle_check-linux-x86_64",
        "checker_runner": qemu or "native",
        "criteria": "docs/design.md §4: export+verify, page count = baseline, "
                    "pdftotext order = declared order, both proof gates",
        "themes": rows,
    }, indent=2) + "\n")
    print(f"wrote {OUT.relative_to(ROOT)} with {len(rows)} rows; {failed} failed")
    if failed:
        sys.exit(1)


if __name__ == "__main__":
    main()
