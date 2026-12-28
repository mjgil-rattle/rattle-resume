# prebuilt/

`resume_rattle_check-linux-x86_64` is the proved checker built from `lib/`,
`bin/`, and `Rattle.json` with the Rattle `v0.1.0-preview.2` x86-64 Linux proof
kit. The proof record and source hashes are in `docs/proof-verdict/` and
`docs/VERIFICATION.md`.

SHA-256: `a0a71e2200c9d7a5ab902d5bfcc5c052114e6ca9692dbba11a2ae88e63b511c9`

Rebuild with `cargo rattle prove` once the Rattle preview kit is on `PATH`. On
arm64 Linux install `qemu-user` and run through `qemu-x86_64`, or use
`scripts/run-checker.sh`.
