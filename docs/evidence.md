# rattle → Typst parity — evidence

Branch: `typst-parity` (local only; never pushed to `origin`).
Design: `/home/m/workspaces/rattle-typst-parity/docs/design.md`;
tasks: `/home/m/workspaces/rattle-typst-parity/docs/tasks.md`.

Every entry records the exact command, its result and the files it touched.

## Host toolchain (recorded once, RTP-01)

Host is **aarch64**. This matters: the Rattle proof kit and the prebuilt Rattle
checker are x86-64 binaries.

| tool | state | note |
| --- | --- | --- |
| `rustc` / `cargo` | `1.94.1` (`/home/m/workspaces/.tools/bin`) | release builds via `zig-cc` as linker |
| `typst` | **absent** | `typst --version` → `sh: 1: typst: not found`; no `typst` binary on the host; network is unavailable to install it |
| Poppler (`pdftotext`, `pdfinfo`, `pdffonts`) | **present (aarch64)** | extracted aarch64 poppler 22.12.0 to `/home/m/workspaces/.tools/poppler`, wrapped at `/home/m/workspaces/.tools/poppler/wrap` |
| Rattle proof kit | **x86-64 only** | `/home/m/workspaces/rt-x/rattle-x86_64-linux/cargo-rattle` (`cargo rattle 0.1.0-preview.2+af85f4ed9041`); the `rattle`/`antt`/`antt-core` ELF binaries are x86-64 machine code |
| `qemu-x86_64` | **absent / unusable** | `qemu-x86_64` not on PATH; the x86-64 loader `/lib64/ld-linux-x86-64.so.2` is missing so even a binfmt wrapper fails |
| prebuilt checker | **NOT runnable here** | `prebuilt/resume_rattle_check-linux-x86_64` is an x86-64 ELF (`e_machine=62`); the workflow tests **skip** it: `skipping: prebuilt x86-64 checker is not runnable on this host` (2 tests) |
| `z3-proof-engine` | **present** | `/home/m/workspaces/z3-proof-engine`, `PYTHONPATH=.z3lib python3 -m z3proof` (pure-Python z3, arch-independent) |

Build/test command used for every slice on this host:

```sh
cd /home/m/workspaces/rattle-resume
CC=/home/m/workspaces/.tools/bin/zig-cc \
CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER=/home/m/workspaces/.tools/bin/zig-cc \
PATH=/home/m/workspaces/.tools/poppler/wrap:$PATH \
cargo test --release --locked
```

Consequences of the recorded blockers:

- `rattle-resume export` / `verify` (which require the proved x86-64 checker)
  cannot run on this host; `export-pdf` and `export-rattle` do (no checker).
  The full acceptance gate (design §4) and the Rattle proof lane (RTP-06/19/20)
  are **blocked** on this host until an aarch64 checker and an aarch64 Rattle
  kit (or a working `qemu-x86_64` + x86-64 loader) are available.
- `typst` baselines cannot be produced here; the Typst columns are `null` with
  the blocker recorded, and the rattle-resume export baseline is recorded
  instead (`docs/typst-parity/baselines.json`).

## RTP-03 — branch and baseline

- `git checkout -b typst-parity` — created from `main` at `e28f0f2`.
- Baseline `cargo test --release --locked`: all workspace suites pass
  (resume-model 24, resume-layout 27, resume-pdf 11, resume-proof 13,
  resume-cli 19); the two checker-dependent workflow tests are skipped on
  aarch64 (see toolchain table).

## RTP-04 — `LayoutNode` enum

- `crates/resume-model/src/layout.rs`: `NodeKind { stack, row, columns, grid,
  overlay, bleed, blocks }`, `Flow { synchronized, flowing }`, `LayoutNode`,
  `Document.layout: Option<LayoutNode>`, `validate_layout` (fractions as
  integer weights, gutter bounds, one block → exactly one leaf, ids in declared
  document order, unique region names, depth ≤ 8, node cap 128, unknown fields
  rejected). Committed `4193fc1`.
- schema: `SCHEMA = 2`, `SCHEMA_MIN = 1`; a layout tree requires schema 2;
  schema 1 documents stay valid unchanged.
- tests: `crates/resume-model/tests/validation.rs`
  (`layout_tree_accepts_a_valid_two_column_tree`,
  `layout_tree_rejects_unknown_ids_missing_ids_and_duplicates`,
  `layout_tree_rejects_bad_column_fields_and_names`,
  `layout_tree_rejects_deep_and_unknown_fields`).

## RTP-05 — region resolution

- `crates/resume-layout/src/regions.rs`: `resolve(doc, profile)` →
  `Regions { band_height, group: Group { flow, columns }, named }`;
  `split_columns` (integer floor division; last column takes the remainder).
- A document without `layout` resolves to the same root stack
  (`margin .. width - margin`) as schema v1, so existing fixtures' `RR1` output
  is unchanged (verified: `examples/resume.json` and `examples/cv.json` bundles
  still replay byte-for-byte in `workflow.rs`). Committed `4193fc1`.

## RTP-02 — theme corpus

- `scripts/gen_theme_fixtures.py` writes the 9 fixture documents
  `examples/themes/{classic,moderncv,sb2nov,engineering,deedy,modern-deedy,sidebar,compact,academic}.json`.
  Each is schema 2 with a `layout` region tree (single-column stack for
  classic/sb2nov/compact/academic; two-column synchronized for
  moderncv/engineering/sidebar; bleed band + two columns for
  deedy/modern-deedy) whose leaf block ids are in document order.
- Acceptance: each validates against `resume-model`.
  `crates/resume-model/tests/validation.rs::theme_fixtures_all_validate_against_schema_v2`
  → `cargo test --release --locked -p resume-model theme_fixtures` → **ok (1
  passed)**. 9 files.

## RTP-01 — toolchain and baselines

- `typst --version` → `sh: 1: typst: not found`; no `typst` binary on the host
  and no network to install it. **Blocker recorded** (see toolchain table);
  the design's fallback applies: recorded rattle-resume baselines are used.
- Poppler is present as aarch64 wrappers at
  `/home/m/workspaces/.tools/poppler/wrap`; `pdftotext -v` → 22.12.0;
  `pdfinfo` reports `Pages: N`.
- `scripts/bench_ci.py` extended with `make_typst_theme(doc)` — the Typst
  renderer for theme fixtures (region tree → `#grid` columns with the declared
  width weights, `#block(width: 100%, height: H)` for bleed bands, block
  statements per leaf), alongside the existing `make_typst()`.
- `scripts/theme_baseline.py` writes `docs/typst-parity/baselines.json` with
  9 rows (one per theme), each with `page_count`, `reading_order` (from
  `pdftotext -raw`), `declared_order` (layout leaf order), and `typst_*`
  columns `null` + `typst_blocker`. Reproducible command:
  `python3 scripts/theme_baseline.py` (needs `target/release/rattle-resume`
  and Poppler on PATH).
- Result: 9 rows; page counts all 1, reading orders non-empty
  (classic 43, moderncv/sb2nov/engineering/deedy/modern-deedy/sidebar/compact
  42, academic 35). Run: `python3 scripts/theme_baseline.py` → `wrote
  docs/typst-parity/baselines.json with 9 rows`.
