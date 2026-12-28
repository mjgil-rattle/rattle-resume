# Design

## What this project does

`rattle-resume` replaces a per-document kernel proof of résumé layout with a
proof-checked checker that runs once per input.

A document is a typed JSON model:

- a three-cell header (links, identity/title/contact, location/availability);
- ordered blocks of kind `section`, `row`, `compact`, `paragraph`, or `bullet`,
  with explicit page groups, keep rules, line limits, labels, right-aligned
  fields, and spacing controls;
- a layout profile with typography, margins, leading, indentation, and page
  budget. Geometry is integer 1/4096 PDF-point units.

The Rust generator (`crates/`) shapes text with HarfRust, plans lines and pages,
emits a tagged PDF with Krilla, and serializes the accepted layout as `RR1`.
The Rattle checker (`lib/`, `bin/`) parses `RR1` and validates the layout
policy against the specification in `lib/specs/`. The exported bundle binds
the checker executable, the exact `RR1` bytes, the PDF, fonts, and audit
receipt with SHA-256 digests; `verify` re-encodes, re-runs, and replays all of
them.

## The Rattle architecture

The design moves the proof from *per-document data* to the *checker program*:

- `lib/specs/Lib.antt` states the specification predicates — box containment,
  glyph ink boxes, cluster chains, run/line validity, source coverage, profile
  ranges, block/header policy, page groups, and whole-document acceptance.
- `lib/src/lib.rt` implements the checker as total functions with contracts
  `ensures { result ≡ specs.<predicate> ... }`, so the checker cannot panic or
  diverge.
- `bin/src/main.rt` parses the flat `RR1` encoding, runs the checker, and
  prints `verdict=true` or `verdict=false`.
- `cargo rattle prove` proves every contract once and links the proved binary.
  Any document is then decided in milliseconds by running that binary.

The `RR1` encoding is deliberately simple: newline-delimited decimal integers
with length-prefixed raw byte payloads, so the proved parser needs no JSON
escaping or allocator-heavy string splitting.

## Trust comparison

| | Per-document kernel reduction | Rattle checker |
| --- | --- | --- |
| per document | reduce literal data in the kernel | run the proved binary |
| cost | seconds and ~1 GB of RAM | milliseconds and a few MB |
| rejection | proof step fails | checker prints `verdict=false` and export fails |
| trusted base | kernel + encoding plumbing | AnTT kernel, Rattle front end, x86-64/Linux model, proof-kit checksums |

The trade is a much faster and lighter per-document path on a younger trusted
base. The Rattle preview is unaudited and its own threat model lists known
limits in AnTT and the front end; read `docs/proof-verdict/` and the proof
note printed during `cargo rattle prove`.

## Units and integer model

Coordinates use integer 1/4096 PDF-point grid units (a 612 × 792 pt letter page
is 2,506,752 × 3,244,032 units; policy caps dimensions at 5,898,240). Every
coordinate, size, and product fits in `i64`. The specification uses `ℤ` for
these values. Signed products in glyph-box computations are kept in `i64` in
the Rust encoder and `ℤ` in the specification; `floor_1000` matches floor
division for negative values.

## Port map

| Specification area | Rattle | Rust generator |
| --- | --- | --- |
| Document model | `lib/src/lib.rt` structs | `resume-model` |
| Geometry (`inside`, `glyphBox`, `glyphFits`, `clusterChain`, `runValid`, `lineValid`, `linesSeparated`) | `lib/src/lib.rt` + `lib/specs/Lib.antt` | `resume-layout`, `resume-fonts` |
| Coverage (`lineSourceValid`, `coverage`) | `lib/src/lib.rt` + specs | `resume-layout`, `resume-proof` |
| Policy (`profileValid`, `blockValid`, `headerValid`, `pageGroupsValid`, `sequenceValid`) | `lib/src/lib.rt` + specs | `resume-layout`, `resume-proof` |
| Top-level checker | `check`, `check_all_blocks`, `check_all_header`, `check_outer`, `check_input` | `resume-cli` + `resume-proof` |
| Evidence encoding | `bin/src/main.rt` parser | `resume-proof::encode_rattle` |
| PDF output and audit | — | `resume-pdf`, `resume-cli` |

## Proof strategy

1. The specification predicates mirror the layout policy as propositions
   over slices of glyphs, runs, lines, and blocks.
2. Each checker function states an exact contract against its specification
   predicate; loop proofs use prefix invariants over the slices being
   traversed.
3. The top-level checker composes the per-block, per-header, and document
   policy contracts; the runtime `InputOk` guard validates structure before
   checking.
4. The proof uses the Rattle default tactic plus hand lemmas for list and
   arithmetic invariants. No axioms beyond the proof kit are introduced by the
   checker contracts.

## Open questions and limits

- The checker proves the layout property for the decoded `Input`. The
  correspondence between the JSON document, shaping/font evidence, and the
  `RR1` bytes relies on the Rust encoder and parser; these remain in the trust
  boundary.
- Rattle's x86-64 Linux preview is the only supported proof/execution target.
  On other architectures use `qemu-x86_64` or wait for native Rattle targets.
- The PDF audit checks searchable text, reading order, font embedding/Unicode
  maps, links, and cluster origins. It does not prove PDF viewer semantics,
  visual pixel equality, or optimal line breaking.
- Shrinking fonts or margins to force a fit is forbidden by the policy: body
  text is at least 10 pt, margins at least 0.5 in, and the planner never
  silently drops content.
