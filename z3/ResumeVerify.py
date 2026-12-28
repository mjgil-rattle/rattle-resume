#!/usr/bin/env python3
"""Z3 formalization of the resume layout acceptance checker.

This is a third, independent encoding of the policy formalized in
``lean/ResumeVerify`` and implemented in ``resume-rattle``.  The datatypes,
specification predicates, and checker mirror the Lean definitions.  Z3 proves
the general soundness theorem and the closed regression checks from
``lean/Tests.lean``.

Requires the Python ``z3-solver`` package (see ``requirements.txt``).
"""

from __future__ import annotations

import argparse
import functools
import itertools
import sys
from typing import Callable, Iterable, Sequence

try:
    import z3
except ImportError as exc:  # pragma: no cover - exercised when dependency is absent
    raise SystemExit(
        "z3-solver is required: python3 -m pip install -r z3/requirements.txt"
    ) from exc

# ---------------------------------------------------------------------------
# Datatypes.  Lean `Nat` fields are represented by SMT `Int`; all inputs and
# list lengths are non-negative, matching the RR1/Rust/Lean model.
# ---------------------------------------------------------------------------


def _datatype(name: str, constructors: Sequence[tuple[str, Sequence[tuple[str, object]]]]):
    datatype = z3.Datatype(name)
    for constructor, fields in constructors:
        datatype.declare(constructor, *fields)
    return datatype.create()


Box = _datatype(
    "Box",
    [
        (
            "mk_box",
            [
                ("left", z3.IntSort()),
                ("top", z3.IntSort()),
                ("right", z3.IntSort()),
                ("bottom", z3.IntSort()),
            ],
        )
    ],
)

SourceByte = _datatype(
    "SourceByte",
    [
        (
            "mk_source",
            [
                ("byte", z3.IntSort()),
                ("face", z3.IntSort()),
                ("small", z3.BoolSort()),
                ("small_caps", z3.BoolSort()),
            ],
        )
    ],
)

OptBox = _datatype(
    "OptBox",
    [
        ("no_box", []),
        ("some_box", [("box_value", Box)]),
    ],
)

OptInt = _datatype(
    "OptInt",
    [
        ("no_int", []),
        ("some_int", [("int_value", z3.IntSort())]),
    ],
)

Glyph = _datatype(
    "Glyph",
    [
        (
            "mk_glyph",
            [
                ("id", z3.IntSort()),
                ("first", z3.IntSort()),
                ("last", z3.IntSort()),
                ("x", z3.IntSort()),
                ("y", z3.IntSort()),
                ("units", OptBox),
            ],
        )
    ],
)

SeqGlyph = z3.SeqSort(Glyph)

Run = _datatype(
    "Run",
    [
        (
            "mk_run",
            [
                ("x", z3.IntSort()),
                ("y", z3.IntSort()),
                ("face", z3.IntSort()),
                ("size", z3.IntSort()),
                ("advance", z3.IntSort()),
                ("bytes", z3.SeqSort(z3.IntSort())),
                ("glyphs", SeqGlyph),
                ("small", z3.BoolSort()),
                ("small_caps", z3.BoolSort()),
            ],
        )
    ],
)

SeqRun = z3.SeqSort(Run)

Line = _datatype(
    "Line",
    [
        (
            "mk_line",
            [
                ("first", z3.IntSort()),
                ("last", z3.IntSort()),
                ("origin", z3.IntSort()),
                ("baseline", z3.IntSort()),
                ("runs", SeqRun),
            ],
        )
    ],
)

SeqLine = z3.SeqSort(Line)

SeqSourceByte = z3.SeqSort(SourceByte)

Spec = _datatype(
    "Spec",
    [
        (
            "mk_spec",
            [
                ("id", z3.StringSort()),
                ("kind", z3.IntSort()),
                ("body", SeqSourceByte),
                ("label", SeqSourceByte),
                ("right", SeqSourceByte),
                ("required", z3.SeqSort(z3.IntSort())),
                ("min_lines", z3.IntSort()),
                ("max_lines", z3.IntSort()),
                ("keep_next", z3.BoolSort()),
                ("paragraph_before", z3.BoolSort()),
                ("space_after", z3.IntSort()),
                ("page_group", z3.StringSort()),
            ],
        )
    ],
)

SeqSpec = z3.SeqSort(Spec)
SeqBox = z3.SeqSort(Box)

Block = _datatype(
    "Block",
    [
        (
            "mk_block",
            [
                ("spec", Spec),
                ("id", z3.StringSort()),
                ("page", z3.IntSort()),
                ("region", Box),
                ("lines", SeqLine),
                ("label_runs", SeqRun),
                ("right", SeqRun),
                ("markers", SeqBox),
                ("rules", SeqBox),
            ],
        )
    ],
)

SeqBlock = z3.SeqSort(Block)

Profile = _datatype(
    "Profile",
    [
        (
            "mk_profile",
            [
                ("width", z3.IntSort()),
                ("height", z3.IntSort()),
                ("margin", z3.IntSort()),
                ("body_size", z3.IntSort()),
                ("heading_size", z3.IntSort()),
                ("leading", z3.IntSort()),
                ("block_gap", z3.IntSort()),
                ("section_gap", z3.IntSort()),
                ("row_gap", z3.IntSort()),
                ("header_height", z3.IntSort()),
                ("header_leading", z3.IntSort()),
                ("repeat_header", z3.BoolSort()),
                ("indent", z3.IntSort()),
                ("marker_width", z3.IntSort()),
                ("marker_gap", z3.IntSort()),
                ("label_gap", z3.IntSort()),
                ("max_pages", z3.IntSort()),
                ("vertical_margin", z3.IntSort()),
                ("line_ascent", OptInt),
                ("line_descent", OptInt),
                ("header_baseline", z3.IntSort()),
                ("paragraph_gap", z3.IntSort()),
                ("section_tail", z3.IntSort()),
                ("left_inset", z3.IntSort()),
                ("right_inset", z3.IntSort()),
                ("rule_offset", z3.IntSort()),
                ("rule_thickness", z3.IntSort()),
                ("header_rule", OptInt),
                ("header_rule_thickness", z3.IntSort()),
            ],
        )
    ],
)

HeaderSpec = _datatype(
    "HeaderSpec",
    [
        (
            "mk_header_spec",
            [
                ("cell", z3.IntSort()),
                ("line", z3.IntSort()),
                ("source", SeqSourceByte),
            ],
        )
    ],
)

SeqHeaderSpec = z3.SeqSort(HeaderSpec)

HeaderLine = _datatype(
    "HeaderLine",
    [
        (
            "mk_header_line",
            [
                ("spec_index", z3.IntSort()),
                ("page", z3.IntSort()),
                ("cell", z3.IntSort()),
                ("line", z3.IntSort()),
                ("region", Box),
                ("runs", SeqRun),
                ("rules", SeqBox),
            ],
        )
    ],
)

SeqHeaderLine = z3.SeqSort(HeaderLine)

Input = _datatype(
    "Input",
    [
        (
            "mk_input",
            [
                ("profile", Profile),
                ("pages", z3.IntSort()),
                ("expected", SeqSpec),
                ("blocks", SeqBlock),
                ("header_specs", SeqHeaderSpec),
                ("header", SeqHeaderLine),
            ],
        )
    ],
)

SeqString = z3.SeqSort(z3.StringSort())

# ---------------------------------------------------------------------------
# SMT sequence helpers.  Z3 constructs sequences but the Python API does not
# expose `seq.nth`; this small wrapper returns a typed expression.
# ---------------------------------------------------------------------------

from z3.z3core import Z3_BOOL_SORT, Z3_INT_SORT, Z3_mk_seq_nth  # noqa: E402


def _nth(sequence, index):
    if isinstance(index, int):
        index = z3.IntVal(index)
    ast = Z3_mk_seq_nth(sequence.ctx_ref(), sequence.as_ast(), index.as_ast())
    basis_kind = sequence.sort().basis().kind()
    if basis_kind == Z3_INT_SORT:
        return z3.ArithRef(ast, sequence.ctx)
    if basis_kind == Z3_BOOL_SORT:
        return z3.BoolRef(ast, sequence.ctx)
    return z3.ExprRef(ast, sequence.ctx)


def _len(sequence):
    return z3.Length(sequence)


def _empty(sort_or_sequence):
    sort = sort_or_sequence
    # z3py represents StringSort as a SeqSortRef too; a list of strings must
    # wrap it in a Seq sort rather than treating it as the string itself.
    if str(sort) == "String" or not isinstance(sort, z3.SeqSortRef):
        sort = z3.SeqSort(sort)
    return z3.Empty(sort)


def _extract(sequence, offset, length):
    return z3.Extract(sequence, offset, length)


def _unit(element):
    return z3.Unit(element)


def _concat(*sequences):
    if len(sequences) == 1:
        return sequences[0]
    return z3.Concat(*sequences)


def _all_of(parts):
    parts = list(parts)
    return z3.And(*parts) if parts else z3.BoolVal(True)


def _any_of(parts):
    parts = list(parts)
    return z3.Or(*parts) if parts else z3.BoolVal(False)


def _min(a, b):
    return z3.If(a <= b, a, b)


def _max(a, b):
    return z3.If(a <= b, b, a)


_quantifier_counter = itertools.count(1)


def _fresh_int(prefix: str = "i"):
    return z3.Int(f"{prefix}_{next(_quantifier_counter)}")


def _for_all_in(sequence, body: Callable[[object, object], object]):
    """For every index i in [0, len(sequence)), return body(nth, i)."""
    i = _fresh_int("idx")
    return z3.ForAll(
        [i],
        z3.Implies(
            z3.And(0 <= i, i < _len(sequence)),
            body(_nth(sequence, i), i),
        ),
    )


def _for_all_pairs(sequence, body: Callable[[object, object], object]):
    """For every adjacent pair (x, y) in sequence.zip(sequence.tail)."""
    i = _fresh_int("pair")
    return z3.ForAll(
        [i],
        z3.Implies(
            z3.And(0 <= i, i + 1 < _len(sequence)),
            body(_nth(sequence, i), _nth(sequence, i + 1)),
        ),
    )


def _for_all_idx(sequence, body: Callable[[object, object], object]):
    """For every pair (value, Nat index) in sequence.zipIdx."""
    return _for_all_in(sequence, body)


def _exists_in(sequence, body: Callable[[object], object]):
    i = _fresh_int("exists")
    x = _nth(sequence, i)
    return z3.Exists(
        [i],
        z3.And(0 <= i, i < _len(sequence), body(x)),
    )


def _pairwise_distinct(sequence, key: Callable[[object], object]):
    i = _fresh_int("left")
    j = _fresh_int("right")
    xi = _nth(sequence, i)
    xj = _nth(sequence, j)
    return z3.ForAll(
        [i, j],
        z3.Implies(
            z3.And(0 <= i, i < j, j < _len(sequence)),
            key(xi) != key(xj),
        ),
    )


def _nat_sub(a, b):
    # Lean Nat subtraction truncates at zero.
    return z3.If(a >= b, a - b, z3.IntVal(0))


def _seq_of(element_sort, elements: Iterable):
    items = list(elements)
    if not items:
        return z3.Empty(z3.SeqSort(element_sort))
    if len(items) == 1:
        return z3.Unit(items[0])
    return z3.Concat(*[z3.Unit(item) for item in items])


# ---------------------------------------------------------------------------
# Specification predicates (mirroring lean/ResumeVerify/{Geometry,Coverage,Policy}.lean)
# ---------------------------------------------------------------------------

MIN_MARGIN = 147456


def inside(outer, inner):
    return _all_of(
        [
            Box.left(outer) <= Box.left(inner),
            Box.top(outer) <= Box.top(inner),
            Box.right(inner) <= Box.right(outer),
            Box.bottom(inner) <= Box.bottom(outer),
            Box.left(inner) <= Box.right(inner),
            Box.top(inner) <= Box.bottom(inner),
        ]
    )


def glyph_box(run, glyph, bounds):
    x = Run.x(run) + Glyph.x(glyph)
    y = Run.y(run) + Glyph.y(glyph)
    size = Run.size(run)
    left = x + (Box.left(bounds) * size) / 1000 - 2
    top = y + (Box.top(bounds) * size) / 1000 - 2
    right = x - ((0 - Box.right(bounds)) * size) / 1000 + 2
    bottom = y - ((0 - Box.bottom(bounds)) * size) / 1000 + 2
    return Box.mk_box(left, top, right, bottom)


def glyph_fits(region, run, glyph):
    units = Glyph.units(glyph)
    return z3.If(
        OptBox.is_no_box(units),
        z3.BoolVal(True),
        inside(region, glyph_box(run, glyph, OptBox.box_value(units))),
    )


_cluster_chain_fn = z3.RecFunction("cluster_chain", SeqGlyph, z3.BoolSort())
_cluster_chain_gs = z3.Const("cluster_chain_gs", SeqGlyph)
_cc_len = _len(_cluster_chain_gs)
_cc_a = _nth(_cluster_chain_gs, 0)
_cc_b = _nth(_cluster_chain_gs, 1)
z3.RecAddDefinition(
    _cluster_chain_fn,
    _cluster_chain_gs,
    z3.If(
        _cc_len <= 1,
        z3.BoolVal(True),
        z3.And(
            _any_of(
                [
                    z3.And(
                        Glyph.first(_cc_a) == Glyph.first(_cc_b),
                        Glyph.last(_cc_a) == Glyph.last(_cc_b),
                    ),
                    Glyph.last(_cc_a) == Glyph.first(_cc_b),
                ]
            ),
            _cluster_chain_fn(_extract(_cluster_chain_gs, 1, _cc_len - 1)),
        ),
    ),
)


def cluster_chain(glyphs):
    return _cluster_chain_fn(glyphs)


def run_valid(region, run):
    bytes_ = Run.bytes(run)
    glyphs = Run.glyphs(run)
    glyph_ok = _for_all_in(
        glyphs,
        lambda glyph, _i: _all_of(
            [
                0 < Glyph.id(glyph),
                Glyph.first(glyph) < Glyph.last(glyph),
                Glyph.last(glyph) <= _len(bytes_),
                glyph_fits(region, run, glyph),
            ]
        ),
    )
    return _all_of(
        [
            Run.face(run) < 3,
            32768 <= Run.size(run),
            Run.size(run) <= 147456,
            0 <= Run.advance(run),
            Box.left(region) <= Run.x(run),
            Run.x(run) + Run.advance(run) <= Box.right(region),
            0 < _len(bytes_),
            0 < _len(glyphs),
            _len(glyphs) > 0,
            Glyph.first(_nth(glyphs, 0)) == 0,
            _len(glyphs) > 0,
            Glyph.last(_nth(glyphs, _len(glyphs) - 1)) == _len(bytes_),
            cluster_chain(glyphs),
            _for_all_in(bytes_, lambda byte, _i: byte < 256),
            glyph_ok,
        ]
    )


def runs_valid(region, runs):
    return _for_all_in(runs, lambda run, _i: run_valid(region, run))


def linked_runs(runs):
    return _for_all_pairs(
        runs,
        lambda a, b: z3.And(
            Run.x(b) == Run.x(a) + Run.advance(a),
            Run.y(b) == Run.y(a),
        ),
    )


def line_valid(region, line):
    runs = Line.runs(line)
    return _all_of(
        [
            0 < _len(runs),
            _len(runs) > 0,
            Run.x(_nth(runs, 0)) == Line.origin(line),
            _for_all_in(runs, lambda run, _i: Run.y(run) == Line.baseline(line)),
            linked_runs(runs),
            runs_valid(region, runs),
        ]
    )


def _fold_glyph_top_fn():
    r = z3.Const("r_top", Run)
    acc = z3.Const("acc_top", z3.IntSort())
    gs = z3.Const("gs_top", SeqGlyph)
    g0 = _nth(gs, 0)
    units = Glyph.units(g0)
    step = z3.If(
        OptBox.is_no_box(units),
        acc,
        _min(acc, Box.top(glyph_box(r, g0, OptBox.box_value(units)))),
    )
    fn = z3.RecFunction("fold_glyph_top", Run, z3.IntSort(), SeqGlyph, z3.IntSort())
    z3.RecAddDefinition(
        fn,
        [r, acc, gs],
        z3.If(
            _len(gs) == 0,
            acc,
            fn(r, step, _extract(gs, 1, _len(gs) - 1)),
        ),
    )
    return fn


_fold_glyph_top_fn = _fold_glyph_top_fn()


def _fold_glyph_bottom_fn():
    r = z3.Const("r_bottom", Run)
    acc = z3.Const("acc_bottom", z3.IntSort())
    gs = z3.Const("gs_bottom", SeqGlyph)
    g0 = _nth(gs, 0)
    units = Glyph.units(g0)
    step = z3.If(
        OptBox.is_no_box(units),
        acc,
        _max(acc, Box.bottom(glyph_box(r, g0, OptBox.box_value(units)))),
    )
    fn = z3.RecFunction("fold_glyph_bottom", Run, z3.IntSort(), SeqGlyph, z3.IntSort())
    z3.RecAddDefinition(
        fn,
        [r, acc, gs],
        z3.If(
            _len(gs) == 0,
            acc,
            fn(r, step, _extract(gs, 1, _len(gs) - 1)),
        ),
    )
    return fn


_fold_glyph_bottom_fn = _fold_glyph_bottom_fn()


def _fold_glyph_left_fn():
    r = z3.Const("r_left", Run)
    acc = z3.Const("acc_left", z3.IntSort())
    gs = z3.Const("gs_left", SeqGlyph)
    g0 = _nth(gs, 0)
    units = Glyph.units(g0)
    step = z3.If(
        OptBox.is_no_box(units),
        acc,
        _min(acc, Box.left(glyph_box(r, g0, OptBox.box_value(units)))),
    )
    fn = z3.RecFunction("fold_glyph_left", Run, z3.IntSort(), SeqGlyph, z3.IntSort())
    z3.RecAddDefinition(
        fn,
        [r, acc, gs],
        z3.If(
            _len(gs) == 0,
            acc,
            fn(r, step, _extract(gs, 1, _len(gs) - 1)),
        ),
    )
    return fn


_fold_glyph_left_fn = _fold_glyph_left_fn()


def _fold_glyph_right_fn():
    r = z3.Const("r_right", Run)
    acc = z3.Const("acc_right", z3.IntSort())
    gs = z3.Const("gs_right", SeqGlyph)
    g0 = _nth(gs, 0)
    units = Glyph.units(g0)
    step = z3.If(
        OptBox.is_no_box(units),
        acc,
        _max(acc, Box.right(glyph_box(r, g0, OptBox.box_value(units)))),
    )
    fn = z3.RecFunction("fold_glyph_right", Run, z3.IntSort(), SeqGlyph, z3.IntSort())
    z3.RecAddDefinition(
        fn,
        [r, acc, gs],
        z3.If(
            _len(gs) == 0,
            acc,
            fn(r, step, _extract(gs, 1, _len(gs) - 1)),
        ),
    )
    return fn


_fold_glyph_right_fn = _fold_glyph_right_fn()

_runs_top = z3.RecFunction("runs_top", SeqRun, z3.IntSort(), z3.IntSort())
_runs_top_rs = z3.Const("runs_top_rs", SeqRun)
_runs_top_fb = z3.Const("runs_top_fb", z3.IntSort())
_runs_top_head = _nth(_runs_top_rs, 0)
z3.RecAddDefinition(
    _runs_top,
    [_runs_top_rs, _runs_top_fb],
    z3.If(
        _len(_runs_top_rs) == 0,
        _runs_top_fb,
        _runs_top(
            _extract(_runs_top_rs, 1, _len(_runs_top_rs) - 1),
            _fold_glyph_top_fn(_runs_top_head, _runs_top_fb, Run.glyphs(_runs_top_head)),
        ),
    ),
)

_runs_bottom = z3.RecFunction("runs_bottom", SeqRun, z3.IntSort(), z3.IntSort())
_runs_bottom_rs = z3.Const("runs_bottom_rs", SeqRun)
_runs_bottom_fb = z3.Const("runs_bottom_fb", z3.IntSort())
_runs_bottom_head = _nth(_runs_bottom_rs, 0)
z3.RecAddDefinition(
    _runs_bottom,
    [_runs_bottom_rs, _runs_bottom_fb],
    z3.If(
        _len(_runs_bottom_rs) == 0,
        _runs_bottom_fb,
        _runs_bottom(
            _extract(_runs_bottom_rs, 1, _len(_runs_bottom_rs) - 1),
            _fold_glyph_bottom_fn(
                _runs_bottom_head,
                _runs_bottom_fb,
                Run.glyphs(_runs_bottom_head),
            ),
        ),
    ),
)


def runs_top(runs, fallback):
    return _runs_top(runs, fallback)


def runs_bottom(runs, fallback):
    return _runs_bottom(runs, fallback)


def lines_separated(lines):
    return _for_all_pairs(
        lines,
        lambda a, b: runs_bottom(Line.runs(a), Line.baseline(a))
        <= runs_top(Line.runs(b), Line.baseline(b)),
    )


# Coverage.lean --------------------------------------------------------------


_source_bytes = z3.RecFunction(
    "source_bytes", z3.SeqSort(z3.IntSort()), z3.IntSort(), z3.BoolSort(), z3.BoolSort(), SeqSourceByte
)
_sb_bytes = z3.Const("sb_bytes", z3.SeqSort(z3.IntSort()))
_sb_face = z3.Const("sb_face", z3.IntSort())
_sb_small = z3.Const("sb_small", z3.BoolSort())
_sb_small_caps = z3.Const("sb_small_caps", z3.BoolSort())
z3.RecAddDefinition(
    _source_bytes,
    [_sb_bytes, _sb_face, _sb_small, _sb_small_caps],
    z3.If(
        _len(_sb_bytes) == 0,
        _empty(SourceByte),
        _concat(
            _unit(
                SourceByte.mk_source(
                    _nth(_sb_bytes, 0),
                    _sb_face,
                    _sb_small,
                    _sb_small_caps,
                )
            ),
            _source_bytes(
                _extract(_sb_bytes, 1, _len(_sb_bytes) - 1),
                _sb_face,
                _sb_small,
                _sb_small_caps,
            ),
        ),
    ),
)

_sources_seq = z3.RecFunction("sources_seq", SeqRun, SeqSourceByte)
_sources_rs = z3.Const("sources_rs", SeqRun)
_sources_head = _nth(_sources_rs, 0)
z3.RecAddDefinition(
    _sources_seq,
    _sources_rs,
    z3.If(
        _len(_sources_rs) == 0,
        _empty(SourceByte),
        _concat(
            _source_bytes(
                Run.bytes(_sources_head),
                Run.face(_sources_head),
                Run.small(_sources_head),
                Run.small_caps(_sources_head),
            ),
            _sources_seq(_extract(_sources_rs, 1, _len(_sources_rs) - 1)),
        ),
    ),
)


def sources(runs):
    return _sources_seq(runs)


_advance_seq = z3.RecFunction("advance_seq", SeqRun, z3.IntSort())
_adv_rs = z3.Const("adv_rs", SeqRun)
_adv_head = _nth(_adv_rs, 0)
z3.RecAddDefinition(
    _advance_seq,
    _adv_rs,
    z3.If(
        _len(_adv_rs) == 0,
        z3.IntVal(0),
        Run.advance(_adv_head)
        + _advance_seq(_extract(_adv_rs, 1, _len(_adv_rs) - 1)),
    ),
)


def advance(runs):
    return _advance_seq(runs)


def line_source_valid(body, line):
    first = Line.first(line)
    last = Line.last(line)
    return _all_of(
        [
            first < last,
            last <= _len(body),
            sources(Line.runs(line)) == _extract(body, first, last - first),
        ]
    )


def coverage(block):
    spec = Block.spec(block)
    body = Spec.body(spec)
    lines = Block.lines(block)
    line_checks = _for_all_in(
        lines, lambda line, _i: line_source_valid(body, line)
    )
    break_checks = _for_all_pairs(
        lines,
        lambda a, b: _all_of(
            [
                Line.first(b) == Line.last(a) + 1,
                0 <= Line.last(a),
                Line.last(a) < _len(body),
                SourceByte.byte(_nth(body, Line.last(a))) == 32,
            ]
        ),
    )
    required_checks = _for_all_in(
        Spec.required(spec),
        lambda pos, _i: z3.And(
            pos < _len(body),
            _exists_in(lines, lambda line: Line.last(line) == pos),
        ),
    )
    return _all_of(
        [
            0 < _len(body),
            0 < _len(lines),
            _len(lines) > 0,
            Line.first(_nth(lines, 0)) == 0,
            _len(lines) > 0,
            Line.last(_nth(lines, _len(lines) - 1)) == _len(body),
            line_checks,
            break_checks,
            required_checks,
            sources(Block.label_runs(block)) == Spec.label(spec),
            sources(Block.right(block)) == Spec.right(spec),
        ]
    )


# Policy.lean ----------------------------------------------------------------


def _opt_in_bounds(option):
    return z3.If(
        OptInt.is_no_int(option),
        z3.BoolVal(True),
        z3.And(0 <= OptInt.int_value(option), OptInt.int_value(option) <= 589824),
    )


@functools.lru_cache(maxsize=128)
def profile_valid(profile):
    gap_fields = [
        Profile.block_gap(profile),
        Profile.section_gap(profile),
        Profile.row_gap(profile),
        Profile.header_height(profile),
        Profile.indent(profile),
        Profile.marker_width(profile),
        Profile.marker_gap(profile),
        Profile.label_gap(profile),
    ]
    option_fields = [
        Profile.line_ascent(profile),
        Profile.line_descent(profile),
        Profile.header_rule(profile),
    ]
    other_fields = [
        Profile.header_baseline(profile),
        Profile.paragraph_gap(profile),
        Profile.section_tail(profile),
        Profile.left_inset(profile),
        Profile.right_inset(profile),
        Profile.rule_offset(profile),
        Profile.rule_thickness(profile),
        Profile.header_rule_thickness(profile),
    ]
    return _all_of(
        [
            589824 <= Profile.width(profile),
            Profile.width(profile) <= 5898240,
            589824 <= Profile.height(profile),
            Profile.height(profile) <= 5898240,
            MIN_MARGIN <= Profile.margin(profile),
            2 * Profile.margin(profile) < Profile.width(profile),
            2 * Profile.vertical_margin(profile) + Profile.header_height(profile)
            < Profile.height(profile),
            40960 <= Profile.body_size(profile),
            Profile.body_size(profile) <= 98304,
            Profile.body_size(profile) <= Profile.heading_size(profile),
            Profile.heading_size(profile) <= 147456,
            Profile.body_size(profile) <= Profile.leading(profile),
            Profile.leading(profile) <= 196608,
            Profile.body_size(profile) <= Profile.header_leading(profile),
            Profile.header_leading(profile) <= 196608,
            *[_all_of([0 <= value, value <= 589824]) for value in gap_fields],
            4096 <= Profile.marker_width(profile),
            Profile.marker_width(profile) <= 32768,
            MIN_MARGIN <= Profile.vertical_margin(profile),
            Profile.vertical_margin(profile) <= 589824,
            *[_opt_in_bounds(option) for option in option_fields],
            *[_all_of([0 <= value, value <= 589824]) for value in other_fields],
            Profile.margin(profile) + Profile.left_inset(profile)
            < Profile.width(profile)
            - Profile.margin(profile)
            - Profile.right_inset(profile),
            0 < Profile.max_pages(profile),
            Profile.max_pages(profile) <= 20,
        ]
    )


def _opt_or(option, default):
    return z3.If(OptInt.is_no_int(option), default, OptInt.int_value(option))


def body_top(profile, has_header, page):
    return Profile.vertical_margin(profile) + z3.If(
        z3.And(has_header, z3.Or(page == 0, Profile.repeat_header(profile))),
        Profile.header_height(profile),
        z3.IntVal(0),
    )


def block_size(profile, block):
    return z3.If(
        Spec.kind(Block.spec(block)) == 0,
        Profile.heading_size(profile),
        Profile.body_size(profile),
    )


def text_origin(profile, block):
    spec = Block.spec(block)
    return (
        Profile.margin(profile)
        + z3.If(
            Spec.kind(spec) == 0,
            Profile.left_inset(profile) + 2,
            Profile.indent(profile),
        )
        + z3.If(
            Spec.kind(spec) == 4,
            Profile.marker_width(profile) + Profile.marker_gap(profile),
            z3.IntVal(0),
        )
    )


def body_origin(profile, block):
    runs = Block.label_runs(block)
    return (
        text_origin(profile, block)
        + advance(runs)
        + z3.If(_len(runs) == 0, z3.IntVal(0), Profile.label_gap(profile))
    )


def first_baseline(profile, block):
    spec = Block.spec(block)
    return (
        Box.top(Block.region(block))
        + _opt_or(Profile.line_ascent(profile), block_size(profile, block))
        + z3.If(Spec.kind(spec) == 0, Profile.section_gap(profile), z3.IntVal(0))
        + z3.If(
            Spec.paragraph_before(spec),
            Profile.paragraph_gap(profile),
            z3.IntVal(0),
        )
    )


def marker_box(profile, block):
    x = Profile.margin(profile) + Profile.indent(profile)
    mid = first_baseline(profile, block) - block_size(profile, block) / 3
    half = Profile.marker_width(profile) / 2
    return Box.mk_box(
        x,
        mid - half,
        x + Profile.marker_width(profile),
        mid + half,
    )


def rule_box(profile, block):
    y = first_baseline(profile, block) + Profile.rule_offset(profile)
    return Box.mk_box(
        Profile.margin(profile) + Profile.left_inset(profile),
        y,
        Profile.width(profile)
        - Profile.margin(profile)
        - Profile.right_inset(profile),
        y + Profile.rule_thickness(profile),
    )


def run_left(run):
    return _fold_glyph_left_fn(run, Run.x(run), Run.glyphs(run))


def run_right(run):
    return _fold_glyph_right_fn(
        run, Run.x(run) + Run.advance(run), Run.glyphs(run)
    )


def marker_clear(profile, block, run, glyph):
    units = Glyph.units(glyph)
    return z3.If(
        OptBox.is_no_box(units),
        z3.BoolVal(True),
        Box.right(marker_box(profile, block))
        <= Box.left(glyph_box(run, glyph, OptBox.box_value(units))),
    )


def block_valid(profile, has_header, pages, block):
    spec = Block.spec(block)
    region = Block.region(block)
    lines = Block.lines(block)
    label_runs = Block.label_runs(block)
    right_runs = Block.right(block)
    kind = Spec.kind(spec)
    bsize = block_size(profile, block)
    base0 = first_baseline(profile, block)

    line_checks = _for_all_in(
        lines,
        lambda line, _i: _all_of(
            [
                line_valid(region, line),
                Line.origin(line) == body_origin(profile, block),
                _for_all_in(
                    Line.runs(line),
                    lambda run, _j: Run.size(run)
                    == z3.If(Run.small(run), z3.IntVal(32768), bsize),
                ),
            ]
        ),
    )
    baseline_checks = _for_all_idx(
        lines,
        lambda line, index: Line.baseline(line)
        == base0 + index * Profile.leading(profile),
    )
    label_checks = _all_of(
        [
            runs_valid(region, label_runs),
            linked_runs(label_runs),
            _for_all_in(
                label_runs,
                lambda run, _i: z3.And(
                    Run.y(run) == base0,
                    Run.size(run) == z3.If(Run.small(run), z3.IntVal(32768), bsize),
                ),
            ),
            z3.Implies(
                _len(label_runs) > 0,
                Run.x(_nth(label_runs, 0)) == text_origin(profile, block),
            ),
        ]
    )
    right_checks = _all_of(
        [
            runs_valid(region, right_runs),
            linked_runs(right_runs),
            _for_all_in(
                right_runs,
                lambda run, _i: z3.And(
                    Run.y(run) == base0,
                    Run.size(run) == z3.If(Run.small(run), z3.IntVal(32768), bsize),
                ),
            ),
        ]
    )
    row_gap_checks = _for_all_in(
        lines,
        lambda line, _i: _for_all_in(
            Line.runs(line),
            lambda a, _j: _for_all_in(
                right_runs,
                lambda r, _k: run_right(a) + Profile.row_gap(profile) <= run_left(r),
            ),
        ),
    )
    marker_checks = z3.Implies(
        kind == 4,
        z3.And(
            _for_all_in(
                label_runs,
                lambda run, _i: _for_all_in(
                    Run.glyphs(run),
                    lambda glyph, _j: marker_clear(profile, block, run, glyph),
                ),
            ),
            _for_all_in(
                lines,
                lambda line, _i: _for_all_in(
                    Line.runs(line),
                    lambda run, _j: _for_all_in(
                        Run.glyphs(run),
                        lambda glyph, _k: marker_clear(profile, block, run, glyph),
                    ),
                ),
            ),
        ),
    )
    markers_ok = z3.If(
        kind == 4,
        z3.And(
            _len(Block.markers(block)) == 1,
            _nth(Block.markers(block), 0) == marker_box(profile, block),
        ),
        _len(Block.markers(block)) == 0,
    )
    rules_ok = z3.If(
        kind == 0,
        z3.And(
            _len(Block.rules(block)) == 1,
            _nth(Block.rules(block), 0) == rule_box(profile, block),
        ),
        _len(Block.rules(block)) == 0,
    )
    boxes_inside = z3.And(
        _for_all_in(
            Block.markers(block),
            lambda box, _i: inside(region, box),
        ),
        _for_all_in(
            Block.rules(block),
            lambda box, _i: inside(region, box),
        ),
    )
    floor_after_lines = _nat_sub(_len(lines), 1)
    expected_bottom = (
        base0
        + floor_after_lines * Profile.leading(profile)
        + _opt_or(
            Profile.line_descent(profile),
            _max(Profile.leading(profile) - bsize, 12288),
        )
        + Profile.block_gap(profile)
        + z3.If(kind == 0, Profile.section_tail(profile), z3.IntVal(0))
        + Spec.space_after(spec)
    )

    return _all_of(
        [
            z3.Implies(kind == 0, Spec.keep_next(spec)),
            z3.Implies(kind == 4, Spec.max_lines(spec) <= 2),
            0 <= Spec.space_after(spec),
            Spec.space_after(spec) <= 589824,
            lines_separated(lines),
            kind < 5,
            Block.id(block) == Spec.id(spec),
            Block.page(block) < pages,
            Box.left(region) == Profile.margin(profile),
            Box.right(region) == Profile.width(profile) - Profile.margin(profile),
            body_top(profile, has_header, Block.page(block)) <= Box.top(region),
            Box.bottom(region)
            <= Profile.height(profile) - Profile.vertical_margin(profile),
            coverage(block),
            Spec.min_lines(spec) <= _len(lines),
            _len(lines) <= Spec.max_lines(spec),
            0 < _len(lines),
            Spec.max_lines(spec) <= 8,
            line_checks,
            baseline_checks,
            label_checks,
            right_checks,
            z3.Implies(kind != 1, _len(right_runs) == 0),
            z3.Implies(kind != 4, _len(label_runs) == 0),
            z3.Implies(
                z3.Or(kind == 0, kind == 1, kind == 2),
                _len(lines) == 1,
            ),
            row_gap_checks,
            marker_checks,
            markers_ok,
            rules_ok,
            boxes_inside,
            Box.bottom(region) == expected_bottom,
        ]
    )


def header_region(profile, cell):
    left = Profile.margin(profile) + Profile.left_inset(profile)
    right = (
        Profile.width(profile)
        - Profile.margin(profile)
        - Profile.right_inset(profile)
    )
    width = right - left
    lo = z3.If(
        cell == 0,
        left,
        z3.If(cell == 1, left + width * 23 / 100, left + width * 77 / 100),
    )
    hi = z3.If(
        cell == 0,
        left + width * 23 / 100,
        z3.If(cell == 1, left + width * 77 / 100, right),
    )
    return Box.mk_box(
        lo,
        Profile.vertical_margin(profile),
        hi,
        Profile.vertical_margin(profile) + Profile.header_height(profile),
    )


def header_rules(profile, header):
    empty = z3.Empty(SeqBox)
    rule = Profile.header_rule(profile)
    thickness = Profile.header_rule_thickness(profile)
    y = OptInt.int_value(rule)
    box = Box.mk_box(
        Profile.margin(profile) + Profile.left_inset(profile),
        y - thickness / 2,
        Profile.width(profile)
        - Profile.margin(profile)
        - Profile.right_inset(profile),
        y - thickness / 2 + thickness,
    )
    conditioned = z3.If(
        OptInt.is_no_int(rule),
        empty,
        _unit(box),
    )
    return z3.If(
        z3.And(HeaderLine.cell(header) == 0, HeaderLine.line(header) == 0),
        conditioned,
        empty,
    )


def header_valid(profile, pages, specs, header):
    cell = HeaderLine.cell(header)
    line = HeaderLine.line(header)
    runs = HeaderLine.runs(header)
    rules = HeaderLine.rules(header)
    spec_index = HeaderLine.spec_index(header)
    spec_exists = z3.And(
        0 <= spec_index,
        spec_index < _len(specs),
        HeaderSpec.cell(_nth(specs, spec_index)) == cell,
        HeaderSpec.line(_nth(specs, spec_index)) == line,
        HeaderSpec.source(_nth(specs, spec_index)) == sources(runs),
    )
    header_box = Box.mk_box(
        Profile.margin(profile),
        Profile.vertical_margin(profile),
        Profile.width(profile) - Profile.margin(profile),
        Profile.vertical_margin(profile) + Profile.header_height(profile),
    )
    run_checks = _for_all_in(
        runs,
        lambda run, _i: z3.And(
            Run.y(run)
            == Profile.header_baseline(profile)
            + line * Profile.header_leading(profile),
            Run.size(run)
            == z3.If(
                Run.small(run),
                z3.IntVal(32768),
                z3.If(
                    z3.And(cell == 1, line == 0),
                    Profile.heading_size(profile) + 16384,
                    Profile.body_size(profile),
                ),
            ),
        ),
    )
    want_x = z3.If(
        cell == 0,
        Box.left(HeaderLine.region(header)) + 2,
        z3.If(
            cell == 1,
            (
                Box.left(HeaderLine.region(header))
                + Box.right(HeaderLine.region(header))
                - advance(runs)
            )
            / 2,
            Box.right(HeaderLine.region(header)) - advance(runs) - 2,
        ),
    )
    return _all_of(
        [
            HeaderLine.page(header) < pages,
            z3.Or(HeaderLine.page(header) == 0, Profile.repeat_header(profile)),
            cell < 3,
            line < 3,
            spec_exists,
            _len(runs) > 0,
            runs_valid(HeaderLine.region(header), runs),
            linked_runs(runs),
            HeaderLine.region(header) == header_region(profile, cell),
            rules == header_rules(profile, header),
            _for_all_in(rules, lambda box, _i: inside(header_box, box)),
            run_checks,
            _len(runs) > 0,
            Run.x(_nth(runs, 0)) == want_x,
        ]
    )


_page_group_starts = z3.RecFunction(
    "page_group_starts", z3.StringSort(), SeqBlock, SeqString
)
_pgs_previous = z3.Const("pgs_previous", z3.StringSort())
_pgs_blocks = z3.Const("pgs_blocks", SeqBlock)
_pgs_head = _nth(_pgs_blocks, 0)
_pgs_group = Spec.page_group(Block.spec(_pgs_head))
_pgs_rest = _page_group_starts(
    _pgs_group, _extract(_pgs_blocks, 1, _len(_pgs_blocks) - 1)
)
z3.RecAddDefinition(
    _page_group_starts,
    [_pgs_previous, _pgs_blocks],
    z3.If(
        _len(_pgs_blocks) == 0,
        _empty(z3.StringSort()),
        z3.If(
            z3.Or(_pgs_group == z3.StringVal(""), _pgs_group == _pgs_previous),
            _pgs_rest,
            _concat(_unit(_pgs_group), _pgs_rest),
        ),
    ),
)


def page_group_starts(previous, blocks):
    return _page_group_starts(previous, blocks)


_string_not_in = z3.RecFunction(
    "string_not_in", z3.StringSort(), SeqString, z3.BoolSort()
)
_sni_value = z3.Const("sni_value", z3.StringSort())
_sni_seq = z3.Const("sni_seq", SeqString)
z3.RecAddDefinition(
    _string_not_in,
    [_sni_value, _sni_seq],
    z3.If(
        _len(_sni_seq) == 0,
        z3.BoolVal(True),
        z3.And(
            _sni_value != _nth(_sni_seq, 0),
            _string_not_in(
                _sni_value, _extract(_sni_seq, 1, _len(_sni_seq) - 1)
            ),
        ),
    ),
)

_distinct_strings = z3.RecFunction("distinct_strings", SeqString, z3.BoolSort())
_distinct_seq = z3.Const("distinct_seq", SeqString)
z3.RecAddDefinition(
    _distinct_strings,
    _distinct_seq,
    z3.If(
        _len(_distinct_seq) <= 1,
        z3.BoolVal(True),
        z3.And(
            _string_not_in(
                _nth(_distinct_seq, 0),
                _extract(_distinct_seq, 1, _len(_distinct_seq) - 1),
            ),
            _distinct_strings(
                _extract(_distinct_seq, 1, _len(_distinct_seq) - 1)
            ),
        ),
    ),
)

_same_page_head = z3.RecFunction(
    "same_page_head", Block, SeqBlock, z3.BoolSort()
)
_sph_a = z3.Const("sph_a", Block)
_sph_rest = z3.Const("sph_rest", SeqBlock)
_sph_pg = Spec.page_group(Block.spec(_sph_a))
z3.RecAddDefinition(
    _same_page_head,
    [_sph_a, _sph_rest],
    z3.If(
        _len(_sph_rest) == 0,
        z3.BoolVal(True),
        z3.And(
            z3.Implies(
                z3.And(
                    _sph_pg != z3.StringVal(""),
                    _sph_pg
                    == Spec.page_group(Block.spec(_nth(_sph_rest, 0))),
                ),
                Block.page(_sph_a) == Block.page(_nth(_sph_rest, 0)),
            ),
            _same_page_head(
                _sph_a, _extract(_sph_rest, 1, _len(_sph_rest) - 1)
            ),
        ),
    ),
)

_same_page_all = z3.RecFunction("same_page_all", SeqBlock, z3.BoolSort())
_spa_seq = z3.Const("spa_seq", SeqBlock)
z3.RecAddDefinition(
    _same_page_all,
    _spa_seq,
    z3.If(
        _len(_spa_seq) <= 1,
        z3.BoolVal(True),
        z3.And(
            _same_page_head(
                _nth(_spa_seq, 0),
                _extract(_spa_seq, 1, _len(_spa_seq) - 1),
            ),
            _same_page_all(_extract(_spa_seq, 1, _len(_spa_seq) - 1)),
        ),
    ),
)


def page_groups_valid(blocks):
    starts = page_group_starts(z3.StringVal(""), blocks)
    return z3.And(_distinct_strings(starts), _same_page_all(blocks))


def blocks_specs_match(blocks, expected):
    i = _fresh_int("block")
    return z3.And(
        _len(blocks) == _len(expected),
        z3.ForAll(
            [i],
            z3.Implies(
                z3.And(0 <= i, i < _len(blocks)),
                Block.spec(_nth(blocks, i)) == _nth(expected, i),
            ),
        ),
    )


@functools.lru_cache(maxsize=128)
def sequence_valid(data):
    profile = Input.profile(data)
    pages = Input.pages(data)
    expected = Input.expected(data)
    blocks = Input.blocks(data)
    header_specs = Input.header_specs(data)
    headers = Input.header(data)

    block_pair_checks = _for_all_pairs(
        blocks,
        lambda a, b: _all_of(
            [
                Block.page(a) <= Block.page(b),
                Block.page(b) <= Block.page(a) + 1,
                z3.Implies(
                    Block.page(a) == Block.page(b),
                    Box.bottom(Block.region(a)) <= Box.top(Block.region(b)),
                ),
                z3.Implies(
                    Spec.keep_next(Block.spec(a)),
                    Block.page(a) == Block.page(b),
                ),
            ]
        ),
    )
    header_pair_checks = _for_all_pairs(
        headers,
        lambda a, b: z3.Implies(
            z3.And(
                HeaderLine.page(a) == HeaderLine.page(b),
                HeaderLine.cell(a) == HeaderLine.cell(b),
            ),
            runs_bottom(HeaderLine.runs(a), Profile.vertical_margin(profile))
            <= runs_top(HeaderLine.runs(b), Profile.height(profile)),
        ),
    )
    # Encode the pairwise-distinct (page, specIndex) keys directly.
    h_i = _fresh_int("header_a")
    h_j = _fresh_int("header_b")
    header_keys_distinct = z3.ForAll(
        [h_i, h_j],
        z3.Implies(
            z3.And(0 <= h_i, h_i < h_j, h_j < _len(headers)),
            z3.Not(
                z3.And(
                    HeaderLine.page(_nth(headers, h_i))
                    == HeaderLine.page(_nth(headers, h_j)),
                    HeaderLine.spec_index(_nth(headers, h_i))
                    == HeaderLine.spec_index(_nth(headers, h_j)),
                )
            ),
        ),
    )
    hs_i = _fresh_int("header_spec_a")
    hs_j = _fresh_int("header_spec_b")
    header_spec_keys_distinct = z3.ForAll(
        [hs_i, hs_j],
        z3.Implies(
            z3.And(0 <= hs_i, hs_i < hs_j, hs_j < _len(header_specs)),
            z3.Not(
                z3.And(
                    HeaderSpec.cell(_nth(header_specs, hs_i))
                    == HeaderSpec.cell(_nth(header_specs, hs_j)),
                    HeaderSpec.line(_nth(header_specs, hs_i))
                    == HeaderSpec.line(_nth(header_specs, hs_j)),
                )
            ),
        ),
    )
    header_spec_checks = _for_all_in(
        header_specs,
        lambda spec, _i: z3.And(
            HeaderSpec.cell(spec) < 3,
            HeaderSpec.line(spec) < 3,
            _len(HeaderSpec.source(spec)) > 0,
        ),
    )
    expected_ids_distinct = _pairwise_distinct(
        expected, lambda spec: Spec.id(spec)
    )
    return _all_of(
        [
            page_groups_valid(blocks),
            _len(expected) > 0,
            blocks_specs_match(blocks, expected),
            expected_ids_distinct,
            _len(blocks) > 0,
            Block.page(_nth(blocks, _len(blocks) - 1))
            == _nat_sub(pages, 1),
            _len(blocks) > 0,
            Block.page(_nth(blocks, 0)) == 0,
            block_pair_checks,
            header_pair_checks,
            _len(expected) > 0,
            z3.Not(Spec.keep_next(_nth(expected, _len(expected) - 1))),
            header_keys_distinct,
            _len(headers)
            == _len(header_specs)
            * z3.If(Profile.repeat_header(profile), pages, z3.IntVal(1)),
            header_spec_keys_distinct,
            header_spec_checks,
        ]
    )


# Check.lean / Soundness.lean -------------------------------------------------


@functools.lru_cache(maxsize=128)
def _all_blocks_valid(data):
    profile = Input.profile(data)
    has_header = _len(Input.header_specs(data)) > 0
    pages = Input.pages(data)
    blocks = Input.blocks(data)
    return _for_all_in(
        blocks,
        lambda block, _i: block_valid(profile, has_header, pages, block),
    )


@functools.lru_cache(maxsize=128)
def _all_headers_valid(data):
    profile = Input.profile(data)
    pages = Input.pages(data)
    specs = Input.header_specs(data)
    headers = Input.header(data)
    return _for_all_in(
        headers,
        lambda header, _i: header_valid(profile, pages, specs, header),
    )


def check_outer(data):
    profile = Input.profile(data)
    pages = Input.pages(data)
    return _all_of(
        [
            profile_valid(profile),
            0 < pages,
            pages <= Profile.max_pages(profile),
            sequence_valid(data),
        ]
    )


def check(data):
    # Check.lean: checkOuter && d.blocks.all checkBlock && d.header.all checkHeader.
    return z3.And(
        check_outer(data),
        _all_blocks_valid(data),
        _all_headers_valid(data),
    )


def valid_layout(data):
    # Soundness.lean: the same conditions as a specification proposition.
    return z3.And(
        profile_valid(Input.profile(data)),
        0 < Input.pages(data),
        Input.pages(data) <= Profile.max_pages(Input.profile(data)),
        sequence_valid(data),
        _all_blocks_valid(data),
        _all_headers_valid(data),
    )


# ---------------------------------------------------------------------------
# Proofs and closed checks
# ---------------------------------------------------------------------------


def _prove(claim, label):
    solver = z3.Solver()
    solver.add(z3.Not(claim))
    result = solver.check()
    if result != z3.unsat:
        raise AssertionError(f"{label}: expected unsat, got {result}")
    print(f"proved: {label}")


def prove_check_sound():
    data = z3.Const("data", Input)
    claim = z3.ForAll([data], z3.Implies(check(data), valid_layout(data)))
    _prove(claim, "check_sound")


def prove_margin_lower_bound():
    data = z3.Const("data", Input)
    margin_ok = z3.And(
        MIN_MARGIN <= Profile.margin(Input.profile(data)),
        MIN_MARGIN <= Profile.vertical_margin(Input.profile(data)),
    )
    claim = z3.ForAll([data], z3.Implies(check(data), margin_ok))
    _prove(claim, "check_margin_lower_bound")


# Closed fixtures mirroring lean/Tests.lean ---------------------------------


def default_profile():
    return Profile.mk_profile(
        2506752,  # width
        3244032,  # height
        147456,  # margin
        40960,  # body_size
        49152,  # heading_size
        49152,  # leading
        0,  # block_gap
        24576,  # section_gap
        32768,  # row_gap
        196608,  # header_height
        57344,  # header_leading
        True,  # repeat_header
        32768,  # indent
        16384,  # marker_width
        20480,  # marker_gap
        0,  # label_gap
        1,  # max_pages
        147456,  # vertical_margin
        OptInt.no_int,  # line_ascent
        OptInt.no_int,  # line_descent
        212992,  # header_baseline
        0,  # paragraph_gap
        20480,  # section_tail
        0,  # left_inset
        0,  # right_inset
        12288,  # rule_offset
        2048,  # rule_thickness
        OptInt.no_int,  # header_rule
        2048,  # header_rule_thickness
    )


def _empty_seq(sort):
    return z3.Empty(z3.SeqSort(sort))


def empty_input():
    return Input.mk_input(
        default_profile(),
        0,
        z3.Empty(SeqSpec),
        z3.Empty(SeqBlock),
        z3.Empty(SeqHeaderSpec),
        z3.Empty(SeqHeaderLine),
    )


def _box(left, top, right, bottom):
    return Box.mk_box(left, top, right, bottom)


def _glyph(gid, first, last):
    return Glyph.mk_glyph(gid, first, last, 0, 0, OptBox.no_box)


def _grouped_block(block_id, page, group):
    spec = Spec.mk_spec(
        z3.StringVal(block_id),
        4,  # bullet
        z3.Empty(SeqSourceByte),
        z3.Empty(SeqSourceByte),
        z3.Empty(SeqSourceByte),
        z3.Empty(z3.SeqSort(z3.IntSort())),
        1,
        2,
        False,
        False,
        0,
        z3.StringVal(group),
    )
    return Block.mk_block(
        spec,
        z3.StringVal(block_id),
        page,
        _box(0, 0, 0, 0),
        z3.Empty(SeqLine),
        z3.Empty(SeqRun),
        z3.Empty(SeqRun),
        z3.Empty(SeqBox),
        z3.Empty(SeqBox),
    )


def _prove_false(claim, label):
    _prove(z3.Not(claim), f"not {label}")


def run_closed_tests():
    _prove(z3.Not(check(empty_input())), "emptyInput rejected")
    _prove_false(
        inside(_box(0, 0, 100, 100), _box(0, 0, 101, 99)),
        "inside rejects overhang",
    )
    repeated = _seq_of(
        Glyph,
        [_glyph(1, 0, 2), _glyph(2, 0, 2), _glyph(3, 2, 3)],
    )
    _prove(cluster_chain(repeated), "clusterChain accepts repeated cluster")
    broken = _seq_of(Glyph, [_glyph(1, 0, 2), _glyph(2, 1, 3)])
    _prove_false(cluster_chain(broken), "clusterChain rejects broken cluster")
    grouped_same = _seq_of(
        Block,
        [_grouped_block("a", 0, "job"), _grouped_block("b", 0, "job")],
    )
    _prove(page_groups_valid(grouped_same), "pageGroupsValid same page group")
    grouped_split = _seq_of(
        Block,
        [_grouped_block("a", 0, "job"), _grouped_block("b", 1, "job")],
    )
    _prove_false(page_groups_valid(grouped_split), "pageGroupsValid split group")
    ungrouped = _seq_of(
        Block,
        [_grouped_block("a", 0, ""), _grouped_block("b", 1, "")],
    )
    _prove(page_groups_valid(ungrouped), "pageGroupsValid unnamed split")
    grouped_recur = _seq_of(
        Block,
        [
            _grouped_block("a", 0, "job"),
            _grouped_block("b", 0, "other"),
            _grouped_block("c", 0, "job"),
        ],
    )
    _prove_false(page_groups_valid(grouped_recur), "pageGroupsValid recurrence")
    _prove(profile_valid(default_profile()), "profileValid default")
    # Build an otherwise-default profile with a too-small margin.
    default = default_profile()
    fields = [
        Profile.width(default),
        Profile.height(default),
        147455,
        Profile.body_size(default),
        Profile.heading_size(default),
        Profile.leading(default),
        Profile.block_gap(default),
        Profile.section_gap(default),
        Profile.row_gap(default),
        Profile.header_height(default),
        Profile.header_leading(default),
        Profile.repeat_header(default),
        Profile.indent(default),
        Profile.marker_width(default),
        Profile.marker_gap(default),
        Profile.label_gap(default),
        Profile.max_pages(default),
        Profile.vertical_margin(default),
        Profile.line_ascent(default),
        Profile.line_descent(default),
        Profile.header_baseline(default),
        Profile.paragraph_gap(default),
        Profile.section_tail(default),
        Profile.left_inset(default),
        Profile.right_inset(default),
        Profile.rule_offset(default),
        Profile.rule_thickness(default),
        Profile.header_rule(default),
        Profile.header_rule_thickness(default),
    ]
    bad_margin = Profile.mk_profile(*fields)
    _prove_false(profile_valid(bad_margin), "profileValid rejects margin 147455")
    fields[17] = 147455  # vertical_margin too small, restore horizontal margin
    fields[2] = 147456
    bad_vertical = Profile.mk_profile(*fields)
    _prove_false(
        profile_valid(bad_vertical),
        "profileValid rejects verticalMargin 147455",
    )


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--tests",
        action="store_true",
        help="also run the closed regression checks from lean/Tests.lean",
    )
    args = parser.parse_args()
    prove_check_sound()
    prove_margin_lower_bound()
    if args.tests:
        run_closed_tests()
    return 0


if __name__ == "__main__":
    sys.exit(main())
