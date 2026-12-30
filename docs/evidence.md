# rattle → Typst parity — evidence

Branch: `typst-parity` (local only; never pushed to `origin`).
Design: `/home/m/workspaces/rattle-typst-parity/docs/design.md`;
tasks: `/home/m/workspaces/rattle-typst-parity/docs/tasks.md`.

Every entry records the exact command, its result and the files it touched.

## Host toolchain (recorded once, RTP-01)

| tool | state | note |
| --- | --- | --- |
| `rustc` / `cargo` | `1.94.1` (`/home/m/workspaces/.tools/bin`) | release builds via `zig-cc` as linker |
| `typst` | **absent** | `typst --version` → `sh: 1: typst: not found` |
| Poppler (`pdftotext`, `pdfinfo`, `pdffonts`) | **recovered** | extracted from `/tmp/poppler-debs/*.deb` (aarch64, poppler 22.12.0) into `/home/m/workspaces/.tools/poppler`, wrapped at `/home/m/workspaces/.tools/poppler/wrap` |
| Rattle proof kit | present | `/home/m/workspaces/rt-x/rattle-x86_64-linux/cargo-rattle` (`cargo rattle 0.1.0-preview.2+af85f4ed9041`) |
| `z3-proof-engine` | present | `/home/m/workspaces/z3-proof-engine`, `PYTHONPATH=.z3lib python3 -m z3proof` |
| prebuilt checker | runnable | `prebuilt/resume_rattle_check-linux-x86_64` prints `verdict=true` on this host |

Build/test command used for every slice on this host:

```sh
cd /home/m/workspaces/rattle-resume
CC=/home/m/workspaces/.tools/bin/zig-cc \
CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER=/home/m/workspaces/.tools/bin/zig-cc \
PATH=/home/m/workspaces/.tools/poppler/wrap:$PATH \
cargo test --release --locked
```

## RTP-03 — branch and baseline

- `git checkout -b typst-parity` — created from `main` at `e28f0f2`.
- Baseline `cargo test --release --locked` on `main` content: all workspace
  suites pass (resume-model 23, resume-layout 27, resume-pdf 11, resume-proof
  13, resume-cli 19). Command above; Poppler wrappers present.

## RTP-01 — toolchain and baselines

- `typst --version` → `sh: 1: typst: not found`; no `typst` binary anywhere on
  the host (`find / -xdev -iname '*typst*'` → empty). The design's fallback
  applies: **blocker recorded and recorded baselines used** until a Typst
  binary is available.
- Poppler was absent from `PATH`; the aarch64 `poppler-utils` +
  `libpoppler126` debs already present in `/tmp/poppler-debs` were extracted to
  `/home/m/workspaces/.tools/poppler` and wrapped. `pdftotext -v` →
  `pdftotext version 22.12.0`; `pdfinfo resume.pdf` → `Pages: 1`.
- `scripts/bench_ci.py` extended with `make_typst_theme()` (theme renderer for
  the 9 presets: columns, sidebar band, rules) alongside the existing
  `make_typst()`.
- `scripts/theme_baseline.py` writes `docs/typst-parity/baselines.json` with 9
  rows (page count, reading order, reproducible command). Page counts and
  reading orders are produced from the rattle-resume export with Poppler
  `pdftotext -raw`; the Typst column is `null` with the recorded blocker.

## RTP-02 — theme corpus

`examples/themes/<name>.json` for the 9 themes; see `docs/typst-parity/THEMES.md`.

## RTP-04 — `LayoutNode` enum

- `crates/resume-model/src/layout.rs`: `NodeKind { stack, row, columns, grid,
  overlay, bleed, blocks }`, `Flow { synchronized, flowing }`, `LayoutNode`,
  `Document.layout: Option<LayoutNode>`, `validate_layout` (fractions as
  integer weights, gutter bounds, one block → exactly one leaf, ids in declared
  document order, unique region names, depth ≤ 8, node cap 128, unknown fields
  rejected).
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
  still replay byte-for-byte in `workflow.rs`).
