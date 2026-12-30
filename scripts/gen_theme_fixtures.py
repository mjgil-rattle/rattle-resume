#!/usr/bin/env python3
"""Generate the nine schema-v2 theme fixtures in examples/themes/.

Each fixture is a `Document` with a `layout` region tree whose leaf block ids
appear in document order (sidebar ids first, then main ids) so
`resume_model::Document::validate` accepts it.

Usage: python3 scripts/gen_theme_fixtures.py
"""

import copy
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SRC = ROOT / "examples/resume.json"
OUT = ROOT / "examples/themes"

GRID = 4096
# SHA-256 of examples/themes/assets/avatar.png (an 8x8 solid-colour PNG).
AVATAR_SHA256 = "0dc82bc869e541df667251f621f3f79e4638063f50609043e5a3987d92bd7e56"


def pt(n: float) -> int:
    return int(round(n * GRID))


def base_blocks():
    data = json.loads(SRC.read_text())
    return data["blocks"], data["header"]


def by_id(blocks, ids):
    lookup = {b["id"]: b for b in blocks}
    return [copy.deepcopy(lookup[i]) for i in ids]


SIDEBAR_IDS = ["skills", "skill-1", "skill-2", "skill-3", "skill-4",
               "open-source", "oss-1", "oss-2"]
MAIN_IDS = ["education", "edu-school", "edu-degree", "edu-honors", "edu-cert",
            "work", "work-1-company", "work-1-role", "work-1-b1", "work-1-b2",
            "work-1-b3", "work-2-company", "work-2-role", "work-2-b1",
            "work-2-b2", "work-2-b3", "work-3-company", "work-3-role",
            "work-3-b1", "work-3-b2"]

ALL_IDS = SIDEBAR_IDS + MAIN_IDS


def ordered_blocks(blocks, ids):
    return by_id(blocks, ids)


def profile(**over):
    p = {"schema": 2, "max_pages": 2}
    p.update(over)
    return p


def stack(children, name=None):
    node = {"kind": "stack", "children": children}
    if name:
        node["name"] = name
    return node


def blocks_leaf(ids, name=None):
    node = {"kind": "blocks", "ids": list(ids)}
    if name:
        node["name"] = name
    return node


def columns(widths, gutter_pt, children, flow="synchronized", name=None):
    node = {
        "kind": "columns",
        "widths": list(widths),
        "gutter": pt(gutter_pt),
        "flow": flow,
        "children": children,
    }
    if name:
        node["name"] = name
    return node


def single_column_layout(ids):
    return stack([blocks_leaf(ids, "body")])


def two_column_layout(sidebar_ids, main_ids, widths, gutter_pt, flow="synchronized"):
    return stack([
        columns(
            widths,
            gutter_pt,
            [
                stack([blocks_leaf(sidebar_ids)], "sidebar"),
                stack([blocks_leaf(main_ids)], "main"),
            ],
            flow=flow,
        )
    ])


def bleed_header_layout(rows, body_children, band_height_pt=54):
    return stack([
        {
            "kind": "bleed",
            "name": "band",
            "height": pt(band_height_pt),
            "children": [stack(rows)],
        },
        body_children,
    ])


NARROW_SIDEBAR_TEXT = {
    "skill-1": "Rust, TypeScript, Python",
    "skill-2": "PDF generation, font shaping",
    "skill-3": "Cargo, Git, Docker, CI",
    "skill-4": "React, HTML, JSON Schema",
    "oss-1": "rattle-resume layout checker",
    "oss-2": "Starter templates and CLI tools",
}


def narrow_sidebar(blocks):
    """Shorten sidebar bullets so they fit a 25–35% column without shrinking.

    The policy forbids silent shrink, so theme fixtures carry sidebar text
    sized for their declared column width.
    """
    for b in blocks:
        text = NARROW_SIDEBAR_TEXT.get(b["id"])
        if text is not None:
            b["spans"] = [{"text": text}]
            b["label"] = []
    return blocks


NARROW_MAIN_TEXT = {
    "edu-cert": "Professional Engineer License | Jan. 2024",
    "edu-honors": "Example Honors Program | Aug 2018 – May 2022 | GPA 3.9",
    "work-1-b1": "Deterministic layout and PDF export pipelines in Rust.",
    "work-1-b2": "Byte-reproducible output across platforms and releases.",
    "work-1-b3": "Cut document generation from seconds to milliseconds.",
    "work-2-b1": "Formal verification harness for layout predicates.",
    "work-2-b2": "Property-based tests and unsat-core proof certificates.",
    "work-2-b3": "Continuous integration for release-mode export gates.",
    "work-3-b1": "Built a text shaping pipeline over HarfRust and Krilla.",
    "work-3-b2": "Reduced bundle serialization time by half.",
}


def narrow_main(blocks):
    """Shorten main-column text so it fits a 65–75% column without shrinking."""
    for b in blocks:
        text = NARROW_MAIN_TEXT.get(b["id"])
        if text is not None and b["kind"] in ("bullet", "compact"):
            b["spans"] = [{"text": text}]
    return blocks


def fix_keep_next(blocks):
    """The last block may not keep next; a section must keep next."""
    for i, b in enumerate(blocks):
        if b["kind"] == "section":
            b["keep_next"] = True
    blocks[-1]["keep_next"] = False
    return blocks


def has_columns(node):
    if node.get("kind") in ("columns", "row", "grid"):
        return True
    return any(has_columns(c) for c in node.get("children", []))


def make_document(name, blocks_ids, layout, prof, *, header=None, source=None):
    raw_blocks, raw_header = base_blocks()
    blocks = ordered_blocks(raw_blocks, blocks_ids)
    # strip optional page_group to keep fixtures simple and valid
    for b in blocks:
        b.pop("page_group", None)
    if has_columns(layout):
        narrow_sidebar(blocks)
        narrow_main(blocks)
    fix_keep_next(blocks)
    doc = {
        "schema": 2,
        "profile": prof,
        "header": copy.deepcopy(raw_header if header is None else header),
        "blocks": blocks,
        "layout": layout,
    }
    doc.setdefault("source_digest", None)
    if "source_digest" in doc and doc["source_digest"] is None:
        del doc["source_digest"]
    return doc


def build():
    docs = {}

    # classic: single column stack, schema 2, generous margins.
    docs["classic"] = make_document(
        "classic",
        ALL_IDS,
        single_column_layout(ALL_IDS),
        profile(margin=pt(54)),
    )

    # moderncv: left sidebar 30/70, synchronized columns.
    docs["moderncv"] = make_document(
        "moderncv",
        ALL_IDS,
        two_column_layout(SIDEBAR_IDS, MAIN_IDS, [30, 70], 14, "synchronized"),
        profile(margin=pt(40)),
    )

    # sb2nov: classic single column, tight margins.
    docs["sb2nov"] = make_document(
        "sb2nov",
        ALL_IDS,
        single_column_layout(ALL_IDS),
        profile(margin=pt(36)),
    )

    # engineering: sidebar 25/75 synchronized.
    docs["engineering"] = make_document(
        "engineering",
        ALL_IDS,
        two_column_layout(SIDEBAR_IDS, MAIN_IDS, [25, 75], 12, "synchronized"),
        profile(margin=pt(44)),
    )

    # deedy: bleed header band + two columns 35/65.
    band_rows = [
        {"kind": "stack", "name": "band-title", "children": [
            {"kind": "blocks", "ids": ["edu-school"]}
        ]}
    ]
    # The band leaf owns edu-school, so it must come first in document order.
    band_ids = ["edu-school"]
    body_ids = [i for i in ALL_IDS if i not in set(band_ids)]
    all_band = band_ids + body_ids
    docs["deedy"] = make_document(
        "deedy",
        all_band,
        bleed_header_layout(
            band_rows,
            two_column_layout(
                [i for i in SIDEBAR_IDS if i in body_ids],
                [i for i in MAIN_IDS if i in body_ids],
                [35, 65],
                14,
                "synchronized",
            ),
        ),
        profile(margin=pt(40)),
    )

    # modern-deedy: bleed band + two columns 32/68.
    band_rows2 = [
        {"kind": "stack", "name": "band-title", "children": [
            {"kind": "blocks", "ids": ["edu-school"]}
        ]}
    ]
    docs["modern-deedy"] = make_document(
        "modern-deedy",
        all_band,
        bleed_header_layout(
            band_rows2,
            two_column_layout(
                [i for i in SIDEBAR_IDS if i in body_ids],
                [i for i in MAIN_IDS if i in body_ids],
                [32, 68],
                14,
                "synchronized",
            ),
            band_height_pt=48,
        ),
        profile(margin=pt(40)),
    )

    # sidebar: 30/70 synchronized sidebar with a sidebar fill (RTP-12).
    docs["sidebar"] = make_document(
        "sidebar",
        ALL_IDS,
        two_column_layout(SIDEBAR_IDS, MAIN_IDS, [30, 70], 16, "synchronized"),
        profile(margin=pt(42)),
    )
    docs["sidebar"]["decorations"] = [
        {"kind": "fill", "region": "sidebar", "color": "#f2f4f7"}
    ]

    # moderncv: sidebar fill plus an avatar image in the sidebar region (RTP-13).
    docs["moderncv"]["decorations"] = [
        {"kind": "fill", "region": "sidebar", "color": "#eef2f7"},
        {
            "kind": "image",
            "region": "sidebar",
            "asset": "avatar.png",
            "sha256": AVATAR_SHA256,
        },
    ]

    # compact: single column, small margin, small leading.
    docs["compact"] = make_document(
        "compact",
        ALL_IDS,
        single_column_layout(ALL_IDS),
        profile(margin=pt(36), leading=pt(11), block_gap=0, section_gap=pt(4)),
    )

    # academic: single column, no header, wider body.
    docs["academic"] = make_document(
        "academic",
        ALL_IDS,
        single_column_layout(ALL_IDS),
        profile(margin=pt(48), body_size=pt(11), leading=pt(13)),
        header=[],
    )

    return docs


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    docs = build()
    for name, doc in docs.items():
        path = OUT / f"{name}.json"
        path.write_text(json.dumps(doc, indent=2) + "\n")
        print(f"wrote {path}")


if __name__ == "__main__":
    main()
