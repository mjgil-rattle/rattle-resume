# Rattle PDF emission (work in progress)

This branch moves PDF serialization itself into a Rattle program. The Rust
generator still shapes text and plans the layout, then sends the accepted plan
to the Rattle emitter as a flat `RP1` stream; the Rattle binary writes the PDF
bytes.

## What was added

- `pdf/src/main.rt` — Rattle crate `resume_pdf_emit`:
  - parses `RP1`;
  - subsets each pinned OpenType face properly: keeps only used charstrings
    and glyph names, rebuilds the charset/strings, finds reachable local CFF
    subroutines and renumbers their operands, then rebuilds a minimal
    OpenType wrapper (CFF, head, hhea, maxp, hmtx) with updated checksums;
  - compresses streams with an in-Rattle zlib (lazy-LZ77 + dynamic-Huffman
    DEFLATE + Adler-32);
  - packs non-stream objects into a compressed `/ObjStm` and writes a
    compressed `/XRef` stream;
  - embeds each subset face as `FontFile3 /Subtype /OpenType`;
  - builds per-face `ToUnicode` CMaps and horizontal widths (`/W`);
  - writes tagged content (`/Span` marked content, `/MCID`, `StructTreeRoot`,
    `ParentTree`, `MarkInfo`);
  - draws glyphs at absolute positions, links as URI annotations, and section
    rules / bullet markers as artifacts;
  - serializes a classic PDF 1.7 xref table.
- `Rattle.json` — new `resume_pdf_emit` crate (`pdf/`, depends on `std`).
- `crates/resume-pdf/src/rattle_input.rs` — Rust `RP1` encoder and emitter
  runner (`encode_rattle_pdf`, `run_rattle_pdf_emitter`).
- `crates/resume-cli` — optional `--rattle-pdf-emitter PATH` (or
  `RATTLE_PDF_EMITTER`) for `export` and `verify`. Bundles made this way record
  `rattle_pdf_emitter_digest` in `manifest.json`; `verify` requires the same
  emitter binary and replays its output byte for byte.

## Build and run

Build the Rattle emitter with the Rattle preview kit (native x86-64, or through
`qemu-x86_64` on other hosts):

```sh
python3 cargo-rattle build --release --bin resume_pdf_emit --compiler /path/to/rattle-kit
```

Then export and verify a bundle with it:

```sh
./target/release/rattle-resume export \
  --input examples/resume.json --out /tmp/rattle-bundle \
  --rattle-checker prebuilt/resume_rattle_check-linux-x86_64 \
  --rattle-pdf-emitter target/debug/resume_pdf_emit

./target/release/rattle-resume verify /tmp/rattle-bundle \
  --rattle-checker prebuilt/resume_rattle_check-linux-x86_64 \
  --rattle-pdf-emitter target/debug/resume_pdf_emit
```

## Verified properties

The Rattle emitter's output was checked with the same audits as the Krilla
output:

- `pdfinfo`: `Tagged: yes`, page count and page size match the checked plan.
- `pdffonts`: all three faces embedded and Unicode-mapped (`emb=yes`, `sub=no`,
  `uni=yes`).
- `pdftotext -raw`: normalized text and reading order match `expected_text`
  exactly for both dummy examples.
- Link annotations: 7 on the résumé and 13 on the CV, matching the plan.
- Glyph-origin audit: every one of 2,237 / 5,228 glyph origins matches the
  planned `run.x + glyph.x` / `run.y + glyph.y` within 1/4096 pt (max error
  5e-6 pt).
- Rendering at 72 dpi differs from the Krilla PDF in only ~0.05% of pixels
  (differences are anti-aliasing/marker edges; no pixel differs by >128/255).

## Output sizes

| Example | Full fonts, uncompressed | Early subset + fixed Flate | Final (true subset + dynamic Flate + ObjStm) | Krilla Rust emitter |
| --- | ---: | ---: | ---: | ---: |
| résumé (1 page) | 1,454,154 B | 304,845 B | **37,627 B** | 38,092 B |
| CV (2 pages) | 1,598,542 B | 340,306 B | **47,946 B** | 48,138 B |

The final Rattle emitter is slightly **smaller than the original Krilla
output** on both dummy examples (about 1.2% on the résumé and 0.4% on the CV)
and **38–38.7× smaller** than the initial full-font Rattle output.

## Timing

The Rattle emitter is an x86-64 Linux binary. On this aarch64 development host
it was timed through `qemu-x86_64` (release build, host load average ~35), so
these are emulated upper bounds rather than native x86-64 numbers:

| Example | min | median | max |
| --- | ---: | ---: | ---: |
| résumé (1 page) | 0.83 s | 1.55 s | 2.27 s |
| CV (2 pages) | 0.61 s | 1.35 s | 2.28 s |

The debug Rattle build took about 2.7–4.1 s per example under the same qemu
setup. The dominant cost is the in-Rattle deflate pass over the subset fonts;
the earlier uncompressed emitter (debug, under qemu) ran in a median ~0.29 s.
Native x86-64 speed was not measured in this environment.

## Known limitations (prototype)

- **No contracts/proofs yet.** `cargo rattle build` reports the emitter as
  unproved (`cargo rattle build` says "nothing was proved"). The Rattle checker
  proof is unchanged; PDF serialization is still outside it.
- **PDF size is now at parity with the original Krilla output**, though the
  internal encoding differs: the Rattle emitter uses name-keyed OpenType/CFF
  subsets with minimal sfnt tables, while Krilla emits CIDFontType0C subsets.
- **Simplified tag tree.** `StructTreeRoot -> Document -> Span` is valid enough
  for `Tagged: yes` and content ownership, but not the full `H1`/`L`/`LI`
  structure Krilla emits; links are plain annotations rather than tagged OBJR
  elements.
- **Rattle preview target is x86-64 Linux only.** On aarch64 hosts the emitter
  binary runs through `qemu-x86_64` (the CLI detects this).
- The PDF audit remains the external semantic check; the Rattle program proves
  nothing about PDF semantics yet.
