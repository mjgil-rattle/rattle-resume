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

## Reproduce

`scripts/bench.py` runs the native local timings for a built checkout (with
Poppler and a runnable x86-64 checker). The x86-64 numbers above were produced
in an x86_64 Modal sandbox with a clean clone at commit `6b1f86c`.

GitHub Actions runs these steps on every push and pull request via
`.github/workflows/ci.yml` (compiled from `ci/github-actions.yml`).
