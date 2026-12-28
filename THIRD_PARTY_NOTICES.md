# Third-party notices

## Fonts

`assets/fonts/regular.otf`, `bold.otf`, and `italic.otf` are static Linux
Libertine O faces. Their upstream license and packaging notice is reproduced
in `assets/fonts/LICENSE.txt` (GPL-2+ with font exception and OFL-1.1). The
`assets/fonts/manifest.json` records the original filenames and SHA-256 hashes.

## Rust crates

The Rust workspace depends on crates pinned in `Cargo.lock`. Each dependency
retains its own license; run `cargo metadata` or inspect the crate sources for
the exact terms. Direct dependencies include `anyhow`, `serde`, `serde_json`,
`sha2`, `harfrust`, `ttf-parser`, `krilla`, and `lopdf`.

## Rattle

The Rattle language, compiler, and proof kit are separate projects. The
prebuilt checker in `prebuilt/` was produced with the Rattle `v0.1.0-preview.2`
proof kit; its proof record and checksums are in `docs/proof-verdict/`.
