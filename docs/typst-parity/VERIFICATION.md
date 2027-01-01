# Typst-parity verification record

Generated from the recorded artifacts: `proofs/manifest.json`,
`docs/typst-parity/baselines.json`, `docs/typst-parity/reading-order.json`,
`docs/typst-parity/theme-export.json` and `docs/typst-parity/THEMES.md`.

## Proof gates

| Predicate | Verdict | Goal | Unsat core | Certificate SHA-256 | Verified |
| --- | --- | --- | --- | --- | --- |
| columnOrderValid | unsat | proved | a0,a1,a2,a3 | `3f5c221d7fcbc08ba5cd2f23ad0924efa1760016d8db20d1c3250760d95222f2` | True |
| coverage | unsat | proved | a0,a1,a2,a3,a4,a5 | `21cc437fb4060eb5efe358e4250e9d052cad63d9fd3f85c08e9e2050d3a44c68` | True |
| decorationContained | unsat | proved | a0,a1,a2,a3 | `7c81b2af5c1ebd80f4c67e81ae119afffe0dc65d401666504f88fd7724e93b58` | True |
| flowValid | unsat | proved | a0,a1,a2,a3,a4,a5 | `9f5345770cc75b57e08761788c602e266071dc21f878f99eebd5062a34b577b4` | True |
| regionLeafValid | unsat | proved | a0,a1,a2 | `973cb333307a76b49f4141d60a9fea4a98783ebd1fc1c10aa76b53889fba09e5` | True |
| regionValid | unsat | proved | a0,a1,a2,a3 | `8f4c961dcdf04d3d5de22f3f4654041062d624a634cbd5185636645b0292d4d0` | True |

Z3 corpus command: `PYTHONPATH=/home/m/workspaces/z3-proof-engine:/home/m/workspaces/z3-proof-engine/.z3lib python3 -m z3proof corpus proofs/smt2 --verify`
→ 6 files, `verdicts: {"unsat": 6}`, `certificates verified: 6/6`, exit 0.

Rattle lane: **open (RTP-06, RTP-19)** — corrected record. The Rattle kit and
the prebuilt checker are x86-64 ELF binaries and they **do run here** through
`qemu-x86_64-static` (see `docs/evidence.md`, "Correction"); the earlier "host
blocker" was wrong. With `qemu-x86_64` on `PATH`, the design §4 gate was run
for real (`scripts/acceptance_gate.py` → `acceptance.json`) and **4 of 9
themes pass while 5 are rejected by the proved checker**
(`error: rattle checker rejected the layout`). The shipped
`lib/specs/Lib.antt` pins the single-column geometry
(`blockGeometryValid`: `region.left ≡ margin ∧ region.right ≡ width − margin`;
`blockPairsValid`: document-order neighbours vertically ordered), which no
column layout can satisfy. The region-tree predicates
(`regionValid`, `regionLeafValid`, `columnOrderValid`, `flowValid`,
`decorationContained`, extended `coverage`) exist in the shared IR
(`proofs/ir/predicates.json`), the Z3 obligations, the generated AnTT specs
(`proofs/specs/`) and the Rust checker (`resume-proof/src/predicates.rs`), but
they are **not** yet in the proved Rattle checker (`lib/specs/Lib.antt`,
`lib/src/lib.rt`, `RR1`), and a re-proof is required to ship them.

## The nine theme fixtures — design §4 acceptance gate

| Theme | export | verify | page count = baseline | reading order (pdftotext) | Rattle gate | z3 gate |
| --- | --- | --- | --- | --- | --- | --- |
| classic | ok | ok | 1 = 1 | matched | ok | ok |
| moderncv | rejected | — | — | — | false | — |
| sb2nov | ok | ok | 1 = 1 | matched | ok | ok |
| engineering | rejected | — | — | — | false | — |
| deedy | rejected | — | — | — | false | — |
| modern-deedy | rejected | — | — | — | false | — |
| sidebar | rejected | — | — | — | false | — |
| compact | ok | ok | 1 = 1 | matched | ok | ok |
| academic | ok | ok | 1 = 1 | matched | ok | ok |

`export`/`verify` use `--rattle-checker prebuilt/resume_rattle_check-linux-x86_64`
(the proved checker, run through `qemu-x86_64`); the z3 gate is the certificate
re-check inside `verify` (RTP-18).

## The nine theme fixtures (export-pdf path, RTP-11/14)

| Theme | Pages | Reading order | Reading-order audit | Same bytes with preset |
| --- | --- | --- | --- | --- |
| classic | 1 | 43 words | matched | True |
| moderncv | 1 | 37 words | matched | True |
| sb2nov | 1 | 42 words | matched | True |
| engineering | 1 | 41 words | matched | True |
| deedy | 1 | 37 words | matched | True |
| modern-deedy | 1 | 37 words | matched | True |
| sidebar | 1 | 37 words | matched | True |
| compact | 1 | 42 words | matched | True |
| academic | 1 | 35 words | matched | True |

Typst baseline column: **blocked** — `typst` is not installed on this host;
ratified rattle-resume baselines are recorded instead (`baselines.json`
`page_count`).

## Verification commands

```sh
# qemu-x86_64 for the proved x86-64 checker on this aarch64 host
export PATH=/home/m/workspaces/rattle-resume-rattle-pdf/local-data/root/usr/bin:$PATH
cargo test --release --locked                       # 123 passed, 0 failed
python3 scripts/acceptance_gate.py                  # 4 passed, 5 failed (Rattle gate, see above)
python3 scripts/theme_export_check.py               # 9 rows, 0 failed
python3 scripts/reading_order_audit.py              # 9 rows, 0 failed
python3 scripts/theme_screenshots.py                # 9/9 screenshots
python3 scripts/theme_matrix.py                     # THEMES.md 9 rows
PYTHONPATH=/home/m/workspaces/z3-proof-engine python3 proofs/emit.py
PYTHONPATH=/home/m/workspaces/z3-proof-engine/.z3lib python3 proofs/prove_all.py  # 6 proved
```

## Middleware slice (RTP-06/19, no new proof) — RR2 region record

`cargo rattle check` and `cargo rattle build` pass on the shipped Rattle
sources with the RR2 region record and the region-aware checker (the
deferred `cargo rattle prove` is unchanged). `docs/proof-verdict/pending.json`
records the shipped source hashes and the record it supersedes. The built
(unproved) checker accepts `RR1` for the single-column themes and `RR2` for
all nine theme fixtures (`crates/resume-proof/tests/rr2.rs`). The prebuilt
proved checker still accepts `RR1` only (acceptance gate unchanged: 4/9).
