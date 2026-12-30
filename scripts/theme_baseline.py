#!/usr/bin/env python3
"""Record per-theme baselines for the nine Typst-parity fixtures (RTP-01).

For every `examples/themes/<name>.json` fixture this runs

    rattle-resume export-pdf --input examples/themes/<name>.json --out <tmp>.pdf

and records, from the produced PDF:

  * `page_count`     — `pdfinfo` `Pages:`
  * `reading_order`  — the first word of each text line in `pdftotext -raw` order
  * `declared_order` — the block-id leaf order of the fixture `layout` tree
                       (depth-first, left-to-right), serialized to text

The Typst column (`typst_page_count`, `typst_reading_order`) is `null` while
`typst` is absent from the host; `typst_blocker` records the reason.

A full export/verify (with the proved checker) is not possible on this host
either (the x86-64 checker needs qemu-x86_64 + the x86-64 loader, neither is
present); the recorded `rattle-resume export-pdf` baseline is the deterministic
layout/page-count/reading-order baseline of the fixture.

Usage: python3 scripts/theme_baseline.py
"""

import json
import re
import shutil
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BIN = ROOT / "target/release/rattle-resume"
THEMES = ROOT / "examples/themes"
OUT = ROOT / "docs/typst-parity/baselines.json"

THEME_NAMES = [
    "classic", "moderncv", "sb2nov", "engineering", "deedy",
    "modern-deedy", "sidebar", "compact", "academic",
]


def declared_leaf_order(doc):
    """Depth-first left-to-right block id order of the `layout` tree."""
    out = []

    def visit(node):
        if node.get("kind") == "blocks":
            out.extend(node.get("ids", []))
        for child in node.get("children", []):
            visit(child)

    layout = doc.get("layout")
    if layout is not None:
        visit(layout)
    else:
        out.extend(b["id"] for b in doc.get("blocks", []))
    return out


def pdf_pages(path):
    proc = subprocess.run(
        ["pdfinfo", str(path)], text=True,
        stdout=subprocess.PIPE, stderr=subprocess.PIPE,
    )
    m = re.search(r"^Pages:\s+(\d+)\s*$", proc.stdout, re.M)
    return int(m.group(1)) if m else None


def pdf_reading_order(path):
    """Non-empty text lines in `pdftotext -raw` order."""
    proc = subprocess.run(
        ["pdftotext", "-raw", str(path), "-"], text=True,
        stdout=subprocess.PIPE, stderr=subprocess.PIPE,
    )
    lines = [ln.strip() for ln in proc.stdout.splitlines()]
    return [ln for ln in lines if ln]


def main():
    typst = shutil.which("typst")
    typst_version = None
    if typst:
        typst_version = subprocess.run(
            [typst, "--version"], text=True,
            stdout=subprocess.PIPE, stderr=subprocess.PIPE,
        ).stdout.strip()

    temp = Path(tempfile.mkdtemp(prefix="theme-baseline-"))
    rows = []
    try:
        for name in THEME_NAMES:
            fixture = THEMES / f"{name}.json"
            doc = json.loads(fixture.read_text())
            pdf = temp / f"{name}.pdf"
            cmd = [str(BIN), "export-pdf",
                   "--input", str(fixture),
                   "--out", str(pdf)]
            proc = subprocess.run(cmd, cwd=ROOT, text=True,
                                  stdout=subprocess.PIPE,
                                  stderr=subprocess.PIPE)
            row = {
                "theme": name,
                "fixture": f"examples/themes/{name}.json",
                "declared_order": declared_leaf_order(doc),
                "export_pdf_rc": proc.returncode,
                "export_pdf_stderr": (proc.stderr or "").strip()[-400:],
                "page_count": None,
                "reading_order": None,
                "typst_page_count": None,
                "typst_reading_order": None,
                "typst_blocker": None if typst else
                    "typst not installed on host (`typst --version` -> not found); "
                    "no network available to install it",
            }
            if proc.returncode == 0 and pdf.is_file():
                row["page_count"] = pdf_pages(pdf)
                row["reading_order"] = pdf_reading_order(pdf)
            rows.append(row)
    finally:
        shutil.rmtree(temp, ignore_errors=True)

    OUT.parent.mkdir(parents=True, exist_ok=True)
    payload = {
        "schema": 1,
        "tool": "scripts/theme_baseline.py",
        "command": "python3 scripts/theme_baseline.py",
        "typst": typst_version,
        "themes": rows,
    }
    OUT.write_text(json.dumps(payload, indent=2) + "\n")
    print(f"wrote {OUT} with {len(rows)} rows")


if __name__ == "__main__":
    main()
