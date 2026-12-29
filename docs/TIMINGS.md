# Timings

Measured on **native x86-64** Linux (Modal sandbox, x86_64, Rust 1.94.1,
Poppler installed) at commit `6b1f86c` — **no qemu** for build, tests, or
checker execution. Host reported 18 logical CPUs; wall/CPU timings show about
10 cores of parallel Rust compilation.

## Compilation and tests

| Step | Wall | CPU (user + sys) | Peak RSS | Result |
| --- | ---: | ---: | ---: | --- |
| Clean `cargo build --release --locked` | **31.486 s** | 317.94 + 42.82 s | 1,190 MB (rustc) | ok |
| `cargo test --release --locked` | **6.932 s** | 26.57 + 23.47 s | 623 MB | ok |

The release test run executes the full suite (101 tests: 27 layout, 19 model,
12 fonts/shaping, 11 PDF, 13 proof, 19 CLI) with Poppler and the native x86-64
prebuilt checker. No tests were skipped.

## Native checker (prebuilt x86-64 binary, no qemu)

20 sequential invocations per input:

| Input | Min | Median | Max | Peak RSS (`time -v`) |
| --- | ---: | ---: | ---: | ---: |
| `examples/resume.json` RR1 (1 page, 125 KB) | 2.2 ms | **3.9 ms** | 5.9 ms | 4.5 MB |
| `examples/cv.json` RR1 (2 pages, 290 KB) | 4.6 ms | **6.4 ms** | 12.2 ms | 5.0 MB |

Single `/usr/bin/time -v` runs measured 0.013 s (resume) and 0.011 s (cv)
wall including process launch overhead and GNU time's own overhead.

## Generator and CLI (native x86-64)

| Command | Wall | CPU | Peak RSS |
| --- | ---: | ---: | ---: |
| `export-rattle` resume (1 page) | 0.054 s | 0.03 + 0.02 s | 11.5 MB |
| `export-rattle` cv (2 pages) | 0.085 s | 0.05 + 0.02 s | 13.4 MB |
| `export-rattle` cv loop, median of 10 | 73.3 ms | ~70 ms | — |
| `check` resume, median of 10 | 10.2 ms | ~10 ms | — |
| `check` cv, median of 10 | 12.5 ms | ~10 ms | — |
| `export` full bundle resume | 0.334 s | 0.21 + 0.11 s | 33.7 MB |
| `verify` full bundle resume | 0.312 s | 0.18 + 0.12 s | 33.7 MB |
| `export` full bundle cv | 0.441 s | 0.28 + 0.15 s | 41.5 MB |
| `verify` full bundle cv | 0.321 s | 0.19 + 0.12 s | 39.0 MB |

Bundle commands include RR1 encoding, the proved checker, Poppler PDF audit,
artifact digests, and deterministic PDF replay.

## Comparison with earlier emulated measurements

Earlier aarch64-host measurements ran the x86-64 checker through
`qemu-x86_64`/Docker user-mode emulation: 138–227 ms for the one-page RR1 and
187–260 ms for the multi-page CV, with ~33 MB RSS. Native x86-64 execution is
roughly **35–60× faster** (2–6 ms vs 140–260 ms) and the checker process itself
needs **~5 MB** rather than ~33 MB (the emulator dominates that RSS).

## GitHub Actions CI (native x86-64, no qemu)

Run `52346354781` (commit `c424819`, `ubuntu-latest`) and the earlier run
`52345835808` (commit `06dd7ab`), deltas between step-log timestamps around
`scripts/demo.sh`:

| Step | Run 52346354781 résumé / CV | Run 52345835808 résumé / CV |
| --- | ---: | ---: |
| `export-rattle` | 24.1 / 40.8 ms | 16.1 / 26.9 ms |
| `check` | 2.9 / 4.2 ms | 2.4 / 3.5 ms |
| `export` bundle | 89.5 / 132.6 ms | 73.1 / 99.7 ms |
| `verify` bundle | 73.5 / 114.1 ms | 61.2 / 88.0 ms |

Build/test: cold release build 1m52s / 1m16s; test harness rebuild 5.55 s /
3.77 s; 101 tests passed in about 1.6 s / 1.2 s.

## Same-host CI benchmark: Rattle vs Typst

The latest full benchmark is GitHub Actions run `52445576107` (branch
`bench-full`, commit `1cadecc`, `ubuntu-latest`, 4 vCPU, native x86-64,
Rust 1.94.1, Typst 0.15.1), 15 subprocess runs per command. Medians in
milliseconds; peak RSS from one instrumented run per command. `export-pdf` uses
the fast Krilla-only encoder (batched glyph runs with Krilla content-stream
compression and no lopdf compaction pass), and the second speed pass
(`bf61ce8`) caches HarfRust shape plans, moves pinned font digests to build
time, streams direct `plan.json` serialization, and overlaps the proved checker
and Poppler audit with export work.

| Stage | Rattle 1-page | Typst 1-page | Rattle 2-page | Typst 2-page |
| --- | ---: | ---: | ---: | ---: |
| Layout + `RR1` only (`export-rattle`) | **4.4** | — | **6.9** | — |
| Layout + Krilla → PDF (`export-pdf`) | **7.6** | **47.2** | **11.0** | **58.6** |
| Full proof bundle (`export`) | **20.2** | — | **26.2** | — |
| Peak RSS, PDF stage | 9.7 MB | 27.5 MB | 10.9 MB | 28.9 MB |
| Output PDF size | 51,985 B | 50,559 B | 73,032 B | 69,043 B |

The previous full run `52401747917` (commit `818f985`, first fast-encoder pass)
measured 10.6 / 15.4 ms for `export-rattle`, 14.1 / 19.8 ms for `export-pdf`,
28.8 / 39.8 ms for the full bundle and 41.1 / 49.1 ms for Typst, with the same
Rattle PDF sizes. The earlier run `52362615557` (commit `1698b9d`, before the
fast encoder) measured 20.4 / 33.7 ms for `export-rattle`, 45.6 / 80.8 ms for
`export-pdf`, 86.3 / 125.8 ms for the full bundle and 40.7 / 48.0 ms for Typst,
with Rattle PDFs of 38,092 / 48,138 B.

Both sides render the same page counts (1 and 2). Typst has no layout-only
mode, so the apples-to-apples row is layout + PDF. Rattle's `export-pdf` omits
the proved checker, Poppler audit and manifest; the full bundle includes them.
Typst uses a plain translation of the same content and bundled Linux Libertine
O fonts, not a pixel-identical layout. The aarch64 host table above is
cross-host context only and should not be ratioed against these numbers.

The same full-benchmark run also measured the native checker at **1.3 ms /
2.5 ms** (20-run medians; CLI `check` 2.35 / 3.57 ms), the native x86-64 proof
(`cargo-rattle prove` with the preview.2 proof kit) at **30.90 s wall (11 steps,
28.7 s prover)**, 87.06 s user + 6.35 s sys, 1,180 MB peak RSS, exit 0. Clean
`cargo build --release --locked` took 112.0 s wall (421.9 s CPU, 793 MB) and
`cargo test --release --locked` 8.31 s wall (29.85 s CPU) with 101 tests
passing.

## Reproduce

`scripts/bench.py` runs the native local timings for a built checkout (with
Poppler and a runnable x86-64 checker). The x86-64 numbers above were produced
in an x86_64 Modal sandbox with a clean clone at commit `6b1f86c`.

`scripts/bench_ci.py` runs the same-host Rattle-vs-Typst stage benchmark; CI
invokes it through `scripts/demo.sh` on every push, downloading Typst 0.15.1
into the runner's temporary directory. The `bench-full` branch runs the full
`scripts/run_bench_full.sh` suite (build/test, checker, Typst, Tectonic,
Chromium, Lean 4, Z3 and the native Rattle proof) in the same workflow.

GitHub Actions runs `scripts/demo.sh` on every push and pull request via
`.github/workflows/ci.yml` (compiled from `ci/github-actions.yml`).
