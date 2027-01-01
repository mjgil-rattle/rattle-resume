# rattle-resume

[![License: 0BSD](https://img.shields.io/badge/license-0BSD-blue.svg)](LICENSE)
[![Rust 1.94.1](https://img.shields.io/badge/rust-1.94.1-orange.svg)](rust-toolchain.toml)
[![Release](https://img.shields.io/github/v/release/mjgil-rattle/rattle-resume)](https://github.com/mjgil-rattle/rattle-resume/releases)
[![CI](https://github.com/mjgil-rattle/rattle-resume/actions/workflows/ci.yml/badge.svg)](https://github.com/mjgil-rattle/rattle-resume/actions/workflows/ci.yml)

A proof-checked résumé layout checker and a deterministic PDF résumé generator.

- Project site: <https://mjgil-rattle.github.io/rattle-resume/>
- Engineering write-up: [docs/BLOG.md](docs/BLOG.md) — proving the layout checker with Rattle, Z3, and Lean
- Releases: <https://github.com/mjgil-rattle/rattle-resume/releases>

`rattle-resume` has two halves:

- **A Rattle specification and checker** (`lib/`, `bin/`) that states the layout
  acceptance policy for structured résumés and CVs. The checker is proved once
  for every input and compiled to a small native executable; each export runs
  that proved executable instead of re-running a kernel proof per document.
- **A Rust generator** (`crates/`) that reads a typed JSON document, shapes text
  with HarfRust, plans lines, pages and links, emits a tagged PDF with Krilla,
  encodes the layout as an `RR1` evidence file, runs the Rattle checker, and
  verifies every artifact in the resulting bundle with SHA-256 digests and a
  Poppler audit.

All sample documents, links, and rendered PDFs in this repository are
**fictional**, generated from dummy data (`Jane Doe`, `example.com`,
`example.edu`, `example.dev`, `example.invalid`). No real personal data is
included.

## Features

- Structured, versioned JSON document input (header cells, sections, rows,
  bullets, labels, page groups, explicit page breaks and spacing).
- Deterministic line breaking, pagination, and layout planning with integer
  geometry in 1/4096 PDF-point units.
- Real OpenType shaping through HarfRust (`smcp` small caps, small annotations,
  kerning, clusters) and static Linux Libertine O fonts bundled with their
  license.
- Tagged, searchable PDF output through Krilla, with embedded fonts, Unicode
  maps, internal and external links, and byte-identical replay.
- A machine-checkable `RR1` evidence format and a proved `resume_rattle_check`
  executable whose consistency is enforced by the bundle manifest.
- Schema v2 layout: a `layout` region tree (`stack`/`row`/`columns`/`grid`/
  `overlay`/`bleed`/`blocks`), `synchronized` and `flowing` column flow, and
  region decorations (fills, rules, digest-checked images).
- Nine reviewed theme presets as JSON data (`themes/<name>.json`): `classic`,
  `moderncv`, `sb2nov`, `engineering`, `deedy`, `modern-deedy`, `sidebar`,
  `compact`, `academic` — `rattle-resume themes` lists them and
  `export --theme <name>` (also `export-pdf`/`export-rattle`) applies one.
- Proven layout predicates over a shared IR (`proofs/ir/predicates.json`):
  `regionValid`, `regionLeafValid`, `columnOrderValid`, `flowValid`,
  `decorationContained`, `coverage`; each has a Z3 obligation + certificate
  (`proofs/obligations`, `proofs/certificates`) re-verified in `verify`.
- An independent Poppler `pdftotext` audit plus in-process structure, font,
  and glyph-origin geometry checks of the emitted PDF operators.
- Examples: a one-page résumé and a multi-page CV, each with source JSON and a
  rendered PDF.
- **DOCX export** (`export-docx`): a deterministic WordprocessingML package
  written in source order (stored ZIP entries, fixed timestamps, section
  headings, bullets, hyperlink relations, profile sizes and margins). No line
  geometry and no proof gate — the reduced guarantees are documented in the
  module header; the same input exports byte-identical DOCX.
- **ATS readability report** (`ats`): a structured JSON report of the declared
  reading order, word count, section headings, contact detection (email/phone),
  link targets and warnings; with `--pdf` it also checks the Poppler extraction
  against the declared order and lists embedded fonts and link annotations.
- **YAML authoring front end**: `.yaml`/`.yml` input is parsed into the
  canonical JSON model and validated by the same schema
  (`export`/`export-pdf`/`export-rattle`/`export-docx`/`ats` accept both).
- **JSON Resume adapter** (`import-jsonresume` / `export-jsonresume`): map a
  JSON Resume v1.0.0 file onto the document model (with warnings for fields
  that have no place in the model) and back; the full block list is kept in
  `x_rattle_resume` so the round trip is lossless.
- **Conservative text importer** (`import-text`): read Markdown, plain text,
  DOCX or PDF into a document model file (headings → sections, list items →
  bullets, inline bold/italic/links), preserving the source text and
  reporting anything it cannot represent in a warning list.
- **Local preview and editor**: `preview` writes a self-contained HTML/SVG
  rendering of the accepted plan; `serve` starts a localhost editor with
  form-based block editing, drag ordering, a theme picker, live preview and
  PDF export.
- **Unicode policy and user fonts**: `--charset latin|any`, `--fonts DIR`
  (`regular`/`bold`/`italic` `.otf`/`.ttf`/`.ttc`, static 1000-UPEM, digests
  recorded in bundles), CJK line breaking and the `fonts` coverage
  diagnostic.

## Repository layout

| Path | Contents |
| --- | --- |
| `lib/`, `bin/`, `Rattle.json` | Rattle specification, proofs, and the checker program |
| `crates/resume-model` | Document/profile schema and validation |
| `crates/resume-fonts` | Font loading, shaping, glyph bounds |
| `crates/resume-layout` | Layout planner and pagination |
| `crates/resume-pdf` | PDF serialization and geometry audit |
| `crates/resume-proof` | `RR1` encoder and proved-checker runner |
| `crates/resume-cli` | `rattle-resume` command-line interface |
| `assets/fonts` | Bundled static fonts and license |
| `examples/` | Dummy résumé and CV JSON plus rendered PDFs; `examples/themes/` holds the 9 theme fixtures, screenshots, and image assets |
| `themes/` | The 9 theme presets (`<name>.json`: profile + layout + decorations) |
| `proofs/` | Shared predicate IR (`ir/`), Z3 obligations, AnTT specs, SMT-LIB2 corpus, certificates |
| `prebuilt/` | Prebuilt x86-64 Linux checker with checksum |
| `docs/` | Design, blog write-up, verification record, and feature roadmap |
| `scripts/` | Demo and checker wrapper scripts |

## Prerequisites

- Rust 1.94.1 (`rust-toolchain.toml` pins the toolchain).
- Poppler `pdftotext` for the PDF audit
  (for example `apt-get install poppler-utils` or `brew install poppler`).
- A proved `resume_rattle_check` executable:
  - use `prebuilt/resume_rattle_check-linux-x86_64` on x86-64 Linux, or
  - on arm64 Linux install `qemu-user` so `qemu-x86_64` can run the same
    executable, or
  - rebuild from `lib/`, `bin/`, and `Rattle.json` with the Rattle preview
    toolchain (`cargo rattle prove`; see `docs/DESIGN.md`).

## Install

- **From source**: `cargo install --path crates/resume-cli --locked` (or
  `cargo build --release --locked` and use `target/release/rattle-resume`).
- **Prebuilt tarball**: each tagged release carries
  `rattle-resume-<version>-<target>.tar.gz` (the CLI, `LICENSE`,
  `THIRD_PARTY_NOTICES.md`, `README.md`) with a `SHA256SUMS` file. Verify with
  `sha256sum -c SHA256SUMS` and put `rattle-resume` on `PATH`.
- **Make a release archive locally**: `scripts/package.sh` writes
  `dist/rattle-resume-<version>-<target>.tar.gz` and `dist/SHA256SUMS`
  (the `release` workflow runs the same script on `v*` tags).
- **Container**: `docker build -t rattle-resume .` then
  `docker run --rm -v "$PWD":/work -w /work rattle-resume export-pdf ...`
  (the image ships Poppler and the themes directory).
- `rattle-resume --version` prints the CLI version.

## Quick start

```sh
cargo build --release --locked

# Generate an RR1 layout file for the one-page example
./target/release/rattle-resume export-rattle \
  --input examples/resume.json --out resume.rr1

# Layout + Krilla PDF only (no checker, Poppler audit or manifest)
./target/release/rattle-resume export-pdf \
  --input examples/resume.json --out resume.pdf

# Run the proved checker directly on that evidence
./target/release/rattle-resume check \
  --input resume.rr1 \
  --rattle-checker prebuilt/resume_rattle_check-linux-x86_64

# Export a full bundle (RR1 evidence, proof receipt, PDF, manifest, fonts)
./target/release/rattle-resume export \
  --input examples/resume.json \
  --out bundle-resume \
  --rattle-checker prebuilt/resume_rattle_check-linux-x86_64

# Independently reopen and replay every artifact in the bundle
./target/release/rattle-resume verify bundle-resume \
  --rattle-checker prebuilt/resume_rattle_check-linux-x86_64

# Browser preview (static HTML) and the local editor server
./target/release/rattle-resume preview --input examples/resume.json --out resume.html --theme classic
./target/release/rattle-resume serve --input examples/resume.json --port 8787

# Word export, ATS report, and a YAML or JSON Resume source
./target/release/rattle-resume export-docx \
  --input examples/resume.json --out resume.docx
./target/release/rattle-resume ats --input examples/resume.json --pdf resume.pdf
./target/release/rattle-resume export-pdf \
  --input examples/resume.yaml --out resume.pdf
./target/release/rattle-resume import-jsonresume \
  --input resume.jsonresume.json --out examples/resume.json \
  --warnings warnings.json
./target/release/rattle-resume export-jsonresume \
  --input examples/resume.json --out resume.jsonresume.json
```

`RATTLE_CHECKER=/path/to/resume_rattle_check` may be set instead of passing
`--rattle-checker` on every command. `scripts/demo.sh` wraps the same flow for
both examples.

## Examples

| File | Description |
| --- | --- |
| `examples/resume.json` | One-page dummy résumé with three sections and a skills block |
| `examples/resume.pdf` | Rendered one-page PDF generated from `examples/resume.json` |
| `examples/cv.json` | Multi-page dummy CV with grouped work entries |
| `examples/cv.pdf` | Rendered multi-page PDF generated from `examples/cv.json` |

To regenerate the PDFs from a clean checkout:

```sh
RATTLE_CHECKER=prebuilt/resume_rattle_check-linux-x86_64 scripts/demo.sh
```

The exported bundle is self-describing: `document.json`, `profile.json`,
`plan.json`, `layout.rr1`, `proof.log`, `pdf-audit.txt`, `fonts/`, `fonts.json`,
`Cargo.lock`, `resume.pdf`, and `manifest.json` with SHA-256 digests for every
artifact.

## Trust model and limits

The Rattle checker is proved against the specification in `lib/specs/` and the
proof record in `docs/proof-verdict/`. The proof establishes that, for any
input accepted by the encoded `RR1` parser and checker, the layout satisfies the
specified geometry, coverage, profile, block, header, page-group, and sequence
predicates.

The trust boundary still includes the Rattle compiler/checker, the Rust
generator, font parsing, HarfRust shaping, Krilla PDF serialization, Poppler,
and the operating system. The PDF output is audited for searchable text,
reading order, embedded fonts with Unicode maps, links, page count, and cluster
origins, but it is not a formal proof of PDF byte semantics, visual fidelity,
or font shaping. A rejected layout is never silently repaired by shrinking text
or margins. See `docs/DESIGN.md` for the full discussion.

## Performance

The `export-pdf` path emits batched Krilla text runs directly with Krilla
content-stream compression; the legacy lopdf compaction path is kept only for
verifying historical bundles.

Same-host GitHub Actions native x86-64 benchmark (run `52445576107`, commit
`1cadecc`, 4 vCPU, Rust 1.94.1, Typst 0.15.1, 15-run medians; 1-page résumé /
2-page CV):

- Proved checker: **1.3 ms / 2.5 ms** direct; `check` CLI **2.4 / 3.6 ms**.
- Layout + `RR1` only (`export-rattle`): **4.4 ms / 6.9 ms**.
- Layout + Krilla PDF only (`export-pdf`): **7.6 ms / 11.0 ms**, peak RSS
  9.7 / 10.9 MB.
- Full proof bundle (`export`): **20.2 ms / 26.2 ms**.
- Typst 0.15.1 compile to PDF (same content, fonts and page counts):
  **47.2 ms / 58.6 ms**, peak RSS 27.5 / 28.9 MB.

PDF-to-PDF, Rattle is **6.2× faster on the one-page résumé and 5.3× faster on
the two-page CV** on the same runner. The Rattle PDFs are slightly larger than
Typst's (51,985 vs 50,559 bytes and 73,032 vs 69,043 bytes) because the fast
encoder no longer repacks objects through lopdf. The one-time checker proof
took **30.9 s** natively on the x86-64 CI runner (11 steps, 93.4 s CPU, 1.18 GB
peak RSS) versus 10,337 s under emulation on a 4-vCPU aarch64 host; the proof
record and checksums are in `docs/proof-verdict/`. Full methodology and caveats
are in [docs/BLOG.md](docs/BLOG.md) and [docs/TIMINGS.md](docs/TIMINGS.md).

## Themes and the layout tree

A theme is a reviewed JSON preset supplying a `profile`, a `layout` region
tree, and optional `decorations`. New layouts are new data files, not renderer
branches:

```sh
rattle-resume themes
rattle-resume export-pdf --input examples/themes/sidebar.json --theme sidebar --out resume.pdf
rattle-resume export --theme deedy --input resume.json --out bundle-deedy --rattle-checker PATH
```

The layout grammar is `stack` (vertical), `row`, `columns` (integer width
weights, gutter, `flow`: `synchronized` | `flowing`), `grid`, `overlay`,
`bleed` (fixed band above the flow), and `blocks` (leaf listing block ids in
document order). Reading order is the declared depth-first, left-to-right leaf
order; `synchronized` sidebars repeat on every page, `flowing` columns fill one
column then the next. Decorations are `fill`, `rule`, and digest-checked
`image` attached to a named region. See `docs/typst-parity/THEMES.md` for the
per-theme matrix and `docs/DESIGN.md` for the layout policy.

## Roadmap

See [docs/ROADMAP.md](docs/ROADMAP.md) for the feature-gap review against comparable open-source résumé/CV builders (critical features and nice-to-haves).

## Testing

```sh
cargo test --release --locked
```

Tests that render or audit PDFs run fully when Poppler is installed and skip
with a notice when it is not. `docs/VERIFICATION.md` records the proof verdict,
the prebuilt checker checksum, and the verification commands used for this
snapshot. `docs/TIMINGS.md` records native x86-64 build, test, checker, and CLI
timings (no qemu), and `scripts/bench.py` reproduces the local measurements.

## License

0BSD for the project source; see `LICENSE`. Bundled fonts retain their own
upstream license in `assets/fonts/LICENSE.txt`. Other Rust dependencies retain
their respective licenses as recorded in `Cargo.lock`.
