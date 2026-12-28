# Z3 formalization

`ResumeVerify.py` is an independent SMT encoding of the Lean model and
acceptance checker in [`../lean/ResumeVerify`](../lean/ResumeVerify). It uses
Z3 algebraic datatypes for the resume model and SMT sequences for lists. The
predicates in `Geometry.lean`, `Coverage.lean`, and `Policy.lean` are mirrored
directly; `check` and `ValidLayout` use the same conjunction, as in
`Check.lean` and `Soundness.lean`.

Run the general proofs:

```bash
python3 -m pip install -r z3/requirements.txt
python3 z3/ResumeVerify.py
```

Expected output:

```text
proved: check_sound
proved: check_margin_lower_bound
```

Add `--tests` to prove the closed regression checks mirroring
`lean/Tests.lean` (empty input, overhang, cluster chains, page groups, and the
0.5-inch margin lower bounds):

```bash
python3 z3/ResumeVerify.py --tests
```

The script proves `check_sound` by showing the negation of
`∀ d, check d → ValidLayout d` is unsatisfiable. This is a separate SMT trust
base from the Lean kernel and Rattle/AnTT proof; it does not replace either
export path.
