#!/usr/bin/env python3
"""RTP-11 reading-order audit for the nine theme fixtures.

For every `examples/themes/<name>.json` this runs:

    rattle-resume export-pdf --input <fixture> --out <tmp>.pdf
    rattle-resume audit-pdf  --input <fixture> --pdf <tmp>.pdf

`audit-pdf` performs the in-process audit (structure, fonts, glyph geometry,
tagged structure) and compares the normalized `pdftotext -raw` extraction with
the expected semantic reading order of the document — the declared region order
(document order == depth-first left-to-right leaf order, checked by
`validate_layout`) plus repeated headers — and reports `column_order_valid` /
`flow_valid` from the shared predicate IR.

The results are written to `docs/typst-parity/reading-order.json`.

Usage: python3 scripts/reading_order_audit.py
"""

import json
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BIN = ROOT / "target/release/rattle-resume"
THEMES = ROOT / "examples/themes"
OUT = ROOT / "docs/typst-parity/reading-order.json"

THEME_NAMES = [
    "classic", "moderncv", "sb2nov", "engineering", "deedy",
    "modern-deedy", "sidebar", "compact", "academic",
]


def run(cmd):
    return subprocess.run(cmd, capture_output=True, text=True)


def main():
    rows = []
    failed = 0
    with tempfile.TemporaryDirectory(prefix="reading-order-") as tmp:
        for name in THEME_NAMES:
            fixture = THEMES / f"{name}.json"
            pdf = Path(tmp) / f"{name}.pdf"
            exported = run([str(BIN), "export-pdf", "--input", str(fixture), "--out", str(pdf)])
            entry = {
                "theme": name,
                "fixture": f"examples/themes/{name}.json",
                "export_rc": exported.returncode,
                # The temp directory is random; record the deterministic part
                # only so re-running the audit produces the same file.
                "export": exported.stdout.strip().split(": ")[0],
            }
            if exported.returncode == 0:
                audited = run([str(BIN), "audit-pdf", "--input", str(fixture), "--pdf", str(pdf)])
                entry["audit_rc"] = audited.returncode
                entry["audit"] = audited.stdout.strip().splitlines()
                entry["match"] = audited.returncode == 0
                entry["error"] = audited.stderr.strip()
            else:
                entry["match"] = False
                entry["error"] = exported.stderr.strip()
            if not entry["match"]:
                failed += 1
            rows.append(entry)
            status = "matched" if entry["match"] else "FAILED"
            print(f"{name}: {status}")
            if entry.get("error"):
                print(f"  {entry['error']}")
    OUT.write_text(
        json.dumps(
            {
                "schema": 1,
                "tool": "scripts/reading_order_audit.py",
                "command": "python3 scripts/reading_order_audit.py",
                "method": "rattle-resume audit-pdf compares normalized pdftotext -raw with the declared region order",
                "themes": rows,
            },
            indent=2,
        )
        + "\n"
    )
    print(f"wrote {OUT.relative_to(ROOT)} with {len(rows)} rows; {failed} failed")
    if failed:
        sys.exit(1)


if __name__ == "__main__":
    main()
