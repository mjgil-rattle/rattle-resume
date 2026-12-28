# 10× faster than Typst, with a proof attached

*How a résumé layout checker in Rattle went from seconds and a gigabyte per
export to a few milliseconds — and why the proof is paid for only once.*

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

The headline results, measured on a native x86-64 CI runner:

- The proved Rattle checker decides a one-page résumé in **2.9 ms** and a
  two-page CV in **4.2 ms** (median direct execution: 3.9 ms / 6.4 ms, peak
  RSS 4.5–5.0 MB).
- `export-rattle` (shaping, layout, `RR1` evidence) takes **24 ms / 41 ms** in
  CI — **10–16× faster than the Typst compile we measured** (399–439 ms
  medians on a loaded host; Typst was not run on the CI runner).
- A **full proof-checked export bundle** — PDF, proved checker run, Poppler
  audit, SHA-256 manifest, replayable evidence — takes **90 ms / 133 ms** in CI,
  still **3–5× faster than those Typst numbers**.
- The catch: proving the checker once took **10,337 s on a 4-vCPU aarch64 host
  through x86-64 emulation** (2 h 52 min), included in the repo's proof record.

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

About 65 % is one library theorem. Native x86-64 would likely take roughly
1–1.5 hours, but that is a guess; we have not run the proof natively. Peak
memory of the proof run was not recorded. The proof record, hashes and
sanitized log are in [`proof-verdict/`](proof-verdict/).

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
| one-page résumé RR1, 125 KB | **2.2–5.9 ms, median 3.9 ms** | **4.5 MB** |
| two-page CV RR1, 290 KB | **4.6–12.2 ms, median 6.4 ms** | **5.0 MB** |

That is **35–60× faster** than the emulated numbers. On GitHub Actions
(`ubuntu-latest`, native x86-64, no qemu), the CLI's `check` step measured
**2.9 ms** for the résumé and **4.2 ms** for the CV between step-log timestamps.

### Native x86-64 compilation and tests

A clean x86-64 Modal sandbox at commit `6b1f86c` gives explicit build numbers
(no qemu; recorded in [`TIMINGS.md`](TIMINGS.md)):

| Step | Wall | CPU (user + sys) | Peak RSS |
| --- | ---: | ---: | ---: |
| Clean `cargo build --release --locked` | **31.486 s** | 317.94 + 42.82 s | 1,190 MB (rustc) |
| `cargo test --release --locked` | **6.932 s** | 26.57 + 23.47 s | 623 MB |

GitHub Actions CI runs on a native x86-64 `ubuntu-latest` runner: cold release
build **1m16s–1m52s**, test-harness rebuild **3.8–5.6 s**, all **101 tests**
passing in about **1.2–1.6 s**.

## Two other ways to prove the same policy

### Lean 4: pay per document

Lean was the first version. The model, geometry, coverage and policy predicates
are a few hundred lines. Each export builds a `Certificate.lean` literal for the
specific document and proves acceptance with `decide +kernel`, so the kernel
reduces the whole certificate on every export.

That is a strong guarantee (small trusted kernel, axiom audit) and an expensive
one. For the bundled one-page fixture (about 50 blocks, 3.5k clusters, a 270 KB
certificate) the recorded cost was:

| | wall | CPU | peak memory |
| --- | ---: | ---: | ---: |
| before `noncomputable` certificate data | 8.45–8.50 s | 13.5 s | 1.26–1.30 GB |
| after `noncomputable` certificate data | **6.69–7.00 s** | 11.0–11.5 s | **1.04–1.08 GB** |

The `noncomputable` change is a good example of hidden Lean cost: the
certificate is pure data that is never executed, but Lean compiled each literal
to IR, costing about 1.4 s CPU and 0.2–0.3 GB. Marking the definitions
`noncomputable` left kernel reduction unchanged and cut compilation from about
1.4 s to about 0.1 s.

For the 7-page CV (174 blocks, 878 KB of `RR1`, a certificate about 4.4× larger)
we did **not** measure the Lean path end to end. Our estimate is 30–60 s and
2–5 GB; treat that as an extrapolation, not a result.

Lean's cost is per document — every export pays it. The one-time cost of the
proof itself, building the general soundness library from a clean tree
(`lake build`, 10 jobs, including `check_sound`), was **78.6–159.0 s wall**
across two runs on the same host at load average 23–38, with about **0.7 GB**
peak RSS. That is the analogue of Rattle's 10,337 s proof run; the 6.7–7.0 s
above is what is paid per document.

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
prediction was wrong.** The encoding got both universal theorems and all 11
regression checks proved in about two seconds on its first run. Re-running the
full script (`--tests`, 13 proofs total):

| run | wall | result |
| --- | ---: | --- |
| 1 | 7.79 s | 13 proved |
| 2 | 6.73 s | 13 proved |
| 3 | 8.00 s | 13 proved |

That wall time includes Python startup and importing `libz3`, and was measured
at host load average ~50, so the solver itself is a fraction of it. CPU time
across the three runs was **0.47–0.58 s user+sys**; peak RSS was about 50 MB by
`ru_maxrss`, only a rough guide for a process loading `libz3`.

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
| Cost to prove | **10,337 s** emulated (est. 1–1.5 h native) | **~7–8 s** (13 proofs, loaded host); 0.47–0.58 s CPU | **79–159 s** clean library build (10 jobs); ~0.7 GB peak |
| Cost per document (1-page) | **3.9 ms checker**; **24.1 ms `export-rattle`**; **89.5 ms** full bundle (CI native x86-64, ~5 MB checker / 33.7 MB bundle) | **0.47–0.58 s CPU, ~52 MB** if the 13-proof script is rerun per export; still does not inspect the document | **6.7–7.0 s, 11 s CPU, ~1.05 GB** |
| Cost per document (2-page) | **6.4 ms checker**; **40.8 ms `export-rattle`**; **132.6 ms** full bundle (CI native x86-64, ~5 MB checker / 41.5 MB bundle) | same as 1-page: the proof is input-independent and does not inspect the document | **not measured**; estimate 30–60 s and 2–5 GB |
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

### Loaded-host measurements: 1-page vs 2-page

We ran Typst, Tectonic (an XeTeX-based LaTeX engine), Chromium and our generator
on the same dummy documents (`examples/resume.json` and `examples/cv.json`,
converted to plain Typst, LaTeX and HTML layouts) on the 4-vCPU aarch64 host at
load average 21–37.

Layout numbers side by side (Rattle `export-rattle`, 7 runs; Typst 0.15.1 musl
binary, 7 runs):

| Layout step (loaded aarch64) | Rattle 1-page | Typst 1-page | Rattle 2-page | Typst 2-page |
| --- | ---: | ---: | ---: | ---: |
| Minimum | 175 ms | 277 ms | 62 ms | 198 ms |
| Median | 425 ms | 399 ms | 374 ms | 439 ms |
| Peak RSS | ~11 MB | ~21 MB | ~11 MB | ~23 MB |

Tectonic 0.17.0 (XeTeX LaTeX, warm bundle cache, 5 runs) and headless Chromium
to PDF (fresh profile, cold, 3 runs):

| Engine | 1-page | 2-page | Peak RSS |
| --- | ---: | ---: | ---: |
| Tectonic 0.17.0 | 4.5 s min / 7.4 s median | 3.2 s min / 5.4 s median | ~178 MB |
| Chromium (cold, fresh profile) | 7.3–9.7 s | 9.0–12.6 s | ~210 / ~208 MB (main process) |

Read this table carefully. Every aarch64 number is inflated by a loaded host;
the spread is wide because load average moved during the runs. Chromium's
7–13 s is a **cold start**, not a representative warm cost, and the published
~0.25–1 s warm figure is the more useful one; its RSS excludes helper
processes. Tectonic's first run on an empty cache took 54 s and downloaded
about 38 MB of packages; the table excludes that one-time bundle download. On
this loaded host, Rattle `export-rattle` (374–425 ms medians) and Typst
(399–439 ms medians) are in the same rough range.

### Native x86-64 CI numbers: beating Typst

GitHub Actions runs the same dummy examples through `scripts/demo.sh` on a
native x86-64 `ubuntu-latest` runner (no qemu). Layout numbers side by side
with the Typst measurements above:

| Layout comparison | Rattle 1-page | Typst 1-page | Rattle 2-page | Typst 2-page |
| --- | ---: | ---: | ---: | ---: |
| Layout step (Rattle = CI native `export-rattle`; Typst = loaded-aarch64 median) | **24.1 ms** | 399 ms | **40.8 ms** | 439 ms |
| Full proof-checked export bundle (Rattle CI native) | **89.5 ms** | — | **132.6 ms** | — |

Deltas between step-log timestamps in the latest CI run (`52346354781`, commit
`c424819`) were:

| CI step | 1-page résumé | 2-page CV |
| --- | ---: | ---: |
| `export-rattle` (shaping, layout, `RR1`) | **24.1 ms** | **40.8 ms** |
| `check` (proved checker) | **2.9 ms** | **4.2 ms** |
| full `export` bundle (RR1 + checker + PDF + Poppler audit) | **89.5 ms** | **132.6 ms** |
| `verify` bundle (re-encode, re-check, replay, audit) | **73.5 ms** | **114.1 ms** |

The earlier CI run (`52345835808`) was faster still: **16.1 / 26.9 ms** for
`export-rattle`, **73.1 / 99.7 ms** for full bundle export, and **61.2 / 88.0 ms**
for `verify`.

Against the Typst numbers we measured on the loaded aarch64 host (277 / 198 ms
minimum, 399 / 439 ms median), the native-CI results are:

- `export-rattle` (layout + `RR1` only): **10–16× faster** than Typst's medians;
- full proof-checked export bundle: **3–5× faster** than Typst's medians, and it
  already includes the proved checker, PDF emission, Poppler audit and the
  replayable evidence bundle;
- `check` and `verify` are also faster than Typst's compile.

The comparison is not same-host: Typst ran on the loaded 4-vCPU aarch64 box,
while these Rattle numbers come from a native x86-64 GitHub Actions runner. We
did not measure Typst on the CI runner, so this is a measured win in the runs we
have, not a hardware-controlled benchmark.

What we can say is the shape of the comparison:

- Typst, LaTeX and Chromium give you a PDF, quickly, and no statement about it.
- `rattle-resume` gives you a PDF plus a bundle whose layout evidence a proved
  executable accepted, and `verify` replays it byte for byte.
- The proof is real, but it is about layout policy only.

## What the proof does not say

This part matters, and it is the part most likely to be overstated in a
headline.

- The proof says the checker meets its contracts. It says nothing about whether
  those contracts say enough. A weak specification gives a strong-looking proof
  of nothing.
- The Rattle compiler's own checker is not itself verified, and the result rests
  on the proof kit's logic and standard library proofs.
- The trust boundary still includes the Rust generator, font parsing, HarfRust
  shaping, Krilla PDF serialization, Poppler and the operating system.
- The PDF is audited for searchable text, reading order, embedded fonts with
  Unicode maps, links, page count and cluster origins. It is **not** a formal
  proof of PDF byte semantics, visual fidelity or shaping.
- `RR1` is produced by the same Rust code the checker is auditing. We check that
  the plan satisfies the policy; we do not prove the plan matches pixels.

## Lessons

1. **Where you put the proof decides the cost.** Per-document kernel proofs cost
   seconds and about a gigabyte per export. A proved checker costs hours once
   and a process launch afterwards. If your input varies and your volume is not
   trivial, prove the program, not the data.
2. **Check your intuition before predicting.** We estimated Z3 at "seconds to
   hours, GBs of RAM" on nonlinear-arithmetic grounds and were wrong by orders
   of magnitude. The measurement took less time than the estimate.
3. **Lean cost hides in compilation.** A one-keyword `noncomputable` change
   saved about 1.4 s of CPU and 0.2–0.3 GB per export, with identical kernel
   behavior.
4. **Emulation wrecks small timings.** Our early Rattle per-document figures
   were mostly qemu startup. The 4.6× larger input costing almost the same, and
   native x86-64 taking 3.9–6.4 ms versus 138–260 ms under emulation, are the
   tell.
5. **"Verified" has a perimeter.** The useful question is not "is it proved?"
   but "what exactly is the theorem about, and what executes in production?"

## Measurement caveats

- The main aarch64 host is 4 vCPU Linux with 24 GB RAM, running unrelated
  automation at load average 21–66 during measurements; those wall-clock
  numbers are upper bounds.
- Native x86-64 numbers come from two sources: GitHub Actions `ubuntu-latest`
  runs `52346354781` (commit `c424819`) and `52345835808` (commit `06dd7ab`),
  and an x86-64 Modal sandbox at commit `6b1f86c` recorded in
  [`TIMINGS.md`](TIMINGS.md). CI demo timings are deltas between step-log
  timestamps (millisecond precision) around `scripts/demo.sh`, so they include
  shell and process startup rather than being loop medians. Typst was not
  measured on the CI runner.
- Lean per-document numbers are from `docs/tdd.md` in the private generator
  repository, measured on the same aarch64 host on a private fixture. The Lean
  library-build time (79–159 s) was re-measured there from a clean `lake build`
  on the same host at load average 23–38. Rattle per-document private-fixture
  numbers come from the same private fixtures; neither can be re-run from this
  repository, which ships dummy data.
- Rattle's checker is an x86-64 executable. Emulated numbers used qemu/docker
  on the aarch64 host; native x86-64 numbers (3.9–6.4 ms checker median,
  4.5–5.0 MB RSS, 0.09–0.13 s full CI bundle) were measured natively without
  qemu.
- The Z3 figures are three runs each of one script, including interpreter and
  `libz3` import time.
- The Rattle export, Typst, Tectonic and Chromium figures use the dummy examples
  in this repository and a deliberately plain Typst/LaTeX/HTML translation, so
  they are not comparable with the private-fixture numbers above. Typst was
  measured with the official 0.15.1 musl release binary; an earlier segfault was
  a truncated copy of that binary, not a sandbox failure. LaTeX was measured
  with portable Tectonic 0.17.0 (XeTeX), not a system TeX Live install; the
  bundle download was excluded from the timings. Figures for other LaTeX
  distributions are public rules of thumb.

## Reproducing

```sh
cargo build --release --locked

# generate RR1 evidence and run the proved checker
./target/release/rattle-resume export-rattle \
  --input examples/resume.json --out resume.rr1
./target/release/rattle-resume check \
  --input resume.rr1 --rattle-checker prebuilt/resume_rattle_check-linux-x86_64

# full bundle, then independent replay
./target/release/rattle-resume export \
  --input examples/cv.json --out bundle-cv \
  --rattle-checker prebuilt/resume_rattle_check-linux-x86_64
./target/release/rattle-resume verify bundle-cv \
  --rattle-checker prebuilt/resume_rattle_check-linux-x86_64
```

The prebuilt checker is `prebuilt/resume_rattle_check-linux-x86_64`, SHA-256
`a0a71e2200c9d7a5ab902d5bfcc5c052114e6ca9692dbba11a2ae88e63b511c9`. The proof
log, goals and record are in [`docs/proof-verdict/`](proof-verdict/), and the
step-by-step verdict is in [`VERIFICATION.md`](VERIFICATION.md). Everything
here, including every example name and URL, is fictional dummy data under a 0BSD
license.
