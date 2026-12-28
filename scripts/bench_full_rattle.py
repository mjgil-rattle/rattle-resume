#!/usr/bin/env python3
"""Full Rattle, Typst, Tectonic and Chromium benchmark for GitHub Actions.

This measures the numbers quoted in docs/BLOG.md on the current host:
clean cargo build/test, the proved checker and CLI (via scripts/bench.py),
Rattle-vs-Typst stages (via scripts/bench_ci.py), Tectonic 0.17.0 and
headless Chromium on the same dummy examples.
"""

from __future__ import annotations

import html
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
BIN = ROOT / "target/release/rattle-resume"
CHECKER = ROOT / "prebuilt/resume_rattle_check-linux-x86_64"
FONTS = ROOT / "assets/fonts"


def parse_time_v(path: Path) -> dict[str, float]:
    text = path.read_text(errors="replace")
    patterns = {
        "user_s": r"User time \(seconds\):\s*([0-9.]+)",
        "sys_s": r"System time \(seconds\):\s*([0-9.]+)",
        "peak_rss_kb": r"Maximum resident set size \(kbytes\):\s*([0-9]+)",
    }
    out = {}
    for key, pattern in patterns.items():
        match = re.search(pattern, text)
        if not match:
            raise RuntimeError(f"could not parse {key} from {path}")
        out[key] = float(match.group(1))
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
            f"stderr:\n{proc.stderr[-5000:]}"
        )
    return {
        "cmd": [str(c) for c in cmd],
        "wall_s": round(wall, 4),
        "cpu_s": round(parsed["user_s"] + parsed["sys_s"], 4),
        "user_s": round(parsed["user_s"], 4),
        "sys_s": round(parsed["sys_s"], 4),
        "peak_rss_kb": parsed["peak_rss_kb"],
        "stdout_tail": proc.stdout[-2000:],
        "stdout_all": proc.stdout[-200000:],
        "stderr_tail": proc.stderr[-1000:],
    }


def wait4_once(cmd, cwd=ROOT, env=None):
    base_env = dict(os.environ)
    if env:
        base_env.update(env)
    t0 = time.perf_counter()
    proc = subprocess.Popen(
        [str(c) for c in cmd],
        cwd=cwd,
        env=base_env,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    _, status, usage = os.wait4(proc.pid, 0)
    wall = time.perf_counter() - t0
    rc = os.waitstatus_to_exitcode(status)
    proc.returncode = rc
    return {
        "rc": rc,
        "wall_s": round(wall, 4),
        "cpu_s": round(usage.ru_utime + usage.ru_stime, 4),
        "peak_rss_kb": usage.ru_maxrss,
    }


def summarize(runs: list[dict]) -> dict:
    def stat(key):
        values = [run[key] for run in runs]
        return {
            "min": round(min(values), 4),
            "median": round(statistics.median(values), 4),
            "max": round(max(values), 4),
        }

    return {
        "runs": runs,
        "min": {k: stat(k)["min"] for k in ["wall_s", "cpu_s", "peak_rss_kb"]},
        "median": {k: stat(k)["median"] for k in ["wall_s", "cpu_s", "peak_rss_kb"]},
        "max": {k: stat(k)["max"] for k in ["wall_s", "cpu_s", "peak_rss_kb"]},
        "minmax": {k: stat(k) for k in ["wall_s", "cpu_s", "peak_rss_kb"]},
    }


def version_of(cmd):
    try:
        return subprocess.run(cmd, text=True, capture_output=True).stdout.strip()
    except Exception as exc:  # pragma: no cover
        return f"error: {exc}"


def pdf_pages(path: Path):
    proc = subprocess.run(
        ["pdfinfo", str(path)], text=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE
    )
    match = re.search(r"^Pages:\s+(\d+)", proc.stdout, re.M)
    return int(match.group(1)) if match else None


def spans_text(spans) -> str:
    return "".join(span.get("text", "") for span in (spans or []))


def tex_escape(text: str) -> str:
    for old, new in [
        ("\\", r"\textbackslash{}"),
        ("&", r"\&"),
        ("%", r"\%"),
        ("$", r"\$"),
        ("#", r"\#"),
        ("_", r"\_"),
        ("{", r"\{"),
        ("}", r"\}"),
        ("~", r"\textasciitilde{}"),
        ("^", r"\textasciicircum{}"),
    ]:
        text = text.replace(old, new)
    return text


def make_tex(doc: dict) -> str:
    out = [
        r"\documentclass[10pt]{article}",
        r"\usepackage[margin=0.5in]{geometry}",
        r"\pagestyle{empty}",
        r"\setlength{\parindent}{0pt}",
        r"\begin{document}",
    ]
    for cell in doc.get("header") or []:
        for line in cell.get("lines", []):
            out.append(tex_escape(spans_text(line)) + r"\\")
    for block in doc["blocks"]:
        kind = block["kind"]
        body = spans_text(block.get("spans", []))
        if kind == "section":
            out.append(r"\vspace{4pt}\textbf{" + tex_escape(body) + r"}\par")
        else:
            label = spans_text(block.get("label", []))
            right = spans_text(block.get("right", []))
            left = tex_escape((label + " " + body).strip())
            if right:
                out.append(
                    r"\noindent " + left + r"\hfill " + tex_escape(right) + r"\par"
                )
            else:
                out.append(r"\noindent " + left + r"\par")
    out.append(r"\end{document}")
    return "\n".join(out) + "\n"


def make_html(doc: dict) -> str:
    def hspans(spans) -> str:
        out = []
        for span in spans or []:
            text = html.escape(span.get("text", ""))
            face = span.get("face", "regular")
            style = []
            if face == "bold":
                style.append("font-weight:700")
            elif face == "italic":
                style.append("font-style:italic")
            if span.get("small"):
                style.append("font-size:9pt")
            if span.get("small_caps"):
                style.append("font-variant:small-caps")
            link = span.get("link")
            if link:
                text = f'<a href="{html.escape(link)}">{text}</a>'
            if style:
                text = f'<span style="{";".join(style)}">{text}</span>'
            out.append(text)
        return "".join(out)

    font_url = lambda name: (FONTS / name).as_uri()
    parts = [
        "<!doctype html><html><head><meta charset='utf-8'><style>",
        "@font-face{font-family:'Linux Libertine O';font-weight:400;"
        f"src:url('{font_url('regular.otf')}') format('opentype');}}",
        "@font-face{font-family:'Linux Libertine O';font-weight:700;"
        f"src:url('{font_url('bold.otf')}') format('opentype');}}",
        "@font-face{font-family:'Linux Libertine O';font-style:italic;"
        f"src:url('{font_url('italic.otf')}') format('opentype');}}",
        "@page{size:letter;margin:0.5in}",
        "body{margin:0;font-family:'Linux Libertine O',serif;font-size:10pt;"
        "line-height:1.2}",
        "header{display:grid;grid-template-columns:1fr 1fr 1fr;gap:4pt;"
        "margin-bottom:4pt}",
        ".header-center{text-align:center}.header-right{text-align:right}",
        "section{margin:4pt 0 0}.row{display:flex;justify-content:space-between}",
        ".bullet{margin-left:10pt}.bullet:before{content:'• '}",
        "p{margin:0}",
        "</style></head><body>",
    ]
    header = doc.get("header") or []
    if header:
        cells = []
        for index, cell in enumerate(header[:3]):
            rows = "<br>".join(hspans(line) for line in cell.get("lines", []))
            cls = ["header-left", "header-center", "header-right"][index]
            cells.append(f"<div class='{cls}'>{rows}</div>")
        parts.append("<header>" + "".join(cells) + "</header>")
    for block in doc["blocks"]:
        kind = block["kind"]
        if kind == "section":
            parts.append(f"<section><b>{hspans(block.get('spans', []))}</b></section>")
        elif kind == "row":
            parts.append(
                "<div class='row'><span>"
                + hspans(block.get("label", []))
                + " "
                + hspans(block.get("spans", []))
                + "</span><span>"
                + hspans(block.get("right", []))
                + "</span></div>"
            )
        elif kind == "bullet":
            parts.append(
                "<div class='bullet'>"
                + hspans(block.get("label", []))
                + " "
                + hspans(block.get("spans", []))
                + "</div>"
            )
        else:
            parts.append("<p>" + hspans(block.get("spans", [])) + "</p>")
    parts.append("</body></html>")
    return "\n".join(parts)


def find_chrome():
    for name in [
        "chromium",
        "chromium-browser",
        "google-chrome",
        "google-chrome-stable",
        "chrome",
    ]:
        path = shutil.which(name)
        if path:
            return path
    for path in [
        "/usr/bin/google-chrome",
        "/usr/bin/chromium",
        "/usr/bin/chromium-browser",
        "/opt/google/chrome/chrome",
    ]:
        if Path(path).exists():
            return path
    return None


def run_node_command(cmd, runs=5, cwd=ROOT, env=None, before=None, verify=None):
    results = []
    for index in range(runs):
        if before:
            before(index)
        result = wait4_once(cmd, cwd=cwd, env=env)
        if result["rc"] != 0:
            raise RuntimeError(f"command failed rc={result['rc']}: {cmd}")
        if verify and not verify():
            raise RuntimeError(f"expected output missing after {cmd}")
        results.append(result)
    return summarize(results)


def main() -> int:
    if not Path("/usr/bin/time").exists():
        sys.exit("/usr/bin/time is required")
    if not BIN.is_file():
        sys.exit(f"missing {BIN}")

    results: dict = {
        "runner": {
            "uname": version_of(["uname", "-a"]),
            "machine": platform.machine(),
            "cpu_count": os.cpu_count(),
            "rustc": version_of(["rustc", "--version"]),
            "cargo": version_of(["cargo", "--version"]),
            "typst": version_of(["typst", "--version"]),
            "tectonic": version_of(["tectonic", "--version"]),
        }
    }

    # Clean build and test timings on this runner. Use a temporary target
    # directory so the workflow's earlier build does not make this incremental.
    cargo_tmp = Path(tempfile.mkdtemp(prefix="bench-cargo-target-"))
    cargo_env = {"CARGO_TARGET_DIR": str(cargo_tmp / "target")}
    try:
        build = run_time_v(
            ["cargo", "build", "--release", "--locked"],
            env=cargo_env,
            timeout=900,
            label="cargo build",
        )
        tests = run_time_v(
            ["cargo", "test", "--release", "--locked"],
            env=cargo_env,
            timeout=900,
            label="cargo test",
        )
    finally:
        shutil.rmtree(cargo_tmp, ignore_errors=True)
    tests_output = tests.pop("stdout_all", "")
    build.pop("stdout_all", None)
    passed = sum(
        int(m.group(1))
        for m in re.finditer(r"test result: ok\. (\d+) passed", tests_output)
    )
    results["cargo_build_release"] = build
    results["cargo_test_release"] = tests
    results["cargo_test_passed"] = passed

    # Existing native script: checker 20-run loops, CLI checks, exports, RSS.
    proc = subprocess.run(
        [sys.executable, "scripts/bench.py"],
        cwd=ROOT,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
    )
    if proc.returncode != 0:
        raise RuntimeError(f"bench.py failed:\n{proc.stderr[-3000:]}")
    results["native_bench"] = json.loads(proc.stdout)

    # Same-host Rattle vs Typst stage benchmark.
    proc = subprocess.run(
        [sys.executable, "scripts/bench_ci.py"],
        cwd=ROOT,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
    )
    if proc.returncode != 0:
        raise RuntimeError(f"bench_ci.py failed:\n{proc.stderr[-3000:]}")
    match = re.search(
        r"RATTLE_BENCH_JSON_BEGIN\s*(\{.*\})\s*RATTLE_BENCH_JSON_END",
        proc.stdout,
        re.S,
    )
    if not match:
        raise RuntimeError("bench_ci.py did not emit JSON markers")
    results["typst_bench"] = json.loads(match.group(1))

    # Tectonic 0.17.0 (XeTeX LaTeX) warm-cache timings.
    tectonic = shutil.which("tectonic")
    if not tectonic:
        results["tectonic"] = {"error": "tectonic not found on PATH"}
    else:
        temp = Path(tempfile.mkdtemp(prefix="bench-tectonic-"))
        try:
            for name in ["resume", "cv"]:
                doc = json.loads((ROOT / f"examples/{name}.json").read_text())
                (temp / f"{name}.tex").write_text(make_tex(doc))
            cache = temp / "cache"
            cache.mkdir()
            env = {"TECTONIC_CACHE_DIR": str(cache)}
            warm = run_time_v(
                [tectonic, "-X", "compile", "resume.tex"],
                cwd=temp,
                env=env,
                timeout=300,
                label="tectonic warm",
            )
            docs = {}
            for name in ["resume", "cv"]:
                out_pdf = temp / f"{name}.pdf"
                if out_pdf.exists():
                    out_pdf.unlink()
                stats = run_node_command(
                    [tectonic, "-X", "compile", f"{name}.tex"],
                    runs=5,
                    cwd=temp,
                    env=env,
                    verify=lambda p=out_pdf: p.exists(),
                )
                stats["pdf_bytes"] = out_pdf.stat().st_size
                stats["pdf_pages"] = pdf_pages(out_pdf)
                docs[name] = stats
            results["tectonic"] = {
                "version": version_of([tectonic, "--version"]),
                "warm_first_compile": warm,
                "cache_bytes": sum(p.stat().st_size for p in cache.rglob("*") if p.is_file()),
                "documents": docs,
            }
        except Exception as exc:
            results["tectonic"] = {"error": str(exc)}
        finally:
            shutil.rmtree(temp, ignore_errors=True)

    # Headless Chromium (cold, fresh profile) timings.
    chrome = find_chrome()
    if not chrome:
        results["chromium"] = {"error": "no chromium/chrome binary found"}
    else:
        temp = Path(tempfile.mkdtemp(prefix="bench-chromium-"))
        try:
            for name in ["resume", "cv"]:
                doc = json.loads((ROOT / f"examples/{name}.json").read_text())
                (temp / f"{name}.html").write_text(make_html(doc))
            flags = ["--headless", "--no-sandbox", "--disable-gpu"]
            # Probe the flags once with an isolated profile.
            probe_profile = temp / "probe-profile"
            probe_pdf = temp / "probe.pdf"
            probe = subprocess.run(
                [
                    chrome,
                    *flags,
                    f"--user-data-dir={probe_profile}",
                    f"--print-to-pdf={probe_pdf}",
                    (temp / "resume.html").as_uri(),
                ],
                text=True,
                capture_output=True,
                timeout=120,
            )
            if probe.returncode != 0 or not probe_pdf.exists():
                flags = ["--headless=new", "--no-sandbox", "--disable-gpu"]
            shutil.rmtree(probe_profile, ignore_errors=True)

            docs = {}
            for name in ["resume", "cv"]:
                commands = []
                outputs = []
                profiles = []
                for index in range(3):
                    profile = temp / f"profile-{name}-{index}"
                    output = temp / f"{name}-{index}.pdf"
                    profiles.append(profile)
                    outputs.append(output)
                    commands.append(
                        [
                            chrome,
                            *flags,
                            f"--user-data-dir={profile}",
                            f"--print-to-pdf={output}",
                            (temp / f"{name}.html").as_uri(),
                        ]
                    )
                runs = []
                for index, cmd in enumerate(commands):
                    shutil.rmtree(profiles[index], ignore_errors=True)
                    result = wait4_once(cmd, cwd=temp)
                    if result["rc"] != 0 or not outputs[index].exists():
                        raise RuntimeError(
                            f"chromium failed rc={result['rc']} flags={flags}"
                        )
                    runs.append(result)
                    shutil.rmtree(profiles[index], ignore_errors=True)
                stats = summarize(runs)
                stats["pdf_bytes"] = outputs[-1].stat().st_size
                stats["pdf_pages"] = pdf_pages(outputs[-1])
                docs[name] = stats
            results["chromium"] = {
                "binary": chrome,
                "version": version_of([chrome, "--version"]),
                "flags": flags,
                "documents": docs,
            }
        except Exception as exc:
            results["chromium"] = {"error": str(exc)}
        finally:
            shutil.rmtree(temp, ignore_errors=True)

    print("RATTLE_FULL_BENCH_JSON_BEGIN")
    print(json.dumps(results, indent=2))
    print("RATTLE_FULL_BENCH_JSON_END")
    return 0


if __name__ == "__main__":
    sys.exit(main())
