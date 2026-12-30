#!/usr/bin/env python3
"""RTP-15 theme screenshots: one PNG per theme in examples/themes/.

For each theme fixture this exports the PDF (`rattle-resume export-pdf`) and
renders page 1 to `examples/themes/<name>.png` with Poppler's `pdftoppm`
(`-r 72`, PNG). The Poppler binaries live in `/home/m/workspaces/.tools/poppler`
and need `LD_LIBRARY_PATH` pointed at `lib/`.

Usage: python3 scripts/theme_screenshots.py
"""

import os
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BIN = ROOT / "target/release/rattle-resume"
THEMES = ROOT / "examples/themes"
POPPLER = Path("/home/m/workspaces/.tools/poppler")


def pdftoppm() -> str:
    found = shutil.which("pdftoppm")
    if found:
        return found
    candidate = POPPLER / "bin" / "pdftoppm"
    if candidate.exists():
        os.environ["LD_LIBRARY_PATH"] = str(POPPLER / "lib")
        return str(candidate)
    raise SystemExit("pdftoppm not found (install poppler-utils)")


def main():
    tool = pdftoppm()
    version = subprocess.run([tool, "-v"], capture_output=True, text=True)
    print((version.stderr or version.stdout).splitlines()[0])
    names = sorted(p.stem for p in THEMES.glob("*.json"))
    failed = 0
    for name in names:
        fixture = THEMES / f"{name}.json"
        pdf = Path("/tmp") / f"theme-shot-{name}.pdf"
        exported = subprocess.run(
            [str(BIN), "export-pdf", "--input", str(fixture), "--out", str(pdf)],
            capture_output=True, text=True,
        )
        if exported.returncode != 0:
            print(f"{name}: export failed: {exported.stderr.strip()}")
            failed += 1
            continue
        prefix = THEMES / name
        rendered = subprocess.run(
            [tool, "-png", "-r", "72", "-singlefile", str(pdf), str(prefix)],
            capture_output=True, text=True,
        )
        out = THEMES / f"{name}.png"
        ok = rendered.returncode == 0 and out.exists() and out.stat().st_size > 0
        print(f"{name}: {'ok' if ok else 'FAILED'} ({out.stat().st_size if out.exists() else 0} bytes)")
        if not ok:
            failed += 1
            print(rendered.stderr.strip())
    print(f"{len(names) - failed}/{len(names)} screenshots")
    if failed:
        sys.exit(1)


if __name__ == "__main__":
    main()
