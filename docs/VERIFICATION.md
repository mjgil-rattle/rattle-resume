# Verification record

## Rattle proof

The whole-program proof of the checker passed on 2026-12-28 with zero open
goals and zero errors. The run used the Rattle `v0.1.0-preview.2` x86-64 Linux
proof kit under emulation on a 4-vCPU aarch64 host, with 11 proof steps and a
total wall time of **10,337.0 s**:

| Step | Elapsed |
| --- | ---: |
| interface of `resume_rattle` | 8.8 s |
| theorem of the tests of `resume_rattle` | 20.8 s |
| contracts of `resume_rattle` | 572.5 s |
| theorem of `resume_rattle` | 6,746.6 s |
| typing of `resume_rattle` | 158.2 s |
| interface/bodies/tests of `resume_rattle_check` | 5.8 + 7.5 + 13.5 s |
| theorem of `resume_rattle_check` | 1,199.4 s |
| bodies of `resume_rattle` | 15.9 s |
| verdict of `resume_rattle_check` (whole program) | 1,584.9 s |

Artifacts are stored in `docs/proof-verdict/`:

- `prove.log` — the prover log with the local proof-kit path redacted;
- `goals.jsonl` — `{"verdict":"proved","goals":0,"errors":0, ...}`;
- `record.json` — proof record, including source file hashes for all
  six Rattle source/spec/proof files;
- `checker.sha256` — checksum of the built executable.

The prebuilt executable is
`prebuilt/resume_rattle_check-linux-x86_64`, SHA-256
`a0a71e2200c9d7a5ab902d5bfcc5c052114e6ca9692dbba11a2ae88e63b511c9`.

The proof note from the compiler still applies: this rests on the compiler's
own checker, which is not itself verified, and on the proof kit's logic and
standard library proofs. It says the code meets its contracts in `lib/specs/`,
and nothing about whether those contracts say enough.

## Local verification

On this snapshot, the Rust workspace was built with Rust 1.94.1 and tested with
`cargo test --release --locked`. End-to-end export and verification of
`examples/resume.json` and `examples/cv.json` were run with the prebuilt
x86-64 checker under `qemu-user` inside an arm64 container with Poppler
installed, exercising:

- RR1 export and deterministic re-encoding;
- proved checker acceptance;
- manifest artifact digest verification;
- byte-identical PDF replay;
- In-process searchable text/reading-order audit (Poppler `-raw` parity),
  embedded fonts with Unicode maps, links, page count, and cluster-origin
  audit; optional independent Poppler checks for page count, tagged structure,
  fonts, and extracted text.

Tests that compare against Poppler print a skip notice when its tools are
absent; they run fully when `pdfinfo`, `pdftotext`, and `pdffonts` are
available. Export and verify themselves do not require Poppler.
