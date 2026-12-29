#!/usr/bin/env python3
"""Same-host benchmark for Rattle vs Typst, separating the three cost stages.

     1. layout + RR1 evidence          (rattle-resume export-rattle)
     2. layout + Krilla -> PDF         (rattle-resume export-pdf)
     3. full proof bundle               (rattle-resume export)

Typst is measured on the same host with the same document content and the same
pinned Linux Libertine O font files (`typst compile`).

Requires: built checkout, Poppler, /usr/bin/time, and `typst` on PATH.
"""

import json
import os
import platform
import re
import resource
import shutil
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BIN = ROOT / "target/release/rattle-resume"
CHECKER = ROOT / "prebuilt/resume_rattle_check-linux-x86_64"
FONTS = ROOT / "assets/fonts"


def typst_string(text: str) -> str:
    return '"' + text.replace("\\", "\\\\").replace('"', '\\"').replace("\n", "\\n") + '"'


def typst_spans(spans, default_size: int = 10) -> str:
    out = []
    for span in spans:
        size = default_size - 1 if span.get("small") else default_size
        face = span.get("face", "regular")
        args = [f"size: {size}pt"]
        if face == "bold":
            args.append('weight: "bold"')
        elif face == "italic":
            args.append('style: "italic"')
        args.append(typst_string(span.get("text", "")))
        chunk = f"#text({', '.join(args)})"
        link = span.get("link")
        if link:
            chunk = f"#link({typst_string(link)})[{chunk}]"
        out.append(chunk)
    return "".join(out)


def make_typst(doc: dict) -> str:
    lines = [
        "#set page(width: 612pt, height: 792pt, margin: 36pt)",
        '#set text(font: "Linux Libertine O", size: 10pt)',
        "#set par(leading: 2pt, spacing: 4pt, justify: false)",
        "#set list(indent: 10pt, body-indent: 4pt, spacing: 2pt)",
    ]
    header = doc.get("header") or []
    if header:
        cells = []
        for cell in header:
            rows = []
            for spans in cell.get("lines", []):
                rows.append(typst_spans(spans))
            cells.append(" \\\n".join(rows))
        lines.append(
            "#grid(columns: (1fr, 1fr, 1fr), align: (left+top, center+top, right+top), "
            + ", ".join("[" + c + "]" for c in cells)
            + ")"
        )
        lines.append("#v(4pt)")

    for block in doc["blocks"]:
        kind = block["kind"]
        body = typst_spans(block.get("spans", []))
        if block.get("paragraph_before"):
            lines.append("#v(4pt)")
        if kind == "section":
            heading = typst_spans(block.get("spans", []), default_size=12)
            lines.append(f"#block(above: 0pt, below: 3pt)[{heading}]")
        elif kind == "row":
            right = typst_spans(block.get("right", []))
            lines.append(
                f"#grid(columns: (1fr, auto), column-gutter: 8pt, [{body}], [{right}])"
            )
        elif kind == "bullet":
            label = typst_spans(block.get("label", []))
            marker = f"{label}•" if label else "•"
            lines.append(
                f"#grid(columns: (10pt, 1fr), column-gutter: 3pt, [{marker}], [{body}])"
            )
        elif kind == "paragraph":
            lines.append(f"#par[{body}]")
        else:  # compact
            lines.append(f"#par[{body}]")
        space = block.get("space_after", 0) / 4096
        if space:
            lines.append(f"#v({space:.3f}pt)")
    return "\n".join(lines) + "\n"


def run_loop(cmd, runs, before_each=None):
    walls = []
    cpus = []
    rc = 0
    out = ""
    for _ in range(runs):
        if before_each is not None:
            before_each()
        before = resource.getrusage(resource.RUSAGE_CHILDREN)
        t0 = time.perf_counter()
        proc = subprocess.run(
            [str(c) for c in cmd], cwd=ROOT, text=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE
        )
        walls.append(time.perf_counter() - t0)
        after = resource.getrusage(resource.RUSAGE_CHILDREN)
        cpus.append((after.ru_utime - before.ru_utime) + (after.ru_stime - before.ru_stime))
        rc = proc.returncode
        out = (proc.stdout or "") + (proc.stderr or "")
        if rc != 0:
            break

    def summary(values):
        return {
            "min": round(min(values) * 1000, 3),
            "median": round(statistics.median(values) * 1000, 3),
            "max": round(max(values) * 1000, 3),
        }

    return {
        "cmd": [str(c) for c in cmd],
        "runs": len(walls),
        "rc": rc,
        "wall_ms": summary(walls),
        "cpu_ms": summary(cpus),
        "output_tail": out[-300:],
    }


def run_time_v(cmd):
    if Path("/usr/bin/time").exists():
        proc = subprocess.run(
            ["/usr/bin/time", "-v", *[str(c) for c in cmd]],
            cwd=ROOT,
            text=True,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
        )
        text = proc.stderr

        def field(name):
            m = re.search(rf"^\s*{re.escape(name)}:\s*(.+)$", text, re.M)
            return m.group(1).strip() if m else None

        return {
            "rc": proc.returncode,
            "max_rss_kb": int(field("Maximum resident set size (kbytes)") or 0),
            "user_s": float(field("User time (seconds)") or "nan"),
            "sys_s": float(field("System time (seconds)") or "nan"),
        }

    # Fallback: run the command under a tiny Python wrapper whose only child is
    # the measured command, then read ru_maxrss for that child.
    helper = (
        "import resource, subprocess, sys; "
        "p = subprocess.run(sys.argv[1:]); "
        "r = resource.getrusage(resource.RUSAGE_CHILDREN); "
        "print('RSS_KB', r.ru_maxrss, 'USER_S', r.ru_utime, 'SYS_S', r.ru_stime); "
        "sys.exit(p.returncode)"
    )
    proc = subprocess.run(
        [sys.executable, "-c", helper, *[str(c) for c in cmd]],
        cwd=ROOT,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
    )
    match = re.search(r"RSS_KB (\d+) USER_S ([0-9.]+) SYS_S ([0-9.]+)", proc.stdout)
    if not match:
        return None
    return {
        "rc": proc.returncode,
        "max_rss_kb": int(match.group(1)),
        "user_s": float(match.group(2)),
        "sys_s": float(match.group(3)),
    }


def pdf_pages(path: Path):
    proc = subprocess.run(
        ["pdfinfo", str(path)], text=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE
    )
    m = re.search(r"^Pages:\s+(\d+)", proc.stdout, re.M)
    return int(m.group(1)) if m else None


def main():
    # The same-host benchmark always measures the default Krilla emitter path;
    # the opt-in Rattle emitter has its own scripts/bench_rattle_pdf.py.
    os.environ.pop("RATTLE_PDF_EMITTER", None)
    if not BIN.is_file():
        sys.exit(f"missing {BIN}; run cargo build --release --locked first")
    if not CHECKER.is_file():
        sys.exit(f"missing {CHECKER}")
    typst = shutil.which("typst")
    if not typst:
        sys.exit("missing typst on PATH")

    runs = int(os.environ.get("RATTLE_BENCH_RUNS", "15"))
    temp = Path(tempfile.mkdtemp(prefix="rattle-bench-ci-"))
    try:
        results = {
            "machine": platform.machine(),
            "cpu_count": os.cpu_count(),
            "rustc": subprocess.run(["rustc", "--version"], text=True, capture_output=True).stdout.strip(),
            "typst": subprocess.run([typst, "--version"], text=True, capture_output=True).stdout.strip(),
            "runs": runs,
            "documents": {},
        }
        for name in ["resume", "cv"]:
            doc = json.loads((ROOT / f"examples/{name}.json").read_text())
            typ = temp / f"{name}.typ"
            typ.write_text(make_typst(doc))
            rr1 = temp / f"{name}.rr1"
            rattle_pdf = temp / f"{name}-rattle.pdf"
            typst_pdf = temp / f"{name}-typst.pdf"
            bundle = temp / f"bundle-{name}"

            cmds = {
                "rattle_layout_rr1": [
                    BIN, "export-rattle", "--input", f"examples/{name}.json", "--out", rr1
                ],
                "rattle_layout_pdf": [
                    BIN, "export-pdf", "--input", f"examples/{name}.json", "--out", rattle_pdf
                ],
                "rattle_full_bundle": [
                    BIN, "export", "--input", f"examples/{name}.json", "--out", bundle,
                    "--rattle-checker", CHECKER,
                ],
                "typst_compile": [
                    typst, "compile", "--font-path", str(FONTS), str(typ), str(typst_pdf)
                ],
            }
            entry = {}
            for key, cmd in cmds.items():
                before_each = None
                if key == "rattle_full_bundle":
                    before_each = lambda: shutil.rmtree(bundle, ignore_errors=True)
                entry[key] = run_loop(cmd, runs, before_each=before_each)
                if key == "rattle_full_bundle":
                    shutil.rmtree(bundle, ignore_errors=True)
            entry["rss"] = {}
            for key in ["rattle_layout_rr1", "rattle_layout_pdf", "typst_compile"]:
                entry["rss"][key] = run_time_v(cmds[key])
            if rattle_pdf.exists():
                entry["rattle_pdf_pages"] = pdf_pages(rattle_pdf)
                entry["rattle_pdf_bytes"] = rattle_pdf.stat().st_size
            if typst_pdf.exists():
                entry["typst_pdf_pages"] = pdf_pages(typst_pdf)
                entry["typst_pdf_bytes"] = typst_pdf.stat().st_size
            results["documents"][name] = entry

        print("RATTLE_BENCH_JSON_BEGIN")
        print(json.dumps(results, indent=1))
        print("RATTLE_BENCH_JSON_END")
    finally:
        shutil.rmtree(temp, ignore_errors=True)


if __name__ == "__main__":
    main()
