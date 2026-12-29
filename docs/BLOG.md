# Prove once, run in milliseconds: a proof-checked résumé pipeline

*How the same layout policy written in Rattle, Z3, and Lean 4 compares — and
what happened when we benchmarked the PDF path against Typst on the same
runner.*

A résumé looks small until you try to write down its rules: nothing outside the
margins, body text at least 10 pt, every glyph cluster accounted for, section
headings that never strand at the bottom of a page, page groups that stay
together, links that point where they say. Most tools enforce those rules by
eyeballing a PDF. We wanted a generator that **refuses to emit a layout it
cannot justify**.

That led to the same acceptance policy written three ways — as a proved checker
in Rattle, as a per-document Lean 4 certificate, and as an SMT encoding in Z3 —
plus a generation comparison against the tools people actually use for résumés:
Typst, LaTeX and headless Chromium.

## Headline results

- The proved Rattle checker decides a one-page résumé in **1.3 ms** and a
  two-page CV in **2.5 ms** (native x86-64 GitHub Actions medians, 20-run
  loops; the `check` CLI measures **2.4 / 3.6 ms**). An earlier native Modal
  sandbox measured 3.9 / 6.4 ms with 4.5–5.0 MB peak RSS.
- On the **same native x86-64 GitHub Actions runner** (run `52445576107`,
  commit `1cadecc`), with the same document content, fonts and page counts
  (1 page / 2 pages), and 15 runs per command:
  - Rattle layout + `RR1` only (`export-rattle`): **4.4 ms / 6.9 ms**.
  - Rattle layout + Krilla → PDF only (`export-pdf`): **7.6 ms / 11.0 ms**
    (peak RSS **9.7 MB / 10.9 MB**).
  - Rattle full proof bundle (PDF + proved checker + Poppler audit + manifest):
    **20.2 ms / 26.2 ms**.
  - Typst 0.15.1 compile to PDF (`typst compile`): **47.2 ms / 58.6 ms** (peak
    RSS **27.5 MB / 28.9 MB**).
- So **PDF-to-PDF, Rattle is 6.2× faster on the one-page résumé and 5.3×
  faster on the two-page CV** in this run. The full proof bundle is also faster
  than Typst's compile (**2.3× / 2.2×**), while also running the proved
  checker, the Poppler audit and artifact digests. The Rattle PDFs are slightly
  larger (51,985 vs 50,559 bytes and 73,032 vs 69,043 bytes) because the fast
  encoder no longer repacks objects through lopdf.
- The catch: proving the checker once took **10,337 s on a 4-vCPU aarch64 host
  through x86-64 emulation** (2 h 52 min). Natively on the GitHub Actions
  x86-64 runner the same proof takes **30.9 s wall** (11 steps, 28.7 s in the
  prover, 93.4 s CPU, 1.18 GB peak RSS).

All of the artifacts, dummy examples, proof logs and CI numbers are public in
[`rattle-resume`](../README.md).

## What is being checked

A document is a typed JSON model: a three-cell header, ordered blocks
(`section`, `row`, `compact`, `paragraph`, `bullet`), keep rules, line limits
and a layout profile (typography, margins, page budget). Geometry is integer
1/4096 PDF points, so there is no floating-point slop to argue about.

The Rust generator shapes text with HarfRust, plans lines and pages, and writes
a tagged PDF with Krilla. It also writes the layout as a flat evidence file,
`RR1`: newline-delimited decimal integers describing every box, glyph ink
rectangle, cluster chain, run, line, page group and profile field. The checker
reads `RR1` and answers `verdict=true` or `verdict=false`. Rejected layouts are
never silently repaired by shrinking text or margins.

The policy is shared by all three implementations: box containment, glyph ink
boxes, cluster chains, source coverage, profile ranges, block and header
policy, and page-group rules, combined into one `check` function that must imply
a `ValidLayout` predicate:

```
∀ document d. check d = true  →  ValidLayout d
```

## Rattle: prove once, run in milliseconds

[Rattle](https://github.com/mjgil-rattle) is a language-plus-prover aimed at
this shape of problem: write ordinary total functions, attach contracts, prove
the contracts once, and link a native executable.

The checker lives in three pieces:

- `lib/specs/Lib.antt` states the specification predicates;
- `lib/src/lib.rt` implements the checker with contracts of the form
  `ensures { result ≡ specs.<predicate> … }`, so it cannot panic or diverge;
- `bin/src/main.rt` parses `RR1` and prints the verdict.

`cargo rattle prove` discharges every contract once and produces
`resume_rattle_check`. After that, *any* document is decided by running that
binary. The exported bundle binds the checker, exact `RR1` bytes, PDF and fonts
with SHA-256 digests, and `verify` re-encodes, re-runs and replays all of it.

### The one-time proof

The whole-program proof passed with zero open goals and zero errors. It ran on
a 4-vCPU aarch64 host through an x86-64 preview kit **under qemu user-mode
emulation**, so this is a pessimistic figure:

| Step | Elapsed |
| --- | ---: |
| interface of `resume_rattle` | 8.8 s |
| theorem of the tests | 20.8 s |
| contracts of `resume_rattle` | 572.5 s |
| theorem of `resume_rattle` | 6,746.6 s |
| typing of `resume_rattle` | 158.2 s |
| interface / bodies / tests of `resume_rattle_check` | 5.8 + 7.5 + 13.5 s |
| theorem of `resume_rattle_check` | 1,199.4 s |
| bodies of `resume_rattle` | 15.9 s |
| verdict of `resume_rattle_check` (whole program) | 1,584.9 s |
| **Total (11 steps)** | **10,337 s ≈ 2 h 52 min** |

About 65 % is one library theorem. The earlier guess that native x86-64 would
take 1–1.5 hours was pessimistic: the full CI run (`52445576107`) measured
**30.90 s wall** (11 steps, 28.7 s in the prover), **87.06 s user + 6.35 s
sys**, and **1.18 GB peak RSS** with the preview.2 proof kit. The proof record,
hashes and sanitized log are in [`proof-verdict/`](proof-verdict/).

### Per-document check: emulation vs native

The checker is a linear pass over a flat integer file. Under qemu emulation on
the aarch64 host:

| Input | `RR1` size | wall (x86-64 emulation) | peak RSS |
| --- | ---: | ---: | ---: |
| one-page résumé (private fixture) | 192 KB | 138–227 ms | ~33 MB |
| 7-page CV (private fixture) | 878 KB | 187–260 ms | ~33 MB |

The 4.6× larger input costs almost nothing extra: process startup and
emulation dominate. Natively on x86-64, measured in 20-run loops:

| Input | wall (native x86-64) | peak RSS (`time -v`) |
| --- | ---: | ---: |
| one-page résumé RR1, 125 KB | **1.27–2.16 ms, median 1.3 ms** | **0.6 MB** |
| two-page CV RR1, 290 KB | **2.45–2.57 ms, median 2.5 ms** | **1.3 MB** |

That is roughly **75–190× faster** than the emulated numbers (the earlier
3.9–6.4 ms sandbox figures came from a slower host). On GitHub Actions
(`ubuntu-latest`, native x86-64, no qemu), the CLI's `check` command measured
**2.4 ms** for the résumé and **3.6 ms** for the CV in the latest run.

### Native x86-64 compilation and tests

A clean x86-64 Modal sandbox at commit `6b1f86c` gives explicit build numbers
(no qemu; recorded in [`TIMINGS.md`](TIMINGS.md)):

| Step | Wall | CPU (user + sys) | Peak RSS |
| --- | ---: | ---: | ---: |
| Clean `cargo build --release --locked` | **31.486 s** | 317.94 + 42.82 s | 1,190 MB (rustc) |
| `cargo test --release --locked` | **6.932 s** | 26.57 + 23.47 s | 623 MB |

In the full benchmark run `52445576107` (commit `1cadecc`) on a native x86-64
`ubuntu-latest` runner, a clean `cargo build --release --locked` took
**112.0 s wall** (421.9 s CPU, 793 MB peak RSS), `cargo test --release --locked`
took **8.31 s wall** (29.85 s CPU, 347 MB) and all **101 tests** passed. Earlier
CI runs measured a 1m16s–1m52s build and 1.2–1.6 s test execution.

## Two other ways to prove the same policy

### Lean 4: pay per document

Lean was the first version. The model, geometry, coverage and policy predicates
are a few hundred lines. Each export builds a `Certificate.lean` literal for the
specific document and proves acceptance with `decide +kernel`, so the kernel
reduces the whole certificate on every export.

That is a strong guarantee (small trusted kernel, axiom audit) and an expensive
one. On the full native x86-64 CI run (`52445576107`, three certificate runs
each) the bundled one-page fixture measured:

| | wall | CPU | peak memory |
| --- | ---: | ---: | ---: |
| before `noncomputable` certificate data | 9.77 s | 16.98 s | 1.19 GB |
| after `noncomputable` certificate data | **9.13 s** | **14.17 s** | **1.09 GB** |
| two-page CV after `noncomputable` (3 runs) | **21.47 s** | **32.93 s** | **1.56 GB** |

The `noncomputable` change is a good example of hidden Lean cost: the
certificate is pure data that is never executed, but Lean compiled each literal
to IR, costing about 1 s wall, 2 s CPU and 0.15 GB. Marking the definitions
`noncomputable` left kernel reduction unchanged and cut compilation from about
1.4 s to about 0.1 s on the earlier loaded-host fixture.

The CV path is now measured end to end by the full runner: a certificate about
4.4× larger than the résumé's costs 21.47 s wall, 32.93 s CPU and 1.56 GB peak
RSS.

Lean's cost is per document — every export pays it. The one-time cost of the
proof itself, building the general soundness library from a clean tree
(`lake build`, 10 jobs, including `check_sound`), was **5.11 s wall / 5.77 s
CPU / 750 MB** on the native x86-64 CI runner. Earlier, on the loaded aarch64
host at load average 23–38, the same clean build took 78.6–159.0 s. That is the
analogue of Rattle's one-time proof; the 9.13 s above is what is paid per
document.

### Z3: cheap to prove, different trust base

The Z3 version (`z3/ResumeVerify.py` in the private generator repository)
mirrors the Lean model with Z3 algebraic datatypes and SMT sequences, mirrors
the same `Geometry`, `Coverage` and `Policy` predicates, and proves two
universal statements by showing their negations are unsatisfiable:

- `check_sound`: `∀ d, check d → ValidLayout d`
- `check_margin_lower_bound`: accepted documents keep at least the 0.5-inch
  margins

It also reproduces the closed regression checks from the Lean test file (empty
input rejected, overhang rejected, repeated cluster accepted, broken cluster
rejected, page-group splits, profile margin bounds).

Before writing it, our own estimate was pessimistic. Products like
`b.left * r.size` make the encoding nonlinear integer arithmetic with
quantifiers over lists, so we predicted timeouts and gigabytes. **That
prediction was wrong.** In the full native x86-64 CI run (`52445576107`, three
runs each):

| run | wall | CPU | result |
| --- | ---: | ---: | --- |
| general script (`z3/ResumeVerify.py`) | 0.220 s | 0.210 s | both theorems proved |
| full tests (`--tests`, 13 proofs total) | 0.309 s | 0.300 s | 13 proved |

Peak RSS was about 64 MB by `ru_maxrss`; that includes Python startup and
loading `libz3`, so the solver itself is a fraction of it. Earlier, on the
loaded aarch64 host, the same 13-proof run took 6.73–8.00 s wall and
0.47–0.58 s CPU; the native CI runner is far faster.

Why it is so cheap: the SMT encoding does not run the checker on a document at
all. It proves the *shape* of the implication once, and Z3's sequence and
datatype theories handle it without instantiating real documents. What you pay
for instead is trust: Z3 produces an answer, not a small kernel certificate,
and the encoding is a hand-translation of the Lean model argued by a test suite.
It is a separate trust base and neither replaces nor strengthens either export
path.

## Rattle vs Z3 vs Lean 4

| | Rattle | Z3 | Lean 4 |
| --- | --- | --- | --- |
| What is proved | contracts on the compiled checker, once | `check_sound` over an SMT model, once | `check → ValidLayout`, per-document certificate by kernel reduction |
| Cost to prove | **30.9 s** native x86-64 CI (was 10,337 s emulated) | **~0.31 s** (13 proofs on native CI); 0.30 s CPU | **5.11 s** clean library build (10 jobs); 750 MB peak |
| Cost per document (1-page) | **1.3 ms checker**; **4.4 ms layout + `RR1`**; **7.6 ms layout + PDF**; **20.2 ms** full bundle (same-host CI x86-64, 15-run medians) | **~0.31 s wall, 0.30 s CPU, ~64 MB** if the 13-proof script is rerun per export; still does not inspect the document | **9.13 s, 14.2 s CPU, 1.09 GB** |
| Cost per document (2-page) | **2.5 ms checker**; **6.9 ms layout + `RR1`**; **11.0 ms layout + PDF**; **26.2 ms** full bundle (same-host CI x86-64, 15-run medians) | same as 1-page: the proof is input-independent and does not inspect the document | **21.47 s, 32.93 s CPU, 1.56 GB** |
| What runs in production | proved native binary | nothing; proof is offline | Lean kernel on each export |
| Evidence you ship | proved executable + SHA-256 + RR1 replay | script + Z3 binary | certificate + theorem |
| Trusted base | Rattle compiler/checker, proof kit logic, x86-64 model | Z3 solver (no independent certificate) | Lean kernel + axiom audit |

The honest summary: **Rattle is the only column where the thing we proved is
the thing we run.** The Z3 result is about a model; the Lean theorem is about a
model and the certificate is about a document. In Rattle the contracts are
about the executable that decides every future export.

## Generation side: Rattle vs Typst, LaTeX and Chromium

The checker is only half the story. A reader's first question is reasonably
"why not just use Typst?"

| Stack | Representative projects | Fixed layout guarantee? | Notes |
| --- | --- | --- | --- |
| `rattle-resume` | this repository | **yes**, proved checker over `RR1` | fast native generator, fewer features, no templates yet |
| Typst | RenderCV, YAMLResume, brilliant-CV, modern-cv, imprecv | no | fast single binary, good typography, template ecosystem |
| LaTeX (XeTeX / LuaLaTeX) | Awesome-CV, sb2nov/resume, Deedy-Resume | no | mature, slowest of the group, large toolchain |
| Headless Chromium | JSON Resume Puppeteer tools, Dossier, magic-resume | no | easiest authoring (HTML/CSS), heaviest runtime |
| Custom PDF engine | Reactive Resume (Forme), OpenResume (React-PDF) | no | in-browser, good UX, no layout proof |

Published-style figures we collected for those families (not measured by us;
order of magnitude): Typst about 0.1–0.2 s and tens of MB, LaTeX about 1–5 s,
headless Chromium about 0.25–1 s warm and around 500 MB with the browser.

### Same-host CI benchmark: stage by stage

A fair comparison has to be on the same host, with the same document content
and fonts, and it has to compare the same stage. In full benchmark run
`52445576107` (branch `bench-full`, commit `1cadecc`; `ubuntu-latest`, 4 vCPU,
native x86-64, Rust 1.94.1, Typst 0.15.1) we ran each command 15 times and
recorded medians. Both sides produce the same page counts: 1 page for `resume`,
2 pages for `cv`.

| Measurement (same host, 15-run medians) | Rattle 1-page | Typst 1-page | Rattle 2-page | Typst 2-page |
| --- | ---: | ---: | ---: | ---: |
| Layout + `RR1` only (`export-rattle`) | **4.4 ms** | — | **6.9 ms** | — |
| **Layout + Krilla → PDF only** (`export-pdf`) | **7.6 ms** | **47.2 ms** | **11.0 ms** | **58.6 ms** |
| Full proof bundle (PDF + proved checker + Poppler + manifest) | **20.2 ms** | — | **26.2 ms** | — |
| Peak RSS, PDF stage | **9.7 MB** | **27.5 MB** | **10.9 MB** | **28.9 MB** |
| PDF size | 51,985 bytes | 50,559 bytes | 73,032 bytes | 69,043 bytes |

Typst has no layout-only mode: `typst compile` typesets and writes the PDF in
one process. The apples-to-apples row is therefore **layout + PDF**:
`export-pdf` runs layout, batched Krilla text-run emission and Krilla
content-stream compression, without the proved checker, Poppler audit or
manifest. The full bundle adds the proved checker, one Poppler `pdftotext`
process plus in-process structure/font/geometry checks, and bundle digests.

What the numbers say:

- **PDF-to-PDF, Rattle is faster than Typst on this runner.** Rattle is
  **6.2× faster** on the 1-page résumé (7.6 vs 47.2 ms) and **5.3× faster** on
  the 2-page CV (11.0 vs 58.6 ms). Typst's medians moved up in this run versus
  the previous full run (`52401747917`: 41.1 / 49.1 ms); against those earlier
  Typst medians the same Rattle PDFs are still 5.4× / 4.5× faster. Compared
  with the previous Rattle stage numbers (14.1 / 19.8 ms), the second speed pass
  cut the Rattle PDF stage by about 45%.
- **Rattle's layout-only stage is faster** (4.4 vs 47.2 ms; 6.9 vs 58.6 ms),
  but that stage does not generate a PDF, so comparing it with `typst compile`
  overstates the speedup.
- **The full proof bundle is also faster than Typst compile** (20.2 vs 47.2 ms;
  26.2 vs 58.6 ms), while also running the proved checker, the Poppler audit,
  SHA-256 digests and bundle packaging. In the old run `52362615557` it was
  86.3 / 125.8 ms.
- **Memory is lower**: the PDF stage peaks at 9.7–10.9 MB for Rattle and
  27.5–28.9 MB for Typst. The per-document *checker* itself is much smaller
  (0.6–1.3 MB RSS in the latest native run).
- **PDF size is slightly larger than Typst's** (51,985 vs 50,559 bytes and
  73,032 vs 69,043 bytes) because the fast encoder no longer repacks objects
  through lopdf. The legacy `compact` encoding remains available for replaying
  historical bundles and produces the older 38,092 / 48,138 byte PDFs.

The Typst template is a plain translation of the same JSON content using the
same bundled Linux Libertine O font files, with the same page counts; it is not
a pixel-identical reproduction of Rattle's layout. Treat the timings as a
same-host PDF-generation benchmark, not a visual-fidelity comparison.

### Full runner: Tectonic and Chromium on the same runner

The full `bench-full` job also measured the other generation stacks on the same
4-vCPU x86-64 runner:

| Engine | 1-page median | 2-page median | Peak RSS | PDF size |
| --- | ---: | ---: | ---: | ---: |
| Tectonic 0.17.0 (XeTeX, warm cache, 5 runs) | **0.512 s** | **0.514 s** | ~182 MB | 14,300 / 17,657 bytes |
| Chromium 159.0.8154.0 (headless, fresh profile, 3 runs) | **0.795 s** (0.921 s CPU) | **0.861 s** (0.930 s CPU) | ~251 / ~252 MB (main process) | 98,660 / 117,737 bytes |

Tectonic's first cache warm-up took 49.54 s wall / 2.41 s CPU and downloaded
about 42.6 MB of packages; the medians above use the warm cache. Chromium was
cold with a fresh profile on every run, and its RSS excludes helper processes;
warm browser figures are lower. Earlier measurements on the loaded aarch64 host
(Tectonic 4.5–7.4 s, cold Chromium 7–13 s, and the first Rattle/Typst layout
numbers) are cross-host context only and are not comparable with these native
CI results.

## What the proof does not say

This part matters, and it is the part most likely to be overstated in a
headline.

- The proof says the checker meets its contracts. It says nothing about whether
  those contracts say enough. A weak specification gives a strong-looking proof
  of nothing.
- The Rattle compiler's own checker is not itself verified, and the result rests
  on the proof kit's logic and standard library proofs.
- The trust boundary still includes the Rust generator, font parsing, HarfRust
  shaping, Krilla PDF serialization, lopdf-based legacy replay/audit, Poppler
  and the operating system.
- The PDF is audited for searchable text, reading order, embedded fonts with
  Unicode maps, links, page count and cluster origins. It is **not** a formal
  proof of PDF byte semantics, visual fidelity or shaping.
- `RR1` is produced by the same Rust code the checker is auditing. We check that
  the plan satisfies the policy; we do not prove the plan matches pixels.

## Lessons

1. **Where you put the proof decides the cost.** Per-document kernel proofs cost
   seconds and about a gigabyte per export. A proved checker costs 29 s natively
   (10,337 s under emulation) once and a process launch afterwards. If your
   input varies and your volume is not trivial, prove the program, not the
   data.
2. **Check your intuition before predicting.** We estimated Z3 at "seconds to
   hours, GBs of RAM" on nonlinear-arithmetic grounds and were wrong by orders
   of magnitude. The measurement took less time than the estimate.
3. **Lean cost hides in compilation.** A one-keyword `noncomputable` change
   saved about 1 s wall, 2 s CPU and 0.15 GB per export on the native CI run,
   with identical kernel behavior.
4. **Emulation wrecks small timings.** Our early Rattle per-document figures
   were mostly qemu startup. The 4.6× larger input costing almost the same, and
   native x86-64 taking 1.2–6.4 ms versus 138–260 ms under emulation, are the
   tell.
5. **Compare the same stage on the same host.** Our first generation table
   compared Rattle's layout-only stage on native CI against Typst's full compile
   on a loaded aarch64 host and looked like a 10–16× win. With the old encoder
   on the same runner, PDF-to-PDF Rattle was 1.1–1.7× slower. Two speed passes
   later — removing the redundant validation and lopdf double pass, batching
   Krilla glyph runs, caching font metrics and HarfRust shape plans,
   precomputing pinned font digests at build time, pooling glyph boxes,
   serializing `plan.json` directly, and overlapping the checker and Poppler
   audit with export work — Rattle is **5.3–6.2× faster** on PDF-to-PDF and
   **2.2–2.3× faster** for the full proof bundle in this run (and 4.5–5.4× /
   1.9–2.0× against the previous run's Typst medians). The layout-only stage is
   still not a substitute for a PDF compile.
6. **"Verified" has a perimeter.** The useful question is not "is it proved?"
   but "what exactly is the theorem about, and what executes in production?"

## Measurement caveats

- **Same-host CI benchmark**: full GitHub Actions run `52445576107` (branch
  `bench-full`, commit `1cadecc`, incorporating the second speed pass
  `bf61ce8`), `ubuntu-latest` (4 vCPU, native x86-64), Rust 1.94.1, Typst
  0.15.1, 15 subprocess invocations per command; numbers are medians including
  process startup. Peak RSS is from one instrumented invocation per command.
  Typst uses a plain translation of the same document content and bundled font
  files with matching page counts, not a pixel-identical layout. Rattle's
  `export-pdf` stage emits layout + batched Krilla text runs with Krilla
  content-stream compression (no lopdf compaction pass), but excludes the proved
  checker, Poppler audit and manifest; the full bundle includes those extras.
- The earlier same-host CI run `52401747917` (commit `818f985`) measured the
  first fast encoder pass (10.6 / 14.1 / 28.8 ms for 1-page layout, PDF and
  bundle) and is cited for the second-pass before/after ratio; the pre-fast
  encoder run `52362615557` (commit `1698b9d`) is cited for the older 45.6 /
  80.8 ms PDF-stage numbers; earlier CI runs
  `52346354781` (commit `c424819`) and `52345835808` (commit `06dd7ab`) supplied
  the older `check` and `verify` step-log deltas.
- The earlier aarch64 host is 4 vCPU Linux with 24 GB RAM, running unrelated
  automation at load average 21–66 during measurements; those wall-clock
  numbers are upper bounds and are not comparable with the native CI benchmark.
- Native x86-64 build/test and direct checker numbers come from the full CI run
  `52445576107` and, for historical comparison, an earlier x86-64 Modal sandbox
  at commit `6b1f86c` recorded in [`TIMINGS.md`](TIMINGS.md).
- Lean, Z3 and the native Rattle proof figures all come from the full CI run
  `52445576107` (`bench_full_lean_z3.py` and `bench_proof.sh`, three runs each
  for certificates/Z3, two for the clean Lean library build). The earlier
  private-fixture Lean/Z3 numbers on the loaded aarch64 host are historical
  context only; these repo figures use the bundled dummy examples.
- Rattle's checker is an x86-64 executable. Emulated numbers used qemu/docker
  on the aarch64 host; native x86-64 numbers (1.3–2.5 ms checker median,
  0.6–1.3 MB RSS) were measured natively without qemu on CI.
- The Z3 figures are three runs each of one script, including interpreter and
  `libz3` import time.
- The Rattle export, Typst, Tectonic and Chromium figures use the dummy examples
  in this repository and a deliberately plain Typst/LaTeX/HTML translation, so
  they are not comparable with the private-fixture numbers above. Typst was
  measured with the official 0.15.1 musl release binary; an earlier segfault was
  a truncated copy of that binary, not a sandbox failure. LaTeX was measured
  with portable Tectonic 0.17.0 (XeTeX), not a system TeX Live install; the
  bundle download was excluded from the warm medians. Figures for other LaTeX
  distributions are public rules of thumb.
- PDF sizes are not directly comparable across encoders: the fast Krilla path
  omits lopdf object-stream repacking, so its PDFs are larger than the legacy
  `compact` encoding and slightly larger than Typst's.

## Reproducing

```sh
cargo build --release --locked

# generate RR1 evidence and run the proved checker
./target/release/rattle-resume export-rattle \
  --input examples/resume.json --out resume.rr1
./target/release/rattle-resume check \
  --input resume.rr1 --rattle-checker prebuilt/resume_rattle_check-linux-x86_64

# layout + PDF only (no checker, Poppler audit or manifest)
./target/release/rattle-resume export-pdf \
  --input examples/resume.json --out resume.pdf

# full bundle, then independent replay
./target/release/rattle-resume export \
  --input examples/cv.json --out bundle-cv \
  --rattle-checker prebuilt/resume_rattle_check-linux-x86_64
./target/release/rattle-resume verify bundle-cv \
  --rattle-checker prebuilt/resume_rattle_check-linux-x86_64
```

GitHub Actions downloads Typst 0.15.1 and runs `scripts/bench_ci.py` on every
push via `scripts/demo.sh`; the step log contains the full JSON result between
`RATTLE_BENCH_JSON_BEGIN` and `RATTLE_BENCH_JSON_END`. The `bench-full` branch
additionally runs `scripts/run_bench_full.sh` (clean build/test, native checker
loops, Rattle/Typst stages, Tectonic, Chromium, Lean 4, Z3 and the native
x86-64 Rattle proof); the latest full result is run `52445576107`.

The prebuilt checker is `prebuilt/resume_rattle_check-linux-x86_64`, SHA-256
`a0a71e2200c9d7a5ab902d5bfcc5c052114e6ca9692dbba11a2ae88e63b511c9`. The proof
log, goals and record are in [`docs/proof-verdict/`](proof-verdict/), and the
step-by-step verdict is in [`VERIFICATION.md`](VERIFICATION.md). Everything
here, including every example name and URL, is fictional dummy data under a 0BSD
license.
