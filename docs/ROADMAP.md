# Roadmap and feature gaps

This project was compared with other open-source résumé and CV builders
surveyed through GitHub research (635 repositories indexed under the
`resume-builders` topic). The goal is to keep the proof-checked core while
closing the practical gaps that make the other tools easier to adopt.

## What other builders use

| Stack family | Representative projects | Typical export |
| --- | --- | --- |
| Typst | RenderCV, YAMLResume (Typst engine), brilliant-CV, modern-cv, imprecv, Typst-in-browser builders | ~0.1–0.2 s, tens of MB |
| LaTeX | Awesome-CV (LuaLaTeX + HarfBuzz), sb2nov/resume, Deedy-Resume (XeTeX) | ~1–5 s, Mature typography |
| Headless Chromium | Dossier (Playwright), JadeAI, magic-resume, wzdnzd/resume, JSON Resume Puppeteer tools | ~0.25–1 s warm/cold, ~500 MB with Chromium |
| Custom PDF engine | Reactive Resume v6 (Forme), OpenResume (React-PDF) | fast in-browser/server worker |
| Markdown/HTML | markdown-cv, resumecards, HackMyResume (wkhtmltopdf/WeasyPrint) | HTML fast; PDF via browser/print |

Most projects focus on authoring UX (editor, themes, live preview, imports),
while `rattle-resume` focuses on deterministic output and a proof-checked
layout gate. The missing features below are ordered by how much they block
ordinary users.

## Critical features to add

> Status (2026-12-31): items 1–4 are implemented in the CLI — `export-docx`,
> `ats`, the `--yaml`/`.yaml` authoring front end and the JSON Resume adapter
> (`import-jsonresume` / `export-jsonresume`); item 5 is the nine theme
> presets completed with the typst-parity work; item 8 has the conservative
> text importer (`import-text` for Markdown/plain text/PDF/DOCX); item 10 has
> `--version`, `scripts/package.sh`, a `Dockerfile` and the `release` workflow
> (see `docs/evidence.md`); item 9 has the `--charset latin|any` policy,
> `--fonts DIR` user font faces, CJK line breaking and the `fonts` coverage
> diagnostic; item 7 has the static `preview` (HTML/SVG from the accepted
> plan) and the local editor server `serve` (form-based editing, drag
> ordering, theme picker, live SVG preview, PDF export, save). Item 6 remains
> open (no native macOS checker build).

1. **DOCX / Word export.** Word is still requested by recruiters, universities,
   and applicant-tracking portals. Competitors with DOCX output include
   YAMLResume, Reactive Resume, JadeAI, resume-ai (Pandoc), and HackMyResume.
   Add a deterministic DOCX serializer with the same source/layout policy and
   document the reduced guarantees (DOCX has no equivalent fixed layout).
2. **ATS readability report.** Expose the existing text extraction and reading
   order audit as an explicit `--ats` check with a structured report (text
   order, embedded fonts, links, heading structure, contact detection,
   parsing warnings). OpenResume and Reactive Resume both offer ATS checkers;
   this is a natural, low-risk extension of the Poppler audit.
3. **YAML authoring front end.** RenderCV, YAMLResume, and imprecv all accept
   YAML as the primary source format. Add a YAML-to-JSON schema-validated
   front end (with JSON Schema and editor autocomplete) while keeping JSON as
   the canonical internal model.
4. **JSON Resume import/export.** Adopt the JSON Resume schema as an import and
   export adapter so users can migrate from `resumed`, `resume-cli`, and theme
   ecosystems without rewriting content.
5. **Templates and themes.** Provide several built-in layout profiles/themes
   (one-page academic, engineering, compact, modern, classic) with preview
   images. Competitors differentiate heavily on templates (Reactive Resume has
   dozens; Awesome-CV and Typst template collections are popular).
6. **Cross-platform checker build.** The Rattle preview currently targets
   x86-64 Linux. Provide native arm64/x86-64 macOS builds when the Rattle
   toolchain supports them, plus a documented `qemu-x86_64` path and CI
   verification of the proof artifacts.
7. **Browser/editor experience.** Add a local web preview/editor (or a
   WASM-compiled core) with live PDF preview, form-based editing, and drag
   ordering. This is the main adoption barrier compared with Reactive Resume,
   OpenResume, magic-resume, and the many Next.js/Vue editors.
8. **PDF/Word/Markdown import to structured input.** OpenResume, Reactive
   Resume, and JadeAI extract existing résumés into editable data. Add a
   conservative importer that preserves source text and flags fields needing
   review, without fabricating content.
9. **Internationalization and CJK support.** The current character policy is
   Latin-oriented. Add a configurable Unicode policy and bundled or
   user-supplied fonts for CJK and other scripts; Typst-based builders
   (Chinese Resume in Typst, brilliant-CV) have strong coverage here.
10. **Packaging and CI.** Ship prebuilt binaries (or cargo/npm/Homebrew/Docker
    recipes), a `--version` command, GitHub/Woodpecker CI for build + proof
    checks, and checksummed releases like YAMLResume and RenderCV.

## Nice-to-have features

- **Watch mode**: rebuild on file changes (`typst watch`, RenderCV watch).
- **One-page fit assistant**: report how much content overflows and suggest
  trims; never shrink below policy minimums (JadeAI and quickcv offer auto-fit,
  but our policy forbids silent shrinking).
- **Cover letters**: share the same model, checker, and bundle format
  (Reactive Resume, Dossier, Awesome-CV).
- **Additional outputs**: HTML, Markdown, plain text, PNG previews, and JSON
  export alongside PDF/DOCX.
- **Optional AI tailoring**: job-description matching and rewrite suggestions
  behind an explicit opt-in, keeping the deterministic checker as the final
  gate (career-ops, Reactive Resume assistant, Dossier). Avoid sending private
  data by default.
- **Template gallery and screenshots** in `examples/` for every theme.
- **Font selection**: allow user-supplied fonts with checksummed font bundles
  and a documented license manifest; add a font-coverage diagnostic.
- **Benchmark suite**: compare checker/generator speed and memory across
  implementations (Rattle, Lean, SMT) and record results in `docs/`.
- **Cover-letter and multi-locale fixtures** in `examples/`.
- **Profile export/import** and `rattle-resume profile --template` presets.
- **Accessibility checks**: verify tagged structure, language metadata, and
  link annotations; expose a report for PDF/UA review.
- **Editor plugins**: VS Code/Typst-style live preview and schema completion.

## Non-goals

- Pixel-identical reproduction of arbitrary LaTeX or Word documents.
- Visual layout optimization or automatic content rewriting without review.
- Weakening the proof/policy gate for convenience (for example shrinking below
  10 pt body text or 0.5 in margins).

## Typst-parity layout work (completed)

The layout breadth gap against Typst-class templates is closed for a reviewed
corpus of nine theme families (`classic`, `moderncv`, `sb2nov`, `engineering`,
`deedy`, `modern-deedy`, `sidebar`, `compact`, `academic`):

- Schema v2 `layout` region tree: `stack`, `row`, `columns` (with `flow:
  synchronized | flowing`), `grid`, `overlay`, `bleed`, `blocks`.
- Synchronized sidebars repeat on every page; flowing columns fill a column to
  the page bottom then continue in the next.
- Region decorations: `fill { color }`, `rule { thickness, y? }`, `image {
  asset, sha256 }` (bundled assets, digest-checked, PDF XObjects).
- Themes as data: `themes/<name>.json` (profile + layout + decorations),
  `rattle-resume themes`, `export/export-pdf/export-rattle --theme <name>`.
- Proven predicates in a shared IR (`proofs/ir/predicates.json`): `regionValid`,
  `regionLeafValid`, `columnOrderValid`, `flowValid`, `decorationContained`,
  `coverage`, with Z3 obligations, AnTT specs, certificates re-checked by
  `verify`.
- Per-theme acceptance evidence: `docs/typst-parity/THEMES.md`,
  `docs/typst-parity/baselines.json`, `docs/typst-parity/reading-order.json`,
  `docs/typst-parity/theme-export.json`.

Policy minimums are unchanged: body >= 10 pt, margins >= 0.5 in, no silent
shrink, no dropped content.
