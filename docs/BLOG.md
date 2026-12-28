# Proving a résumé layout checker three ways: Lean, Rattle and Z3

*Draft for Hacker News / engineering blog. All numbers come from one noisy
4-vCPU aarch64 box; see "Measurement caveats" before quoting anything.*

A résumé is a small document with surprisingly strict rules: nothing outside
the margins, no text smaller than 10 pt, every glyph cluster accounted for,
section headings that never strand at the bottom of a page, links that point
where they say. Most tools enforce those rules by eyeballing a PDF. We wanted a
generator that **refuses to emit a layout it cannot justify**.

That turned into a small experiment. We wrote the same acceptance checker three
times, in three very different proof systems, and then measured what each one
costs when you run it on every document:

- **Lean 4**: the checker plus a soundness theorem, with every document
  certified by kernel reduction.
- **Rattle**: a proved-once checker compiled to a native executable, the design
  published in [`rattle-resume`](../README.md).
- **Z3**: an SMT encoding of the same model, proving the soundness statement
  for all inputs.

We also compared the *generation* side against the tools most people actually
use for résumés: Typst, LaTeX, and headless Chromium.

The short version: the three provers have almost nothing in common cost-wise.
Moving the proof from the document to the checker took the per-export cost from
**seconds and a gigabyte** to **a process launch**, and it moved the pain to a
one-time proof that takes about three hours.

## What is being checked

A document is a typed JSON model: a three-cell header, ordered blocks
(`section`, `row`, `compact`, `paragraph`, `bullet`), keep rules, line limits
and a layout profile (typography, margins, page budget). Geometry is integer
1/4096 PDF points, so there is no floating-point slop to argue about.

The Rust generator shapes text with HarfRust, plans lines and pages, and writes
a tagged PDF with Krilla. It also writes the layout as a flat evidence file,
`RR1`: newline-delimited decimal integers describing every box, glyph ink
rectangle, cluster chain, run, line, page group and profile field. The checker
reads `RR1` and answers `verdict=true` or `verdict=false`. A rejected layout is
never silently repaired by shrinking text or margins.

The policy is the same in all three implementations: box containment, glyph ink
boxes, cluster chains, source coverage, profile ranges, block and header
policy, and page-group rules, combined into one `check` function that must imply
a `ValidLayout` predicate. The theorem we want is, informally:

```
∀ document d. check d = true  →  ValidLayout d
```

## Implementation 1: Lean 4

Lean was the first version. The model, geometry, coverage and policy
predicates are a few hundred lines. Each export builds a `Certificate.lean`
literal for the specific document and proves acceptance with `decide +kernel`,
so the kernel reduces the whole certificate on every export.

That is a strong guarantee (small trusted kernel, axiom audit) and an expensive
one. For the bundled one-page fixture (about 50 blocks, 3.5k clusters, a 270 KB
certificate) the recorded cost was:

| | wall | CPU | peak memory |
| --- | ---: | ---: | ---: |
| before `noncomputable` certificate data | 8.45–8.50 s | 13.5 s | 1.26–1.30 GB |
| after `noncomputable` certificate data | **6.69–7.00 s** | 11.0–11.5 s | **1.04–1.08 GB** |

The `noncomputable` change is a good example of how Lean cost hides in places
you would not guess. The certificate is pure data that is never executed, but
Lean still compiled each literal to IR, costing about 1.4 s of CPU and
0.2–0.3 GB. Marking the definitions `noncomputable` leaves kernel reduction
unchanged (the kernel still unfolds them) and cut the compilation phase from
about 1.4 s to about 0.1 s.

For the 7-page CV (174 blocks, 878 KB of `RR1`, a certificate about 4.4× larger)
we did **not** measure the Lean path end to end. Our estimate is 30–60 s and 2–5
GB. Treat that as an extrapolation, not a result.

Lean's cost is per document. Every export pays it. The one-time cost of the
proof itself — building the general soundness library from a clean tree
(`lake build`, 10 jobs, including `check_sound`) — was **78.6–159.0 s wall**
across two runs on the same host at load average 23–38, with about **0.7 GB**
peak RSS. That is the analogue of Rattle's 10,337 s proof run; the 6.7–7.0 s
above is what is paid per document.

## Implementation 2: Rattle

[Rattle](https://github.com/mjgil-rattle) is a language-plus-prover aimed at
this shape of problem: write ordinary total functions, attach contracts, prove
the contracts once, and link a native executable.

The relevant structure is:

- `lib/specs/Lib.antt` holds the specification predicates;
- `lib/src/lib.rt` implements the checker with contracts of the form
  `ensures { result ≡ specs.<predicate> … }`, so it cannot panic or diverge;
- `bin/src/main.rt` parses `RR1` and prints the verdict.

`cargo rattle prove` discharges every contract once and produces
`resume_rattle_check`. After that, *any* document is decided by running that
binary. The exported bundle binds the checker, the exact `RR1` bytes, the PDF
and fonts with SHA-256 digests, and `verify` replays all of it.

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

About 65 % of that is a single library theorem. We guess native x86-64 would
land at roughly 1–1.5 h, but that is a guess; we have not run it natively.
Peak memory of the proof run was not recorded.

### The per-document check

The checker is a linear pass over a flat integer file, and the numbers show it:

| Input | `RR1` size | wall (under x86-64 emulation) | peak RSS |
| --- | ---: | ---: | ---: |
| one-page résumé (private fixture) | 192 KB | 138–227 ms | ~33 MB |
| 7-page CV (private fixture) | 878 KB | 187–260 ms | ~33 MB |

The 4.6× larger input costs almost nothing extra: process start and emulation
dominate, and the host was at load average ~24 when this was recorded. Natively
we estimate **5–20 ms and 2–5 MB RSS** for the résumé and **10–30 ms** for the
CV. Those are estimates, not measurements.

## Implementation 3: Z3

We wrote the Z3 version last (`z3/ResumeVerify.py` in the private
generator repository). It mirrors the Lean model with Z3 algebraic datatypes
and SMT sequences, mirrors the same `Geometry`, `Coverage` and `Policy`
predicates, and proves two universal statements by showing their negations
are unsatisfiable:

- `check_sound`: `∀ d, check d → ValidLayout d`
- `check_margin_lower_bound`: accepted documents keep at least the
  0.5-inch margins

It also reproduces the closed regression checks from the Lean test file (empty
input rejected, overhang rejected, repeated cluster accepted, broken cluster
rejected, page-group splits, profile margin bounds).

Before writing it, our own estimate was pessimistic. The products like
`b.left * r.size` make the encoding nonlinear integer arithmetic with
quantifiers over lists, so we predicted timeouts and gigabytes. **That
prediction was wrong.** The agent that wrote the encoding got both universal
theorems and all 11 regression checks proved in about two seconds on its first
run. We re-ran the full script (`--tests`, 13 proofs in total):

| run | wall | result |
| --- | ---: | --- |
| 1 | 7.79 s | 13 proved |
| 2 | 6.73 s | 13 proved |
| 3 | 8.00 s | 13 proved |

That wall time includes Python startup and importing `libz3`, and was measured
at host load average ~50, so the solver itself is a fraction of it. CPU time
across those three runs was **0.47–0.58 s user+sys**. Peak RSS was about 50 MB
by `ru_maxrss`; that figure is only a rough guide for a process that loads
`libz3`.

Why it can be so cheap: the SMT encoding does not run the checker on a
document at all. It proves the *shape* of the implication once, and Z3's
sequence and datatype theories handle it without instantiating real documents.

What you pay for instead is trust. Z3 produces an answer, not a small kernel
certificate. The encoding is a hand-translation of the Lean model, and we have
only a test suite to argue the two agree. This is a separate trust base from
Lean and Rattle, and it neither replaces nor strengthens either export path.

## Putting the three side by side

| | Lean 4 | Rattle | Z3 |
| --- | --- | --- | --- |
| What is proved | `check → ValidLayout`, per-document certificate by kernel reduction | contracts on the compiled checker, once | `check_sound` over an SMT model, once |
| Cost to prove | **79–159 s** clean library build (10 jobs); ~0.7 GB peak | **10,337 s** emulated (est. 1–1.5 h native) | **~7–8 s** (13 proofs, loaded host) |
| Cost per document | **6.7–7.0 s, 11 s CPU, ~1.05 GB** (1 page) | **138–260 ms emulated, ~33 MB**; est. 5–30 ms native | **0.47–0.58 s CPU, ~52 MB** if the 13-proof script is rerun per export; still does not inspect the document |
| What runs in production | Lean kernel on each export | proved native binary | nothing; proof is offline |
| Evidence you ship | certificate + theorem | proved executable + SHA-256 + RR1 replay | script + Z3 binary |
| Trusted base | Lean kernel + axiom audit | Rattle compiler/checker, proof kit logic, x86-64 model | Z3 solver (no independent certificate) |

The honest summary of the table: **Rattle is the only column where the thing we
proved is the thing we run.** The Lean theorem is about a model; the certificate
is about a document. Z3 is about a model. In Rattle the contracts are about the
executable that decides every future export.

## The generation side: what else people use

The checker is only half the story. A reader's first question is reasonably
"why not just use Typst?"

| Stack | Representative projects | Fixed layout guarantee? | Notes |
| --- | --- | --- | --- |
| Typst | RenderCV, YAMLResume, brilliant-CV, modern-cv, imprecv | no | fast single binary, good typography, template ecosystem |
| LaTeX (XeTeX / LuaLaTeX) | Awesome-CV, sb2nov/resume, Deedy-Resume | no | mature, slowest of the group, large toolchain |
| Headless Chromium | JSON Resume Puppeteer tools, Dossier, magic-resume | no | easiest authoring (HTML/CSS), heaviest runtime |
| Custom PDF engine | Reactive Resume (Forme), OpenResume (React-PDF) | no | in-browser, good UX, no layout proof |
| `rattle-resume` | this repository | **yes**, proved checker over `RR1` | fewer features, no templates yet |

Rough published-style figures we collected for those families (not measured by
us, treat as order of magnitude): Typst about 0.1–0.2 s and tens of MB, LaTeX
about 1–5 s, headless Chromium about 0.25–1 s and around 500 MB with the
browser. Our own measurements on the same noisy host are below.

### What we measured ourselves

We ran Typst, Tectonic (an XeTeX-based LaTeX engine), Chromium and our generator
on the same dummy documents (`examples/resume.json` and `examples/cv.json`,
converted to plain Typst, LaTeX and HTML layouts) at host load average 21–37:

| Step | Input | Result |
| --- | --- | --- |
| `rattle-resume export-rattle` (shaping, layout, `RR1`), 7 runs | 1-page résumé, 125 KB `RR1` | **175 ms min, 425 ms median**, ~11 MB peak RSS |
| `rattle-resume export-rattle`, 7 runs | 2-page CV, 290 KB `RR1` | **62 ms min, 374 ms median**, ~11 MB peak RSS |
| Typst 0.15.1 (musl binary), 7 runs | 1-page résumé `.typ` | **277 ms min, 399 ms median**, ~21 MB peak RSS |
| Typst 0.15.1 (musl binary), 7 runs | 2-page CV `.typ` | **198 ms min, 439 ms median**, ~23 MB peak RSS |
| Tectonic 0.17.0 (XeTeX LaTeX), warm bundle cache, 5 runs | 1-page résumé `.tex` | **4.5 s min, 7.4 s median**, ~178 MB peak RSS |
| Tectonic 0.17.0, warm bundle cache, 5 runs | 2-page CV `.tex` | **3.2 s min, 5.4 s median**, ~178 MB peak RSS |
| headless Chromium to PDF, fresh profile, cold, 3 runs | 1-page résumé HTML | **7.3–9.7 s**, ~210 MB main-process RSS |
| headless Chromium to PDF, fresh profile, cold, 3 runs | 2-page CV HTML | **9.0–12.6 s**, ~208 MB main-process RSS |

Read this table carefully. Every number is inflated by a loaded host; the
spread is wide because the load average moved during the runs. Chromium's
7–13 s is a **cold start**, not a representative warm cost, and the published
~0.25–1 s warm figure is the more useful one; its RSS excludes helper
processes. Tectonic's first run on an empty cache took 54 s and downloaded
about 38 MB of packages; the table excludes that one-time bundle download. The
`export-rattle` numbers cover layout, not PDF serialization or the proved check.
We are not claiming that Rattle's generator beats Typst: Typst's measured
0.20–0.75 s is in the same range as our generator on this host.

What we can say is the shape of the comparison:

- Typst, LaTeX and Chromium give you a PDF, quickly, and no statement about it.
- `rattle-resume` gives you a PDF plus a bundle whose layout evidence a proved
  executable accepted, and `verify` replays it byte for byte.
- The proof is real, but it is about layout policy only.

## What the proof does not say

This part matters, and it is the part most likely to be overstated in
a headline.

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
   and a process launch afterwards. If your input varies and your volume is
   not trivial, prove the program, not the data.
2. **Check your intuition before predicting.** We estimated Z3 at "seconds to
   hours, GBs of RAM" on nonlinear-arithmetic grounds and were wrong by orders
   of magnitude. The measurement took less time than the estimate.
3. **Lean cost hides in compilation.** A one-keyword `noncomputable` change
   saved about 1.4 s of CPU and 0.2–0.3 GB per export, with identical kernel
   behavior.
4. **Emulation wrecks small timings.** Our Rattle per-document figures are mostly
   qemu startup. The 4.6× larger input costing almost the same is the tell.
5. **"Verified" has a perimeter.** The useful question is not "is it proved?" but
   "what exactly is the theorem about, and what executes in production?"

## Measurement caveats

- Host: 4 vCPU aarch64 Linux, 24 GB RAM, load average between 24 and 66 during
  runs. The machine was running unrelated automation, so every wall-clock
  number here is an upper bound.
- Lean per-document numbers are from `docs/tdd.md` in the private generator
  repository, measured on the same machine on a private fixture. The Lean
  library-build time (79–159 s) was re-measured there from a clean `lake build`
  on the same host at load average 23–38. Rattle per-document numbers
  come from the same private fixtures. Neither can be re-run from this
  repository, which ships dummy data.
- Rattle's checker is an x86-64 executable; every timing here is under qemu or
  docker emulation. Native figures are labelled as estimates throughout.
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
- Host load average over the full set of runs was 21–66.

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
