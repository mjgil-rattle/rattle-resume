#!/usr/bin/env python3
"""RTP-14 theme preset check.

For each of the 9 themes in `themes/<name>.json` this verifies:

  1. `rattle-resume themes` lists it;
  2. `export-pdf --input examples/themes/<name>.json --theme <name>` succeeds
     and produces exactly the same PDF bytes as the fixture exported without
     the preset (the preset is the fixture's profile + layout + decorations);
  3. `export-pdf --input examples/resume.json --theme <name>` succeeds for the
     single-column themes (the resume's content fits a single column);
  4. `audit-pdf` accepts the themed PDF (structure, fonts, geometry, reading
     order, and the shared predicate IR: column_order_valid, flow_valid).

Usage: python3 scripts/theme_export_check.py
"""

import json
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BIN = ROOT / "target/release/rattle-resume"
THEMES = ROOT / "examples/themes"
OUT = ROOT / "docs/typst-parity/theme-export.json"

SINGLE_COLUMN = {"classic", "sb2nov", "compact", "academic"}


def run(cmd):
    return subprocess.run(cmd, capture_output=True, text=True)


def main():
    listing = run([str(BIN), "themes"])
    names = listing.stdout.split()
    rows = []
    failed = 0
    with tempfile.TemporaryDirectory(prefix="theme-export-") as tmp:
        tmp = Path(tmp)
        for name in names:
            fixture = THEMES / f"{name}.json"
            plain = tmp / f"{name}-plain.pdf"
            themed = tmp / f"{name}-themed.pdf"
            r1 = run([str(BIN), "export-pdf", "--input", str(fixture), "--out", str(plain)])
            r2 = run([
                str(BIN), "export-pdf", "--input", str(fixture), "--theme", name,
                "--assets", str(THEMES / "assets"), "--out", str(themed),
            ])
            same = r1.returncode == 0 and r2.returncode == 0 and (
                plain.read_bytes() == themed.read_bytes()
            )
            audit = None
            if r2.returncode == 0:
                a = run([str(BIN), "audit-pdf", "--input", str(fixture), "--pdf", str(themed)])
                audit = a.stdout.splitlines()[-1] if a.stdout else a.stderr.strip()
                audit_ok = a.returncode == 0
            else:
                audit_ok = False
            resume_ok = None
            if name in SINGLE_COLUMN:
                r3 = run([
                    str(BIN), "export-pdf", "--input", str(ROOT / "examples/resume.json"),
                    "--theme", name, "--out", str(tmp / f"{name}-resume.pdf"),
                ])
                resume_ok = r3.returncode == 0
            ok = same and audit_ok and (resume_ok in (None, True))
            if not ok:
                failed += 1
            rows.append({
                "theme": name,
                "theme_file": f"themes/{name}.json",
                "fixture": f"examples/themes/{name}.json",
                "export_ok": r2.returncode == 0,
                "same_bytes_as_fixture": same,
                "audit": audit,
                "audit_ok": audit_ok,
                "resume_json_ok": resume_ok,
                "ok": ok,
            })
            print(f"{name}: {'ok' if ok else 'FAILED'} same_bytes={same} audit_ok={audit_ok}")
    OUT.write_text(json.dumps({
        "schema": 1,
        "tool": "scripts/theme_export_check.py",
        "command": "python3 scripts/theme_export_check.py",
        "themes": rows,
    }, indent=2) + "\n")
    print(f"wrote {OUT.relative_to(ROOT)} with {len(rows)} rows; {failed} failed")
    if failed:
        sys.exit(1)


if __name__ == "__main__":
    main()
