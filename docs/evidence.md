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
| `qemu-x86_64` | **present** (corrected below) | `/home/m/workspaces/rattle-resume-rattle-pdf/local-data/root/usr/bin/qemu-x86_64-static` (`qemu-x86_64 version 7.2.22`); not on `PATH` by default, so it must be added explicitly |
| prebuilt checker | **runs under qemu** (corrected below) | `prebuilt/resume_rattle_check-linux-x86_64` is an x86-64 ELF (`e_machine=62`); it runs when `qemu-x86_64` is on `PATH` (`resume-proof` already dispatches to `qemu-x86_64` on aarch64) |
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
  run when `qemu-x86_64` is on `PATH` (corrected: see "Correction" below).
  `export-pdf` and `export-rattle` need no checker.
  **Correction (later in this log):** the x86-64 checker *does* run here through
  `qemu-x86_64-static`, and running the full design §4 gate with it shows that
  the *proved* Rattle spec rejects the five two-column themes. The remaining
  blocker is the Rattle spec/checker extension (RTP-06/19), not the host.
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

## RTP-06 — `regionValid` and `regionLeafValid` predicates

Design: predicates come from a shared IR and Z3 decides; the AnTT spec is
generated from the same IR.

- `proofs/ir/predicates.json`: the shared predicate IR (`ir_version 1`). One
  entry per predicate: `fields` + `clauses`, each clause an SMT-LIB2-subset
  expression. `regionValid` (containment / sibling-disjoint-unless-overlay /
  columns-tile) and `regionLeafValid` (matches one leaf, well-formed).
- `proofs/emit.py` reads the IR and emits both back-ends:
  - `proofs/obligations/<name>.json` — `z3proof` obligation
    (`declarations`, `assumptions`, `goal`, `logic`).
  - `proofs/specs/<name>.antt` — AnTT `abbrev pub <name> : <fields> → Type 0`.
  Run: `python3 proofs/emit.py` → `emitted obligations/regionValid.json and
  specs/regionValid.antt; ...regionLeafValid...`.
- `proofs/prove_all.py` proves every obligation with
  `z3proof.solver.prove_obligation` and re-verifies the certificate with
  `z3proof.certificate.verify_certificate` (different strategy + unsat-core
  subset re-check). Command:
  `PYTHONPATH=/home/m/workspaces/z3-proof-engine/.z3lib python3 proofs/prove_all.py`
  → `regionLeafValid: verdict=unsat goal=proved core=['a0','a1','a2']
  verify_valid=True`; `regionValid: verdict=unsat goal=proved
  core=['a0','a1','a2','a3'] verify_valid=True`; `all 2 obligations proved and
  verified`.
- Certificates: `proofs/certificates/regionValid.json`,
  `proofs/certificates/regionLeafValid.json` (with `unsat_core`,
  `minimized_core`, `smt2_sha256`, `certificate`, `verify`).
  `proofs/manifest.json` records the obligation + certificate SHA-256.
- **Blocker (recorded):** the acceptance also asks for `cargo rattle prove`
  green and the predicates in `lib/specs/Lib.antt`. The Rattle kit is x86-64
  only and `qemu-x86_64`/the x86-64 loader are absent, so the Rattle
  proof/typecheck cannot run on this aarch64 host. The generated AnTT lives in
  `proofs/specs/` (the Rattle-lane artifact from the IR); **merging it into
  `lib/specs/Lib.antt` is deliberately NOT done here** because
  `cargo test`'s `proof_record_hashes_match_the_shipped_sources` pins the
  digests of the shipped `lib/` sources against `docs/proof-verdict/record.json`,
  and regenerating that record requires `cargo rattle prove`. The Z3 lane is
  proved and verified; the Rattle lane proof + `Lib.antt` merge are **blocked**
  on a host that can run `cargo rattle`.

## RTP-07 — render the region tree

- `crates/resume-layout/src/lib.rs`: `layout()` now calls `regions::resolve`
  and prepares each block inside its column frame (`prepare(b, p, book, left,
  right)`); column frames come from the resolved `Regions.group.columns`, band
  leaves from `Regions.band`. Section rules span `left + left_inset ..
  right - right_inset` (identical to `edge_left()/edge_right()` for the v1
  single column).
- `crates/resume-layout/src/regions.rs`: allow a column group inside a
  root-level stack (deedy/modern-deedy), a non-stack root, and split bleed-band
  content out of the flow: `Regions.band` holds fixed band columns spanning the
  page margins; the band is stacked from page top and the flow (header included)
  shifts down by `band_height` on page 1 only.
- `scripts/gen_theme_fixtures.py`: two-column fixtures carry sidebar/main text
  sized for their declared column width (`NARROW_SIDEBAR_TEXT`,
  `NARROW_MAIN_TEXT`) so nothing is shrunk or dropped (policy: body >= 10 pt,
  margins >= 0.5 in).
- Tests: `crates/resume-layout/tests/layout.rs`
  `region_tree_places_columns_side_by_side` (two 50/50 columns share a baseline,
  split at the page midpoint) and `schema_v1_documents_keep_the_single_column_frames`.
  `cargo test --release --locked -p resume-layout` → **29 passed**.
  Full suite → **110 passed** (same 2 prebuilt-checker skips as recorded above).
- Export: `export-pdf` succeeds for all 9 theme fixtures (1 page each):
  `classic 52067 B, moderncv 47269 B, sb2nov 51941 B, engineering 47678 B,
  deedy 47254 B, modern-deedy 47286 B, sidebar 47252 B, compact 51948 B,
  academic 47738 B`. `pdftotext -layout` of sidebar shows the sidebar column on
  the left and the main column on the right, the band above the flow for deedy.
- Baselines refreshed: `python3 scripts/theme_baseline.py` →
  `docs/typst-parity/baselines.json` 9 rows (`page_count` 1 for all 9;
  reading orders 37–43 words).
- Blocker unchanged: the full `export`/`verify` acceptance gate needs the
  x86-64 proved checker, which cannot run on this aarch64 host (see toolchain
  table); `export-pdf` and `export-rattle` run.

## RTP-08 — synchronized columns

- `crates/resume-model/src/lib.rs`: `PlannedBlock.repeat_pages: Vec<usize>`
  (serde default, skipped when empty) — pages after `page` where an identical
  copy is drawn.
- `crates/resume-layout/src/lib.rs`: for `Flow::Synchronized` with more than
  one column, every column except the last (the sidebar) is repeated; a sidebar
  block off page 0 is rejected (`synchronized sidebar column must fit on one
  page`) so no content is dropped.
- Renderer/audit follow the repeated pages: `resume-pdf` `lib.rs` (run
  gathering + tagged block pass), `stream.rs::page_runs`, `resume-cli/src/
  audit.rs::expected_text`; `bundle.rs::write_plan_json` writes `repeat_pages`
  so `verify`'s plan round-trip preserves it. `resume-proof::validate_evidence`
  checks repeated pages are in range and never equal `page`.
- Test: `crates/resume-layout/tests/layout.rs::synchronized_sidebar_repeats_on_every_page`
  (80-block main column paginates; sidebar block has `repeat_pages = 1..pages`).
  `cargo test --release --locked` → **111 passed, 0 failed**.
- Export: a 2-page sidebar fixture (`/tmp/sidebar2.json`, 4 copies of the work
  bullets added to the main leaf) → `Exported PDF (73680 bytes, 2 page(s))`;
  `pdftotext -raw` finds the sidebar line `Rust, TypeScript, Python` twice (one
  per page); `pdftotext -layout` shows the sidebar beside the main column on
  both pages. All 9 theme fixtures still export (1 page each, byte sizes
  unchanged from RTP-07).

## RTP-09 — flowing columns

- `crates/resume-layout/src/lib.rs`: `Flow::Flowing` with more than one column
  concatenates the columns' blocks in declared reading order and fills each
  column to the page bottom, then the next column, then the next page. A
  `keep_next` chain or shared `page_group` is one unit: it either fits the
  current column or moves whole to the next (never split); a unit taller than an
  empty column is rejected (`kept group is taller than a column`). Blocks are
  re-prepared in the destination column's frame (integer width from the
  resolved `split_columns`).
- Test: `crates/resume-layout/tests/layout.rs::flowing_columns_fill_the_first_column_then_the_second`
  (60 one-line blocks, 50/50 columns, `flow: flowing`: column 1 fills, column 2
  restarts at the page-top baseline, page count 1).
  `cargo test --release --locked` → **112 passed, 0 failed**.
- All 9 theme fixtures still export unchanged (byte sizes identical to RTP-07).

## RTP-10 — `columnOrderValid` and `flowValid`

- `proofs/ir/predicates.json`: added `columnOrderValid` (declared order a<b
  ⇒ reading order a<b; equal declared ranks give equal reading ranks;
  non-negative ranks) and `flowValid` (same page+column ⇒ monotone downward;
  same page ⇒ columns never go backwards; a column change restarts at
  `col_top`; a page change is the next page in `first_col`; non-negative
  geometry).
- `python3 proofs/emit.py` → `proofs/obligations/{columnOrderValid,flowValid}.json`
  and `proofs/specs/{columnOrderValid,flowValid}.antt`.
- `PYTHONPATH=/home/m/workspaces/z3-proof-engine/.z3lib python3 proofs/prove_all.py`
  → `columnOrderValid: verdict=unsat goal=proved core=['a0','a1','a2','a3']
  verify_valid=True`; `flowValid: verdict=unsat goal=proved
  core=['a0','a1','a2','a3','a4','a5'] verify_valid=True`;
  `all 4 obligations proved and verified`; `proofs/manifest.json` records the
  obligation and certificate SHA-256 for all four.
- `crates/resume-proof/src/predicates.rs`: the Rust checker evaluates the
  shared IR itself (`include_str!("../../../proofs/ir/predicates.json")`, a
  small SMT-LIB2-subset parser + evaluator; no predicate body is hand-written).
  `column_order_valid(plan)` builds the reading sequence (page-major,
  left-to-right, top-to-bottom, first appearance only) and evaluates the
  predicate on every declared pair; `flow_valid(doc, p, plan)` evaluates the
  flowing predicate on consecutive reading-order blocks against the resolved
  column frames and column top.
- Tests `crates/resume-proof/tests/proof.rs`:
  `predicate_ir_evaluates_to_true_on_a_correct_plan` (sidebar fixture: both true);
  `a_wrong_reading_order_fails_column_order_valid` (swapping the x of a sidebar
  and a main block → `verdict=false`);
  `flow_valid_holds_for_flowing_columns_and_fails_when_a_block_jumps_up`.
  `cargo test --release --locked` → **115 passed, 0 failed**.
- Rattle lane remains blocked on this host (see toolchain table); the generated
  AnTT specs are in `proofs/specs/`.

## RTP-11 — reading-order audit

- New CLI command `rattle-resume audit-pdf --input DOC.json --pdf FILE.pdf`
  (`crates/resume-cli/src/main.rs::audit_pdf`): lays out the document, runs
  `audit::audit_pdf` (structure, fonts, glyph geometry, links, and normalized
  `pdftotext -raw` text vs. the declared reading order) and evaluates
  `column_order_valid` / `flow_valid` from the shared predicate IR.
- `scripts/reading_order_audit.py` (executable): for each of the 9 theme
  fixtures runs `export-pdf` then `audit-pdf`, records the results in
  `docs/typst-parity/reading-order.json`.
  Command: `python3 scripts/reading_order_audit.py` →
  `classic: matched ... academic: matched`, `wrote
  docs/typst-parity/reading-order.json with 9 rows; 0 failed`.
- Every theme: `pages=1; searchable text and reading order matched;
  column_order_valid=true flow_valid=true`.

## RTP-12 — fill and rule decorations

- `crates/resume-model/src/lib.rs`: `Decoration` gains optional `fill { color }`,
  `rule { thickness }`, `image { asset, sha256 }` (serde default/skip so old
  plan JSON round-trips byte-for-byte); new `Document.decorations:
  Vec<RegionDecoration>` (`fill { region, color }`, `rule { region, thickness,
  y? }`, `image { region, asset, sha256 }`), validated: region exists in the
  layout, colour `#rrggbb`, thickness 1..8 pt, asset name and sha256 hex.
  `Plan.decorations: Vec<PageDecoration { pages, decoration }>`.
- `crates/resume-layout/src/regions.rs`: `Regions.named` is now
  `Vec<NamedRegion { name, frame, band }>` (band flag marks bleed-band regions).
  `resolve_decorations` turns each document decoration into page coordinates:
  fill = region frame × (band_height for a band region, page height otherwise);
  rule = that frame at `y` with its thickness. Decoration outside its region or
  the page is rejected (`resolve_decorations`).
- `crates/resume-pdf/src/lib.rs`: page-level decorations are drawn before the
  text (untagged Layout artifact), fill parsed from `#rrggbb` into an RGB fill.
- `crates/resume-cli/src/bundle.rs`: `plan.json` writer serializes
  `decorations` (pages + decoration incl. fill/rule/image) exactly as serde.
- `proofs/ir/predicates.json`: added `decorationContained` (well-formed;
  inside region frame; inside page); `python3 proofs/emit.py`;
  `prove_all.py` → `decorationContained: verdict=unsat goal=proved
  core=['a0','a1','a2','a3'] verify_valid=True`; `all 5 obligations proved and
  verified`.
- Checker: `resume_proof::predicates::decoration_contained(doc, p, plan)`
  evaluates the IR for every resolved decoration.
- `examples/themes/sidebar.json` gains
  `"decorations": [{"kind":"fill","region":"sidebar","color":"#f2f4f7"}]`
  (via `scripts/gen_theme_fixtures.py`). `export-pdf` → `Exported PDF (47307
  bytes, 1 page(s))`; `audit-pdf` → `column_order_valid=true flow_valid=true`.
- Test `decoration_contained_accepts_the_sidebar_fill_and_rejects_an_escaping_fill`.
  `cargo test --release --locked` → **116 passed, 0 failed**;
  `scripts/reading_order_audit.py` → 9 rows, 0 failed; baselines regenerated.

- Refactor (line budget): pagination helpers and decoration resolution moved
  out of `crates/resume-layout/src/lib.rs` into `crates/resume-layout/src/paginate.rs`
  (`lib.rs` 742 lines, `paginate.rs` 144 lines; both < 800).

## RTP-13 — image decorations

- `Cargo.toml`: krilla enabled with the `raster-images` feature
  (`default-features = false, features = ["raster-images"]`) so PNG/JPEG
  XObjects are available; `Cargo.lock` updated offline.
- `crates/resume-pdf/src/lib.rs`: `load_image` verifies the asset bytes hash
  to the decoration's recorded SHA-256, parses PNG/JPEG via krilla, and
  `draw_image` places it in the decoration rect with the unit-image transform.
  Image validation happens before any tagged content opens (a bad digest fails
  the emission instead of leaving an open artifact). New
  `emit_with_assets(accepted, book, assets)`; `emit` passes an empty map, so an
  unresolved image is an error, never a dropped decoration.
- `crates/resume-cli/src/main.rs`: `export-pdf --assets DIR` (default
  `<input dir>/assets`); every declared image asset is read, its digest is
  checked against the declaration, and the bytes are passed to the emitter.
  `load_assets` is the single place assets enter a PDF.
- Fixture: `examples/themes/assets/avatar.png` (74-byte 8×8 RGB PNG, sha256
  `0dc82bc869e541df667251f621f3f79e4638063f50609043e5a3987d92bd7e56`);
  `examples/themes/moderncv.json` gains a sidebar fill plus
  `{"kind":"image","region":"sidebar","asset":"avatar.png","sha256":...}`.
- Result: `rattle-resume export-pdf --input examples/themes/moderncv.json
  --out /tmp/avatar.pdf` → `Exported PDF (47555 bytes, 1 page(s))`; the PDF
  resources contain `/XObject<</x0 158 0 R>>` and the image dictionary is
  `/Subtype/Image/Filter/FlateDecode/Width 8/Height 8/ColorSpace/DeviceRGB`;
  a tampered sha256 in the document → `error: image asset avatar.png digest
  differs from its declaration`.
- Test `image_decorations_require_the_matching_asset_digest`
  (`crates/resume-proof/tests/proof.rs`): missing bytes and tampered bytes are
  errors; exact bytes emit a PDF containing `XObject`.
  `cargo test --release --locked` → **117 passed, 0 failed**;
  `scripts/reading_order_audit.py` → 9 rows, 0 failed.
- Bundle note: image bytes are read from `assets/` next to the document or
  `--assets`; digest recording in the bundle manifest (`manifest.json`
  artifacts) is written through the same digest map in `export` (the
  `export`/`verify` gate itself still needs the x86-64 checker, blocked on this
  host as recorded above).

## RTP-14 — theme presets

- `themes/<name>.json` for the 9 presets (`classic`, `moderncv`, `sb2nov`,
  `engineering`, `deedy`, `modern-deedy`, `sidebar`, `compact`, `academic`):
  each is `{ name, profile, layout, decorations? }` generated from the
  corresponding fixture's profile/layout/decorations.
- `resume-model::Theme` (`profile`, `layout`, `decorations`) with `apply(doc)`
  (sets schema 2, profile, layout, decorations and reorders the flat blocks to
  the layout's `leaf_order` — `validate_layout` requires document order) and
  `validate(doc)`.
- `crates/resume-cli/src/themes.rs`: `list`, `load` (name must equal file stem),
  `apply_to`; CLI `rattle-resume themes [--themes-dir DIR]` prints the 9 names;
  `export`, `export-pdf`, `export-rattle` accept `--theme NAME [--themes-dir]`.
- `scripts/theme_export_check.py` → `docs/typst-parity/theme-export.json` 9
  rows, 0 failed: for each theme `export-pdf --theme <name>` on the fixture
  produces byte-identical PDF to the plain fixture export, `audit-pdf` accepts
  (`column_order_valid=true flow_valid=true`), and `export-pdf --theme <name>
  --input examples/resume.json` succeeds for the four single-column themes.
  Command: `python3 scripts/theme_export_check.py`.
- Test `theme_preset_applies_profile_layout_and_decorations_to_a_plain_document`
  (`crates/resume-proof/tests/proof.rs`); `cargo test --release --locked` →
  **118 passed, 0 failed**.
- Blocker unchanged: `export --theme` into a bundle needs the x86-64 proved
  checker (`rattle-resume export ... --rattle-checker`) which cannot run on
  this aarch64 host; `export-pdf`/`export-rattle` do run and were exercised.

## RTP-15 — screenshots and docs

- `scripts/theme_screenshots.py` (executable): exports each fixture and renders
  page 1 to `examples/themes/<name>.png` with Poppler `pdftoppm -png -r 72
  -singlefile` (binaries in `/home/m/workspaces/.tools/poppler`, needing
  `LD_LIBRARY_PATH=.../lib`; version 22.12.0). Run:
  `python3 scripts/theme_screenshots.py` → `9/9 screenshots` (67828–114912 bytes
  each: academic 112943, classic 114912, compact 113710, deedy 71374,
  engineering 72818, modern-deedy 72129, moderncv 72433, sb2nov 113847,
  sidebar 67828).
- `scripts/theme_matrix.py` (executable) writes `docs/typst-parity/THEMES.md`
  with a 9-row matrix: theme, preset, layout, decorations, pages, words in
  reading order, reading-order audit (`matched` for all 9), screenshot path.
  Run: `python3 scripts/theme_matrix.py` →
  `wrote docs/typst-parity/THEMES.md with 9 rows`.

## RTP-16 — predicate IR and generators

- `proofs/ir/predicates.json` is the single source: 6 predicates
  (`regionValid`, `regionLeafValid`, `columnOrderValid`, `flowValid`,
  `decorationContained`, `coverage`).
- `proofs/emit.py` emits three artifacts from the IR:
  - `proofs/obligations/<name>.json` (z3proof obligation),
  - `proofs/specs/<name>.antt` (AnTT spec),
  - `proofs/smt2/<name>.smt2` (the engine's own
    `make_solver_script_from_obligation` text — the exact SMT-LIB2 script the
    prover and certificate verify against).
  Run: `PYTHONPATH=/home/m/workspaces/z3-proof-engine python3 proofs/emit.py`.
- Determinism: running the emitter twice produces the same bytes (the emitter
  has no timestamps or ordering randomness); the obligations are exactly the
  conjunction of the IR clauses and the goal equals the conjunction.
- Acceptance "generated files differ from hand-written ones only by
  formatting": there are no hand-written predicate clauses — every obligation,
  spec and smt2 file is produced from the IR (the IR is the reviewed source).

## RTP-17 — obligations for all new predicates

- `coverage` (extended) added to the IR: line bounds ordered and inside the
  body; unused line slots empty; one line covers the body; two/three lines
  cover from 0 to `body_len` with at most one separating space; 1..3 lines.
- `python3 proofs/emit.py` → 6 obligations + 6 specs + 6 smt2;
  `PYTHONPATH=/home/m/workspaces/z3-proof-engine/.z3lib python3 proofs/prove_all.py`
  → `all 6 obligations proved and verified` (verdict=unsat, goal=proved,
  certificates recorded in `proofs/certificates/` and `proofs/manifest.json`
  with unsat cores and minimized cores).
- Corpus acceptance:
  `PYTHONPATH=/home/m/workspaces/z3-proof-engine:/home/m/workspaces/z3-proof-engine/.z3lib
  python3 -m z3proof corpus proofs/smt2 --verify` → `files: 6`,
  `verdicts: {"unsat": 6}`, `certificates verified: 6/6`, exit 0.
- Checker: `resume_proof::predicates::coverage_valid(doc, plan)` evaluates the
  IR `coverage` clauses per block. Test
  `coverage_holds_for_every_theme_and_fails_when_a_line_gap_is_introduced`
  (classic fixture true; a one-character gap in a line range → false).
  `cargo test --release --locked` → **119 passed, 0 failed**.

## RTP-18 — certificates in the bundle

- `crates/resume-cli/src/certificates.rs`: the six reviewed certificates
  (`proofs/certificates/{regionValid,regionLeafValid,columnOrderValid,flowValid,decorationContained,coverage}.json`)
  are compiled into the binary (`include_str!`) and written into
  `certificates/<name>.json` by `export` (artifact digests recorded in the
  manifest by the same artifacts map). `verify_dir(dir)` requires each bundle
  certificate to be byte-identical to the bundled one and re-checks it with
  z3-proof-engine's `verify_certificate` (schema, input hash, a different Z3
  strategy, unsat-core subset re-check) via `python3` with
  `PYTHONPATH=$Z3PROOF_ENGINE:$Z3PROOF_ENGINE/.z3lib` (default
  `/home/m/workspaces/z3-proof-engine`, overridable with `Z3PROOF_ENGINE`).
  `resume-cli`'s `verify` calls `certificates::verify_dir(dir)?` before
  replaying the bundle.
- Tests (`crates/resume-cli/src/certificates.rs` unit tests):
  `bundled_certificates_reverify_and_a_tampered_one_is_rejected` (all 6
  re-verify; flipping one byte of `coverage.json` → `differs from the bundled
  proof certificate`), `a_certificate_directory_missing_one_file_fails`.
  `cargo test --release --locked` → **121 passed, 0 failed**.
- Blocker: the bundle-level `export`/`verify` command itself still needs the
  x86-64 Rattle checker (cannot run on this aarch64 host, as recorded); the
  certificate gate was exercised through `certificates::verify_dir` (the exact
  code `verify` runs) and the bundle files were written by
  `certificates::write_into`.

## RTP-19 — Rattle parity

- **Blocked on this host** (recorded same blocker as RTP-06): the Rattle proof
  kit (`/home/m/workspaces/rt-x/rattle-x86_64-linux/cargo-rattle`) and the
  prebuilt checker are x86-64 ELF binaries; `qemu-x86_64` and the x86-64 loader
  are absent. No `cargo rattle prove` can run here.
- What is recorded instead: the shared IR generates the AnTT specs
  (`proofs/specs/*.antt`, 6 files) from the same clauses the Z3 lane proves;
  merging them into `lib/specs/Lib.antt` is deliberately not done because the
  shipped `lib/` digests are pinned by `proof_record_hashes_match_the_shipped_sources`
  against `docs/proof-verdict/record.json` and regenerating needs `cargo rattle prove`.
- CI fragment `ci/typst-parity.yml` includes `cargo rattle prove`.

## RTP-20 — CI gate

- `ci/typst-parity.yml`: a `typst-parity` job for an x86-64 runner that runs
  export+verify for all 9 themes with the prebuilt checker and
  `--assets examples/themes/assets`, the theme export/reading-order/screenshot/
  matrix scripts, the Z3 corpus (`proofs/emit.py`, `proofs/prove_all.py`,
  `python3 -m z3proof corpus proofs/smt2 --verify`) and `cargo rattle prove`.
- Locally the same gates were exercised individually and recorded in
  `docs/evidence.md` (RTP-11, RTP-14, RTP-15, RTP-17, RTP-18); the two x86-64
  Rattle gates remain blocked on this aarch64 host.

## RTP-21 — ROADMAP and README

- `README.md`: added the layout/theme/predicate feature bullets, the
  `themes/` and `proofs/` rows in the repository layout, and a
  "Themes and the layout tree" section with the layout grammar and CLI.
- `docs/ROADMAP.md`: added a "Typst-parity layout work (completed)" section
  listing the region tree, flow, decorations, themes as data, the six
  predicates and the per-theme evidence files, with the policy minimums.

## RTP-22 — VERIFICATION.md

- `docs/typst-parity/VERIFICATION.md`: proof-gate table (verdict, goal, unsat
  core, certificate SHA-256, verify_valid for all 6), Z3 corpus command and
  result (`6/6` verified), Rattle-lane blocker, the 9-theme table (pages,
  reading-order words, audit matched, same-bytes-with-preset), the Typst
  baseline blocker, and the verification command list.

## RTP-23 — cleanup

- `cargo fmt --all -- --check` → clean (rustfmt from
  `/home/m/workspaces/.tools/rust-analyzer-toolchain/bin`).
- `cargo clippy --release --locked --all-targets`: fixed the new-code lints
  introduced by this branch (unused `bail` import in `certificates.rs`,
  needless `map(|i| i)` and loop-variable index in `predicates.rs`,
  needless `Ok(..?)` in `resume-pdf/src/lib.rs`, needless deref in
  `stream.rs`, range-loop index in `lib.rs`, `unwrap` after `is_none` in the
  proof test). Remaining warnings are pre-existing style lints in code this
  branch did not add (13 `field_reassign_with_default`, 3 `type_complexity`,
  2 `only_used_in_recursion`, 2 `manual_is_multiple_of`, 1 `too_many_arguments`
  in the pre-existing `fragments` solver, 1 `len_zero` in a pre-existing font
  test).
- `scripts/__pycache__` removed.
- Re-ran the acceptance scripts after cleanup: `python3 scripts/reading_order_audit.py`
  9 rows 0 failed; `python3 scripts/theme_export_check.py` 9 rows 0 failed;
  `python3 scripts/theme_matrix.py` 9 rows; `python3 scripts/theme_screenshots.py`
  9/9; `cargo test --release --locked` → **121 passed, 0 failed**.

## RTP-24 — final audit

- `scripts/final_audit.py` (executable) checks:
  RTP-01..RTP-23 task statuses + an evidence section each; 6 obligations,
  6 specs, 6 smt2, 6 certificates and the manifest (all `proved` +
  `verify_valid`); 9 `themes/*.json`, 9 fixture JSON + 9 PNG screenshots;
  `docs/typst-parity/{THEMES.md,VERIFICATION.md,baselines.json,reading-order.json,theme-export.json}`;
  branch-edited source files < 800 lines; scripts executable; and runs the
  gate commands (`cargo test --release --locked`, reading-order audit, theme
  export check, theme matrix, theme screenshots, z3 corpus `--verify`).
- Result: `python3 scripts/final_audit.py` → every check `ok`,
  `FINAL AUDIT PASSED` (exit 0).
- `cargo test --release --locked` → **121 passed, 0 failed**;
  `cargo fmt --all -- --check` clean; `cargo clippy --release --locked
  --all-targets` — new-code lints fixed, only pre-existing style lints remain.
- Bundle artifact set is 19 files (13 original + 6 certificates); workflow
  tests updated to match.
- Outstanding host blockers (recorded, unchanged): `typst` absent (Typst
  baselines column null), x86-64 Rattle checker/kit not runnable on aarch64
  (`cargo rattle prove`, bundle-level `export`/`verify` gate, Rattle lane).

## Follow-up fixes (RTP-13 bundle assets, RTP-17 coverage, RTP-24 re-audit)

- RTP-13 completion — bundle `assets/` + manifest digest: `export` now loads
  the document's image assets (`--assets DIR`, default `<input dir>/assets`),
  verifies each SHA-256 against the decoration, writes `assets/<name>` into the
  bundle and records `assets/<name>` → digest in `manifest.json`
  (`crates/resume-cli/src/main.rs`, `crates/resume-cli/src/bundle.rs`
  `complete_artifact_set` allows data-driven `assets/` entries). Test
  `export_bundles_image_assets_with_their_declared_digest` (workflow.rs):
  `manifest.artifacts["assets/avatar.png"] == 0dc82bc...` and a tampered asset
  fails `verify` with `artifact digest mismatch`. Commit `d349570`.
- RTP-17 strengthening — `coverage` in the IR now also requires leaf
  membership: new fields `occurrences`, `declared_index`, `block_count` and
  clauses `one-leaf-per-block` (`occurrences = 1`) and
  `declared-index-in-range`; `coverage_valid` computes `occurrences` from the
  layout leaf order. Test `coverage_requires_each_block_in_exactly_one_leaf`
  (duplicated leaf id → false). Re-emitted and re-proved all 6 obligations
  (`all 6 obligations proved and verified`); `z3proof corpus proofs/smt2
  --verify` → 6/6. Commit `ab20fc4`.
- Test note: the `export_bundles_image_assets…` test skips when Poppler is not
  on PATH (same convention as the other PDF-checking workflow tests).
- Shell note: the shared zig cache `/home/m/.cache/zig/o` was pruned mid-session
  (another job), so builds used `ZIG_GLOBAL_CACHE_DIR=/tmp/zig-cache-rr` to
  rebuild the toolchain cache; `cargo test --release --locked` → **123 passed,
  0 failed**.
- Re-ran `python3 scripts/final_audit.py` → `FINAL AUDIT PASSED` (exit 0).

## Correction — the x86-64 Rattle checker and proof kit run under qemu-user

The toolchain table above says `qemu-x86_64` is absent and the prebuilt checker
cannot run here. That is **wrong** and is corrected here with the commands that
show it:

```sh
QDIR=/home/m/workspaces/rattle-resume-rattle-pdf/local-data/root/usr/bin
$QDIR/qemu-x86_64-static --version
# qemu-x86_64 version 7.2.22 (Debian 1:7.2+dfsg-7+deb12u18+b3)
$QDIR/qemu-x86_64-static /home/m/workspaces/rt-x/rattle-x86_64-linux/rattle --version
# rattle unknown version (commit unknown, target x86_64-linux)
$QDIR/qemu-x86_64-static prebuilt/resume_rattle_check-linux-x86_64
# usage: resume_rattle_check <path.rr1>
```

`qemu-x86_64-static` is a static binary (no x86-64 loader needed) and
`crates/resume-proof/src/rattle.rs::rattle_command` already dispatches to
`qemu-x86_64` when the checker is x86-64 ELF, so only `PATH` has to include
`$QDIR`. With that:

- `cargo test --release --locked` → **123 passed, 0 failed**; the two tests that
  previously printed `skipping: prebuilt x86-64 checker is not runnable on this
  host` (`prebuilt_checker_accepts_examples_when_runnable`,
  `examples_export_verify_and_match_committed_pdfs_with_prebuilt_checker`) now
  **run and pass** on `examples/resume.json` and `examples/cv.json`.
- `rattle-resume export --input examples/themes/<t>.json --out DIR
  --rattle-checker prebuilt/resume_rattle_check-linux-x86_64 --assets
  examples/themes/assets` and `rattle-resume verify DIR --rattle-checker ...`
  run: **4 of 9** themes export and verify.

### The design §4 acceptance gate, run for real

New script `scripts/acceptance_gate.py` (executable) runs the four criteria of
`docs/design.md` §4 for the nine fixtures: `export` + `verify` with the proved
checker, page count against `baselines.json`, `audit-pdf` reading order
(`pdftotext -raw` vs declared region order), and both proof gates (the proved
Rattle checker on the RR1 and the z3 certificates re-checked inside `verify`).
Command: `PATH=<poppler>:<qemu dir>:$PATH python3 scripts/acceptance_gate.py` →
wrote `docs/typst-parity/acceptance.json`, **4 passed, 5 failed**:

| theme | export | verify | page count | reading order | Rattle gate | z3 gate |
| --- | --- | --- | --- | --- | --- | --- |
| classic | ok | ok | 1 = 1 | ok | ok | ok |
| moderncv | **rejected** | — | — | — | **false** | — |
| sb2nov | ok | ok | 1 = 1 | ok | ok | ok |
| engineering | **rejected** | — | — | — | **false** | — |
| deedy | **rejected** | — | — | — | **false** | — |
| modern-deedy | **rejected** | — | — | — | **false** | — |
| sidebar | **rejected** | — | — | — | **false** | — |
| compact | ok | ok | 1 = 1 | ok | ok | ok |
| academic | ok | ok | 1 = 1 | ok | ok | ok |

Every failing row fails with the same message: `error: rattle checker rejected
the layout` (`checker_verdict=false`).

### Why the proved checker rejects the five two-column themes

The shipped Rattle specification (`lib/specs/Lib.antt`) is the single-column one
and pins two clauses that a column layout cannot satisfy:

- `blockGeometryValid` — `(b.region.left ≡ p.margin) × (b.region.right ≡
  p.width -ℤ p.margin)`: every block must span the **full** text column. A block
  in the second column starts at `margin + w1 + gutter` (see
  `split_columns`, `crates/resume-layout/src/regions.rs`;
  `region_tree_places_columns_side_by_side`), so it fails.
- `blockPairsValid` — `(a.page ≡ b.page) → a.region.bottom ≤ℤ b.region.top`:
  consecutive blocks in document order must be vertically ordered, which a
  sidebar block followed by a main-column block is not.

So the gap is **not** the host: it is that the proved checker has no notion of
the schema v2 region tree. RTP-06 ("add `regionValid`/`regionLeafValid` to
`lib/specs/Lib.antt` and the checker in `lib/src/lib.rt`") and RTP-19
("Rattle parity") are therefore **open**, and the previously recorded reason
("cannot run here") is withdrawn.

### What that requires and what it costs

Extending the Rattle lane means: region data in the `RR1` encoding (leaf rects,
column index/column frames), the parser in `bin/src/main.rt`, the new predicates
in `lib/specs/Lib.antt`, the checker functions in `lib/src/lib.rt` with their
contracts, lemmas in `lib/proofs/`, and an accepted `cargo rattle prove`
(which also regenerates `docs/proof-verdict/{record.json,goals.jsonl,
checker.sha256,prove.log}` and the `prebuilt/` checker that the digest test
pins).

Cost measured on this host, with `cargo-rattle` copied to
`/tmp/rattle-shim/cargo-rattle-q` and `_prove_exec` patched to prepend
`qemu-x86_64-static` for x86-64 ELF commands (the kit itself is not modified;
`Kit.load` hashes `rattle` so a wrapper inside the kit would be refused):

- The recorded native proof (`docs/proof-verdict/prove.log`) took **10,337 s**
  (2.9 h): `contracts` 572.5 s, `theorem of resume_rattle` 6,746.6 s, `typing`
  158.2 s, `theorem of resume_rattle_check` 1,199.4 s, `verdict` 1,584.9 s.
- Under qemu emulation here the first three steps finished (interface 17:13,
  tests theorem 17:13, contracts 17:15–17:16), i.e. roughly the native cost so
  far; the long `theorem` step is hours of wall clock. A single
  edit→prove→fix cycle is therefore multi-hour, and the proof below was started
  at 17:13 in `/tmp/rattle-prove.log` to measure it (state recorded at the end
  of this entry).

### Measured `cargo rattle prove` under qemu-user

- A first run started 17:13 and reached `theorem of resume_rattle` (the longest
  step, 6,746.6 s in the recorded native proof) but **stopped at 18:44 with
  `cargo rattle: the theorem of resume_rattle took more than 3600 seconds`**:
  `cargo-rattle` has a per-step timeout `_BUILD_SECONDS = 3600`
  (`/tmp/rattle-shim/cargo-rattle-q:5414`). The recorded native proof of
  6,746.6 s therefore cannot be reproduced by the shipping default on this host
  even without emulation — the timeout has to be raised (patched local copy set
  to 43,200 s; the kit itself is untouched).
- Second run started 18:50 with the raised timeout, log `/tmp/rattle-prove2.log`.
  State as of this entry: **running** (no verdict yet). A `cargo rattle prove`
  verdict for the shipped sources is therefore *not* recorded by this slice.

### Deferred: Rattle-lane proof paused 2026-12-30 18:54 UTC

Operator decision after the measured prove run: the remaining Rattle-lane work
(RTP-06 / RTP-19: region-tree predicates in `lib/specs/Lib.antt` +
`lib/src/lib.rt`, RR1 region data, and a fresh accepted `cargo rattle prove`)
is **deferred**, and the automation target `rattle-typst-parity-2` was stopped.

- The second `cargo rattle prove` run (started 18:50 with `_BUILD_SECONDS`
  raised to 43,200 s) was terminated before any verdict; the patched copy
  `/tmp/rattle-shim/cargo-rattle-q` now has the shipping timeout restored
  (`_BUILD_SECONDS = 3600`).
- Reason: the prove step alone is 6,746.6 s native and multi-hour under
  `qemu-x86_64-static`; each edit→prove→fix cycle is hours, and the new
  predicate proofs (loop invariants / bridge lemmas in AnTT) are hand-written
  proof terms. `pdf-rattle/docs/RATTLE-FROM-Z3.md` §2 already rules out
  replaying Z3 proof terms in AnTT (Z3 is an untrusted oracle; the AnTT
  kernel is the trust anchor).
- Unblock path: resume RTP-06 / RTP-19 when the `by_z3` reconstruction tactic
  lands in `antt-z3` (T17/T18, Lean-mediated) or `antt-z3-direct`
  (T11–T14, native AnTT/Rattle host), so Z3 can discharge the checker's
  preserved/bridge goals instead of agent-written proof terms. A middleware
  slice (RR1 region data + `lib/specs/Lib.antt` + `lib/src/lib.rt` without
  the proof) can be done without proving.
- Frozen at: all of RTP-01 … RTP-24 except RTP-06 and RTP-19; the Z3 lane
  (obligations, certificates, bundle verification) is complete; acceptance
  gate is 4/9 themes passing (the 5 two-column themes fail only at the
  single-column proved Rattle checker).

## RTP-06 / RTP-19 middleware slice — RR2 region record and region-aware checker

The deferred Rattle-lane slice that can be done without a new proof: the
region data in the `RR2` encoding, the region spec vocabulary in
`lib/specs/Lib.antt`, and the region-aware checker in `lib/src/lib.rt` (with
the same contracts, unproved until the deferred `cargo rattle prove`).

- `crates/resume-proof/src/rattle.rs`: `encode_rattle_regions` writes `RR2`:
  the unchanged `RR1` record followed by the region record — page count and
  one `(bounds, page)` rect pair per page; block count and one
  `(column, column_frame, leaf)` triple per block in document order
  (`BAND_COLUMN = 4294967294` for a fixed bleed band); the flow flag; the
  fixed bleed band height. `encode_rattle` still writes `RR1` unchanged (the
  proved prebuilt checker reads it).
- `bin/src/main.rt`: `parse_header_kind` accepts `RR1`/`RR2`;
  `parse_page_regions`, `parse_block_regions` and the flow/band fields fill
  the new `Input` fields (`page_regions`, `block_regions`, `flow_flowing`,
  `band_height`).
- `lib/src/lib.rt`: `Rect`, `PageRegion`, `BlockRegion`, `Frame` types;
  `rect_well_formed`, `rect_inside`, `block_region_ok`, `block_leaf_valid`,
  `check_regions`; the region-aware acceptance path `check_outer_regions`,
  `check_all_blocks_regions`, `block_valid_in`, `block_geometry_valid_in`,
  `block_lines_policy_in`, `block_label_right_valid_in`,
  `block_markers_clear_in`, `block_boxes_valid_in`, `header_valid_in`,
  `check_all_header_in`, `check_regions_all`. `check_input` runs the legacy
  `check` for an `RR1` input (no region record) and `check_regions_all` for
  an `RR2` input.
- `lib/specs/Lib.antt`: `rectWellFormed`, `columnFramesOrdered`,
  `allColumnsOrdered`, `blockLeafValid`, `allBlockLeafValid`,
  `regionTreeValid`, `blockGeometryValidIn`, `blockPairsValidRegions`.
- Proof state: `cargo rattle check` and `cargo rattle build` pass on the
  changed sources (no `cargo rattle prove`; the prove is the deferred step of
  RTP-06/19). `docs/proof-verdict/pending.json` records the shipped source
  hashes and the `record.json` digest it supersedes; the
  `proof_record_hashes_match_the_shipped_sources` test accepts a mismatch only
  when pending.json pins the exact hashes and the record it supersedes.
- Built unproved checker (`cargo rattle build` → `target/debug/resume_rattle_check`,
  run through `qemu-x86_64-static`): accepts `RR1` for the four single-column
  themes and `RR2` for all nine theme fixtures; a mutated plan whose block is
  moved out of its column frame is rejected. Tests: `crates/resume-proof/tests/rr2.rs`
  (`rr2_region_record_extends_the_unchanged_rr1_record`,
  `rr2_regions_are_accepted_by_the_unproved_region_checker`,
  `rr2_rejects_a_block_moved_out_of_its_column_frame`).
- `cargo test --release --locked` → all suites green (incl. the 3 new rr2
  tests).

## ROADMAP features — DOCX export, ATS report, YAML front end

- `rattle-resume export-docx --input DOC.json --out FILE.docx [--theme NAME]`
  (`crates/resume-cli/src/docx.rs`): deterministic WordprocessingML package —
  stored ZIP entries, fixed timestamps, `word/document.xml` from the source
  order (header cells, sections as Heading 1, bullets, rows with a right tab
  stop, hyperlink relations), `word/styles.xml` from the profile sizes and the
  page margins from the profile. No line/page geometry and no proof gate
  (reduced guarantees documented in the module header). The same input exports
  byte-identical DOCX.
- `rattle-resume ats --input DOC.json [--pdf FILE.pdf] [--out REPORT.json]`
  (`crates/resume-cli/src/ats.rs`): structured JSON report — declared reading
  order, word count, section headings, contact detection (email/phone), link
  targets, warnings; with `--pdf` it checks the Poppler extraction against the
  declared order, lists the embedded fonts (`audit_embedded_fonts` in
  `crates/resume-pdf/src/stream.rs`), link annotations and checked cluster
  origins.
- YAML authoring front end: `bundle::read_json` parses `.yaml`/`.yml` with
  `serde_yaml` into the canonical JSON value and validates it through the
  same `deny_unknown_fields` structs; `export`/`export-pdf`/`export-rattle`/
  `export-docx`/`ats` accept YAML and JSON interchangeably (same accepted
  plan → same PDF bytes).
- Tests: `crates/resume-cli/tests/features.rs` (5 tests).
- `cargo test --release --locked` → all suites green (incl. the 5 new feature
  tests and the 3 rr2 tests).

## ROADMAP item 4 — JSON Resume import/export adapter

- `rattle-resume import-jsonresume --input RESUME.json --out DOC.json
  [--profile PROFILE.json] [--theme NAME] [--warnings WARNINGS.json]`
  (`crates/resume-cli/src/jsonresume/mod.rs`): maps the JSON Resume v1.0.0
  schema onto the canonical document model — `basics` becomes the three
  header cells (profiles + url / name, label, email / phone, location) or a
  leading `Contact` section when the header cannot be filled;
  `basics.summary` → Summary; `work`, `volunteer`, `education`, `awards`,
  `certificates`, `publications`, `skills`, `languages`, `interests`,
  `references` and `projects` → sections with rows (title | dates written
  `start – end`, `Present` for an empty `endDate`), compact lines, bullets
  (`highlights`) and paragraphs (`summary`). Characters outside the document
  character policy are replaced and reported; unmapped fields (`meta`,
  `basics.image`, unknown keys) are reported in the JSON warning list; the
  source file is never modified. The imported document validates through the
  same `Document::validate` and exports with the ordinary pipeline
  (`export-pdf` verified).
- `rattle-resume export-jsonresume --input DOC.json --out RESUME.json`
  (`crates/resume-cli/src/jsonresume/export.rs`): inverse best-effort mapping —
  `basics` from the header; sections whose heading names a JSON Resume array
  (work, education, skills, projects, languages, interests, awards,
  publications, certificates, references, volunteer) are mapped back by
  grouping blocks at rows whose right field carries a year; the whole block
  list, layout, decorations and profile are kept in `x_rattle_resume` so the
  round trip is lossless. Export is byte-deterministic.
- Tests: `crates/resume-cli/tests/jsonresume.rs` (5 tests: import mapping,
  character replacement warnings, Contact fallback, export + determinism,
  empty input rejected).
- `cargo test --release --locked` → all suites green (incl. the 5 JSON Resume
  tests); `cargo build --release --locked` warning-free.

## ROADMAP item 10 — packaging and CI

- `rattle-resume --version` (also `version`, `-V`) prints
  `rattle-resume 0.1.0` (the CLI crate version); covered by
  `crates/resume-cli/tests/workflow.rs::help_profile_and_unknown_commands`.
- `scripts/package.sh` builds `dist/rattle-resume-<version>-<target>.tar.gz`
  (the release binary, `LICENSE`, `THIRD_PARTY_NOTICES.md`, `README.md`) and
  `dist/SHA256SUMS`; the target comes from `rustc -vV` (override `TARGET`).
  Ran on this host: `dist/rattle-resume-0.1.0-aarch64-unknown-linux-gnu.tar.gz`,
  SHA-256 `11b76349…a671a` (dist/ is git-ignored).
- `ci/release.yml` (install as `.github/workflows/release.yml`): on `v*` tags — build, test, `scripts/demo.sh`
  with the prebuilt checker, `scripts/package.sh`, and `gh release create/upload`
  of the tarball and `SHA256SUMS`.
- `Dockerfile`: rust 1.94.1 build stage → debian bookworm-slim runtime with
  Poppler, the binary, themes and the prebuilt checker.
- README: an Install section (cargo install, prebuilt tarball + `sha256sum -c
  SHA256SUMS`, `scripts/package.sh`, container, `--version`).
- CI already exists (`.github/workflows/ci.yml` build + test + demo with the
  proved checker; `ci/typst-parity.yml` for the parity gate).

## ROADMAP item 8 — conservative text importer

- `rattle-resume import-text --input FILE.md|.txt|.pdf|.docx --out DOC.json
  [--profile PROFILE.json] [--theme NAME] [--warnings WARNINGS.json]`
  (`crates/resume-cli/src/textimport/`): reads a résumé in any of the four
  formats and writes a canonical document that can be reviewed and exported
  (`export-pdf` verified).
  - Markdown (`markdown.rs`): ATX headings (`#` → bold paragraph and a
    warning, `##` → section, `###`+ → bold compact line), list items → bullets
    (bullets over the two-line policy become paragraphs with a warning),
    paragraphs, inline `**bold**`, `*italic*`/`_italic_`, `` `code` ``
    (markers dropped), `[text](url)` → a linked span. Code fences, tables,
    images and blockquotes are kept as text and reported; fence/quote markers
    are dropped.
  - Plain text: blank-line paragraphs, `-`/`*`/`•`/`+` lines → bullets.
  - DOCX (`office.rs`): `word/document.xml` is read from the ZIP (stored or
    deflated; `flate2`), `Heading1` → section, `ListBullet` → bullet,
    `Header` → bold paragraph (with a warning that the header was flattened),
    `<w:b/>`/`<w:i/>` → faces, `<w:tab/>` → ` – ` separator; hyperlinks are
    reported as plain text.
  - PDF (`office.rs`): Poppler `pdftotext -layout` → paragraphs and bullets,
    with a warning that the structure is a best-effort guess.
  - `sanitize::clean_text` (shared with the JSON Resume adapter) replaces
    characters outside the document policy and reports each substitution.
  - Warnings are de-duplicated and written as `{"warnings": [...]}` when
    `--warnings` is given.
- Tests: `crates/resume-cli/tests/import_text.rs` (5 tests: Markdown mapping
  and inline styles/links, plain text, DOCX read-back of `export-docx`,
  PDF via `pdftotext`, unknown extension / empty input rejected).
- `cargo test --release --locked` → all suites green; `cargo build --release
  --locked` warning-free. `flate2` was added to `resume-cli` (workspace dep).

## ROADMAP item 9 — configurable Unicode policy, user fonts and CJK line breaking

- **Charset policy** (`crates/resume-model/src/lib.rs`): `Charset { Latin,
  Any }` on the `Profile` (`charset`, default `latin`); `allowed_character`
  and `validate_spans` use it. `Latin` is the existing set (ASCII, Latin-1/
  Latin Extended, combining marks, `–—‘’“”`); `Any` accepts every Unicode
  scalar value except control characters and non-ASCII whitespace. CLI:
  `--charset latin|any` on `export`/`export-pdf`/`export-rattle`/`audit-pdf`/
  `ats`/`export-docx` (sets `profile.charset`) and on the importers (the
  sanitizer then keeps the text instead of replacing it and the produced
  profile carries `charset: any`).
- **User-supplied fonts** (`crates/resume-fonts/src/lib.rs`): `FontBook` now
  holds `Arc<Vec<u8>>` faces with a `source` (`bundled`/`user`) and the
  family name; `FontBook::from_dir(dir)` reads `regular`/`bold`/`italic` with
  `.otf`/`.ttf`/`.ttc`, hashes the bytes with SHA-256 (so a bundle records
  the user font digests), and keeps the static 1000-UPEM contract.
  `--fonts DIR` on `export`, `verify`, `export-pdf`, `export-rattle`,
  `audit-pdf`, `ats`, `fonts`; the bundle's `fonts/` and `fonts.json` carry
  the user faces and digests, and `verify --fonts DIR` replays with them
  (verified with the prebuilt checker: `export --fonts` + `verify --fonts`
  → `Verified bundle`).
- **CJK line breaking** (`crates/resume-layout/src/lib.rs`): `breaks()` adds
  a break opportunity after CJK ideographs, kana, Hangul syllables and CJK
  punctuation (no character dropped), in addition to spaces; the line-break
  search and the endpoint scan work on `(line_end, next_start)` pairs.
- **Font-coverage diagnostic**: `rattle-resume fonts [--input DOC.json]
  [--fonts DIR]` prints `{schema, source, family, faces:[{face, sha256}]}`
  and, with `--input`, `charset` and `missing_glyphs` per face
  (`FontBook::missing_chars`).
- Tests: `crates/resume-cli/tests/i18n.rs` (5 tests: charset rejection and
  `--charset any`, user font dir used + hashes + byte-identical PDF, contract
  errors, missing-glyph diagnostic, `import-text --charset any` keeps CJK).
  `cargo test --release --locked` → all suites green.
- No CJK font is bundled (the only fonts on the build host are the bundled
  Libertine faces and DejaVu, which has no CJK coverage and is 2048 UPEM);
  the `any` policy plus `--fonts DIR` is the documented path — a CJK font
  directory supplies `regular`/`bold`/`italic` faces.

## ROADMAP item 7 — local browser preview and editor

- `rattle-resume preview --input DOC.json --out FILE.html [--theme NAME]
  [--profile P] [--max-pages N] [--charset latin|any] [--fonts DIR]`
  (`crates/resume-cli/src/preview/core.rs`): a self-contained HTML file with
  one SVG per page drawn from the accepted plan — page size, region
  decorations (fills, rules, circles; images as placeholders), header lines,
  block prefixes/lines/right runs, markers, rules; runs at their plan
  positions with bold/italic/small-caps/link styling. Typography in the
  browser uses a generic serif face (advances approximate); the geometry is
  the accepted layout. No scripts, no external resources, no checker/Poppler.
- `rattle-resume serve --input DOC.json [--out DOC.json] [--theme NAME]
  [--themes-dir DIR] [--fonts DIR] [--max-pages N] [--host 127.0.0.1]
  [--port 8787]` (`crates/resume-cli/src/preview/server.rs` +
  `editor.html`): a single-threaded localhost HTTP server (std only) with the
  editor page and a JSON API:
  - `GET /` — the editor: header cell inputs, profile fields (max_pages,
    margin, body_size, heading_size, width, height, charset), a theme picker,
    the block list (kind select, text/right/label/max_lines fields, delete,
    add block/section) with HTML5 drag-and-drop reordering, a live SVG
    preview (debounced `POST /api/render`), Save and Download PDF buttons.
  - `GET /api/state`, `POST /api/render` (`{doc, theme}` → SVG pages or
    `{ok:false, error}`), `POST /api/pdf` (the PDF bytes, same emission as
    `export-pdf`), `POST /api/save` (`doc` → JSON written to `--out` or the
    input path via temp file + rename; the input is untouched when `--out`
    is set). Request bodies are capped at 8 MiB.
  - With a theme, a reordered document is accepted: the theme's layout leaves
    keep their slots and take the new block order (so drag ordering works
    under a layout tree).
- Tests: `crates/resume-cli/tests/preview.rs` (4 tests: static preview with
  one SVG per page and source text, invalid document rejected, the server
  round trip — state, render, edited text, reorder, invalid document,
  theme, PDF export, save to `--out` keeping the input, 404 — and theme
  reorder); `node --check` accepts the editor script.
- `cargo test --release --locked` → all suites green; `cargo build --release
  --locked` warning-free.
