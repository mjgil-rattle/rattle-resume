#!/usr/bin/env python3
"""Time the Rattle PDF emitter on native hardware and report PDF sizes.

Usage: bench_rattle_pdf.py --emitter PATH [--bundle NAME=DIR ...]
Bundle directories must contain plan.json, profile.json and fonts/*.otf.
"""
import argparse
import hashlib
import json
import os
import pathlib
import resource
import statistics
import struct
import subprocess
import tempfile
import time


def load_widths(path):
    data = pathlib.Path(path).read_bytes()
    _, num = struct.unpack(">4sH", data[:6])
    tables = {}
    for i in range(num):
        tag, _, off, length = struct.unpack(">4sIII", data[12 + 16 * i : 12 + 16 * (i + 1)])
        tables[tag] = (off, length)
    hhea = tables[b"hhea"][0]
    num_hmetrics = struct.unpack(">H", data[hhea + 34 : hhea + 36])[0]
    maxp = tables[b"maxp"][0]
    num_glyphs = struct.unpack(">H", data[maxp + 4 : maxp + 6])[0]
    hmtx = tables[b"hmtx"][0]
    advances = [struct.unpack(">H", data[hmtx + 4 * i : hmtx + 4 * i + 2])[0] for i in range(num_hmetrics)]
    while len(advances) < num_glyphs:
        advances.append(advances[-1])
    return advances


class Writer:
    def __init__(self):
        self.out = bytearray()

    def i(self, value):
        self.out.extend(str(int(value)).encode())
        self.out.append(10)

    def b(self, value):
        self.out.append(49 if value else 48)
        self.out.append(10)

    def bytes(self, value):
        self.i(len(value))
        self.out.extend(value)
        self.out.append(10)


def encode_rp1(bundle):
    bundle = pathlib.Path(bundle)
    plan = json.loads((bundle / "plan.json").read_text())
    profile = json.loads((bundle / "profile.json").read_text())
    faces = {"regular": 0, "bold": 1, "italic": 2}
    widths = {
        0: load_widths(bundle / "fonts" / "regular.otf"),
        1: load_widths(bundle / "fonts" / "bold.otf"),
        2: load_widths(bundle / "fonts" / "italic.otf"),
    }
    w = Writer()
    w.out.extend(b"RP1\n")
    w.i(profile["width"])
    w.i(profile["height"])
    w.i(plan["pages"])

    def union_rect(run):
        boxes = []
        for g in run["shape"]["glyphs"]:
            box = g.get("bounds")
            if box is None:
                continue
            rx = run["x"] + g["x"]
            ry = run["y"] + g["y"]
            boxes.append((rx + box["left"], ry + box["top"], rx + box["right"], ry + box["bottom"]))
        if not boxes:
            raise RuntimeError("link has no visible glyphs")
        return (
            min(b[0] for b in boxes),
            min(b[1] for b in boxes),
            max(b[2] for b in boxes),
            max(b[3] for b in boxes),
        )

    def run_record(run):
        shape = run["shape"]
        face = faces[shape["face"]]
        w.i(run["x"])
        w.i(run["y"])
        w.i(face)
        w.i(shape["size"])
        w.bytes(shape["text"].encode("utf-8"))
        glyphs = shape["glyphs"]
        w.i(len(glyphs))
        for g in glyphs:
            gid = g["id"]
            w.i(gid)
            w.i(g["x"])
            w.i(g["y"])
            w.i(g["start"])
            w.i(g["end"])
            w.i(widths[face][gid] if gid < len(widths[face]) else 0)
        link = shape.get("link")
        if link:
            w.b(True)
            l, t, r, b = union_rect(run)
            for v in (l, t, r, b):
                w.i(v)
            w.bytes(link.encode("utf-8"))
        else:
            w.b(False)

    def decos(items):
        w.i(len(items))
        for d in items:
            rect = d["rect"]
            for k in ("left", "top", "right", "bottom"):
                w.i(rect[k])
            w.b(bool(d["circle"]))

    for page in range(plan["pages"]):
        header = [h for h in plan["header"] if h["page"] == page]
        w.i(len(header))
        for h in header:
            w.i(len(h["runs"]))
            for r in h["runs"]:
                run_record(r)
            decos(h.get("rules", []))
        blocks = [b for b in plan["blocks"] if b["page"] == page]
        w.i(len(blocks))
        for b in blocks:
            runs = list(b["prefix"]) + [r for line in b["lines"] for r in line["runs"]] + list(b["right"])
            w.i(len(runs))
            for r in runs:
                run_record(r)
            decos(list(b["markers"]) + list(b["rules"]))
    return bytes(w.out)


ROOT = pathlib.Path(__file__).resolve().parent.parent


def summarize(values):
    return {
        "min_ms": round(min(values) * 1000, 3),
        "median_ms": round(statistics.median(values) * 1000, 3),
        "max_ms": round(max(values) * 1000, 3),
    }


def run_measured(cmd, out_path, runs):
    walls = []
    cpus = []
    digests = set()
    for _ in range(runs):
        before = resource.getrusage(resource.RUSAGE_CHILDREN)
        t0 = time.perf_counter()
        subprocess.run(cmd, cwd=ROOT, capture_output=True, text=True, check=True)
        walls.append(time.perf_counter() - t0)
        after = resource.getrusage(resource.RUSAGE_CHILDREN)
        cpus.append((after.ru_utime - before.ru_utime) + (after.ru_stime - before.ru_stime))
        digests.add(hashlib.sha256(pathlib.Path(out_path).read_bytes()).hexdigest())
    return {
        "runs": runs,
        "wall": summarize(walls),
        "cpu": summarize(cpus),
        "child_maxrss_kb": resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss,
        "deterministic": len(digests) == 1,
        "size_bytes": pathlib.Path(out_path).stat().st_size,
        "sha256": next(iter(digests)),
    }


def run_bundle_measured(prefix, out_dir_fmt, runs):
    walls = []
    cpus = []
    digests = set()
    size = 0
    for i in range(runs):
        out_dir = pathlib.Path(out_dir_fmt.format(i=i))
        subprocess.run(["rm", "-rf", str(out_dir)], check=True)
        before = resource.getrusage(resource.RUSAGE_CHILDREN)
        t0 = time.perf_counter()
        subprocess.run(prefix + ["--out", str(out_dir)], cwd=ROOT, capture_output=True, text=True, check=True)
        walls.append(time.perf_counter() - t0)
        after = resource.getrusage(resource.RUSAGE_CHILDREN)
        cpus.append((after.ru_utime - before.ru_utime) + (after.ru_stime - before.ru_stime))
        pdf = out_dir / "resume.pdf"
        digests.add(hashlib.sha256(pdf.read_bytes()).hexdigest())
        size = pdf.stat().st_size
        subprocess.run(["rm", "-rf", str(out_dir)], check=True)
    return {
        "runs": runs,
        "wall": summarize(walls),
        "cpu": summarize(cpus),
        "child_maxrss_kb": resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss,
        "deterministic": len(digests) == 1,
        "size_bytes": size,
        "sha256": next(iter(digests)),
    }


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--emitter", required=True)
    parser.add_argument("--bundle", action="append", default=[])
    parser.add_argument("--runs", type=int, default=10)
    parser.add_argument("--cli", default=None)
    parser.add_argument("--checker", default=None)
    args = parser.parse_args()
    results = {
        "machine": os.uname().machine,
        "platform": os.uname().sysname,
        "cpu_count": os.cpu_count(),
    }
    with tempfile.TemporaryDirectory(prefix="rattle-pdf-bench-") as temp:
        for spec in args.bundle:
            name, bundle = spec.split("=", 1)
            rp1 = pathlib.Path(temp) / f"{name}.rp1"
            rp1.write_bytes(encode_rp1(bundle))
            fonts = pathlib.Path(bundle) / "fonts"
            out = pathlib.Path(temp) / f"{name}.pdf"
            cmd = [
                args.emitter,
                str(rp1),
                str(out),
                str(fonts / "regular.otf"),
                str(fonts / "bold.otf"),
                str(fonts / "italic.otf"),
            ]
            subprocess.run(cmd, cwd=ROOT, capture_output=True, text=True, check=True)
            results[name] = {
                "emitter": run_measured(cmd, out, args.runs),
            }
            if args.cli:
                input_doc = ROOT / "examples" / f"{name}.json"
                cli_pdf = pathlib.Path(temp) / f"{name}-cli.pdf"
                pdf_cmd = [
                    args.cli,
                    "export-pdf",
                    "--input",
                    str(input_doc),
                    "--out",
                    str(cli_pdf),
                    "--rattle-pdf-emitter",
                    args.emitter,
                ]
                subprocess.run(pdf_cmd, cwd=ROOT, capture_output=True, text=True, check=True)
                results[name]["cli_export_pdf"] = run_measured(pdf_cmd, cli_pdf, args.runs)
                if args.checker:
                    bundle_prefix = [
                        args.cli,
                        "export",
                        "--input",
                        str(input_doc),
                        "--rattle-checker",
                        args.checker,
                        "--rattle-pdf-emitter",
                        args.emitter,
                    ]
                    results[name]["cli_full_bundle"] = run_bundle_measured(
                        bundle_prefix, str(pathlib.Path(temp) / f"{name}-bundle-{{i}}"), args.runs
                    )
    print(json.dumps(results, indent=1))


if __name__ == "__main__":
    main()
