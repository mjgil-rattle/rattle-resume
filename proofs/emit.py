#!/usr/bin/env python3
"""Emit z3-proof-engine obligations and Rattle/AnTT specs from the predicate IR (RTP-16).

Input:  proofs/ir/predicates.json   (the single source of truth)
Output: proofs/obligations/<name>.json  (obligation shape: declarations,
                                          assumptions, goal)
        proofs/specs/<name>.antt        (AnTT abbrev over ℤ/Bool, generated
                                          from the same clauses)

The IR expression language is a small subset of SMT-LIB2: `and`, `or`, `not`,
`=>`, `<=`, `>=`, `<`, `>`, `=`, `+`, `-`, `*`, integer/bool literals and field
names. `emit_smt` prints it as SMT-LIB2; `emit_antt` translates the same tree
to AnTT. No proof code is written here — only the spec text and the obligation.

Run: python3 proofs/emit.py
"""

import json
from pathlib import Path

ROOT = Path(__file__).resolve().parent
IR = ROOT / "ir" / "predicates.json"
OBLIGATIONS = ROOT / "obligations"
SPECS = ROOT / "specs"


# ---- tiny S-expression parser for the SMT-LIB2 subset -----------------------

def tokenize(text):
    return text.replace("(", " ( ").replace(")", " ) ").split()


def parse(text):
    tokens = tokenize(text)
    pos = 0

    def atom(tok):
        if tok.isdigit() or (tok.startswith("-") and tok[1:].isdigit()):
            return int(tok)
        if tok == "true":
            return True
        if tok == "false":
            return False
        return tok

    def sexpr():
        nonlocal pos
        tok = tokens[pos]
        pos += 1
        if tok == "(":
            out = []
            while tokens[pos] != ")":
                out.append(sexpr())
            pos += 1
            return out
        if tok == ")":
            raise ValueError("unexpected )")
        return atom(tok)

    tree = sexpr()
    if pos != len(tokens):
        raise ValueError("trailing tokens")
    return tree


# ---- emitters ----------------------------------------------------------------

def smt_expr(tree):
    if isinstance(tree, bool):
        return "true" if tree else "false"
    if isinstance(tree, int):
        return str(tree)
    if isinstance(tree, str):
        return tree
    head = tree[0]
    return "(" + head + " " + " ".join(smt_expr(x) for x in tree[1:]) + ")"


def smt_fields(pred):
    out = []
    for f in pred["fields"]:
        sort = "Bool" if f["type"] == "Bool" else "Int"
        out.append(f"(declare-const {f['name']} {sort})")
    return "\n".join(out)


def build_obligation(pred):
    clauses = [parse(c["expr"]) for c in pred["clauses"]]
    assumptions = [smt_expr(c) for c in clauses]
    goal = "(and " + " ".join(assumptions) + ")" if len(assumptions) > 1 else assumptions[0]
    return {
        "name": pred["name"],
        "doc": pred.get("doc", ""),
        "logic": "QF_LIA" if all(f["type"] != "Bool" for f in pred["fields"]) else "QF_UF",
        "declarations": smt_fields(pred),
        "assumptions": assumptions,
        "goal": goal,
    }


def antt(op):
    return {
        "and": "×",
        "or": "⊎",
    }.get(op)


def antt_expr(tree, bool_context=False):
    """Translate the SMT-LIB2 subset to an AnTT expression over ℤ/Bool.

    Comparisons and arithmetic use the Rattle/AnTT prelude (`leb_ℤ`, `ltb_ℤ`,
    `◌+ℤ◌`, `◌-ℤ◌`, `◌*ℤ◌`, `≡`). Boolean structure is a Type 0 proposition:
    `and` → `×`, `or` → `⊎`, `=>` → `→`, and a negated Bool `x ≡ false`.

    `bool_context` marks positions where the surrounding expression is a
    `Bool` (field access of a Bool field) so `not` maps to the Bool `not`.
    """
    if isinstance(tree, bool):
        return "true" if tree else "false"
    if isinstance(tree, int):
        return f"(pos {tree})" if tree >= 0 else f"(pos 0 -ℤ pos {-tree})"
    if isinstance(tree, str):
        return tree
    head, args = tree[0], tree[1:]
    if head in ("and", "or"):
        join = " × " if head == "and" else " ⊎ "
        return "(" + join.join(antt_expr(a) for a in args) + ")"
    if head == "not":
        inner = args[0]
        if isinstance(inner, str):
            # a Bool field negated: `(overlay ≡ false)`
            return f"({inner} ≡ false)"
        if isinstance(inner, list) and inner and inner[0] == "=":
            # negated equality on Type 0: `(a ≡ b) → ⊥`
            return f"(({antt_expr(inner[1])} ≡ {antt_expr(inner[2])}) → ⊥)"
        return f"({antt_expr(inner)} → ⊥)"
    if head == "=>":
        return f"({antt_expr(args[0])} → {antt_expr(args[1])})"
    if head in ("<=", "<", ">=", ">"):
        a, b = antt_expr(args[0]), antt_expr(args[1])
        if head == "<=":
            return f"(leb_ℤ {a} {b} ≡ true)"
        if head == "<":
            return f"(ltb_ℤ {a} {b} ≡ true)"
        if head == ">=":
            return f"(leb_ℤ {b} {a} ≡ true)"
        return f"(ltb_ℤ {b} {a} ≡ true)"
    if head == "=":
        return f"({antt_expr(args[0])} ≡ {antt_expr(args[1])})"
    if head == "+":
        return f"({antt_expr(args[0])} +ℤ {antt_expr(args[1])})"
    if head == "-":
        return f"({antt_expr(args[0])} -ℤ {antt_expr(args[1])})"
    if head == "*":
        return f"({antt_expr(args[0])} *ℤ {antt_expr(args[1])})"
    raise ValueError(f"unsupported operator in IR expr: {head}")


def antt_sort(f):
    return "Bool" if f["type"] == "Bool" else "ℤ"


def build_spec(pred):
    fields = " → ".join(antt_sort(f) for f in pred["fields"])
    params = " ".join(f["name"] for f in pred["fields"])
    clauses = [antt_expr(parse(c["expr"])) for c in pred["clauses"]]
    body = "\n  × ".join(clauses) if len(clauses) > 1 else clauses[0]
    return (
        f"-- Generated from proofs/ir/predicates.json by proofs/emit.py.\n"
        f"-- Do not edit by hand; edit the IR and re-run the emitter.\n"
        f"abbrev pub {pred['name']} : {fields} → Type 0\n"
        f"{pred['name']} {params} =\n    {body}\n"
    )


SMT2 = ROOT / "smt2"


def obligation_to_smt2(obligation):
    """The exact SMT-LIB2 solver script for an obligation.

    This is the engine's own `make_solver_script_from_obligation`, so the
    emitted .smt2 corpus file is the text the prover and certificate verify
    against.
    """
    import sys
    sys.path.insert(0, "/home/m/workspaces/z3-proof-engine")
    from z3proof.solver import make_solver_script_from_obligation

    script, _labels = make_solver_script_from_obligation(obligation)
    return script


def main():
    ir = json.loads(IR.read_text())
    OBLIGATIONS.mkdir(parents=True, exist_ok=True)
    SPECS.mkdir(parents=True, exist_ok=True)
    SMT2.mkdir(parents=True, exist_ok=True)
    for pred in ir["predicates"]:
        name = pred["name"]
        obligation = build_obligation(pred)
        (OBLIGATIONS / f"{name}.json").write_text(
            json.dumps(obligation, indent=2) + "\n"
        )
        (SPECS / f"{name}.antt").write_text(build_spec(pred))
        (SMT2 / f"{name}.smt2").write_text(obligation_to_smt2(obligation))
        print(f"emitted obligations/{name}.json, specs/{name}.antt and smt2/{name}.smt2")


if __name__ == "__main__":
    main()
