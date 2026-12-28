#!/bin/sh
set -eu

cd "$(dirname "$0")/.."
BIN=./target/release/rattle-resume
CHECKER=${RATTLE_CHECKER:-prebuilt/resume_rattle_check-linux-x86_64}

if [ ! -x "$BIN" ]; then
  cargo build --release --locked
fi

if [ ! -x "$CHECKER" ]; then
  echo "checker not executable: $CHECKER" >&2
  exit 1
fi

WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT

for name in resume cv; do
  echo "== $name =="
  "$BIN" export-rattle \
    --input "examples/$name.json" \
    --out "$WORK/$name.rr1"
  "$BIN" check \
    --input "$WORK/$name.rr1" \
    --rattle-checker "$CHECKER"
  "$BIN" export \
    --input "examples/$name.json" \
    --out "$WORK/$name-bundle" \
    --rattle-checker "$CHECKER"
  "$BIN" verify "$WORK/$name-bundle" \
    --rattle-checker "$CHECKER"
  echo "verified bundle: $WORK/$name-bundle"
  ls "$WORK/$name-bundle"
done

# On GitHub Actions (CI=true), also run the same-host Rattle-vs-Typst
# apples-to-apples benchmark. Keep local demo runs lightweight unless asked.
if [ "${CI:-}" = "true" ] || [ "${RATTLE_CI_BENCH:-0}" = "1" ]; then
  if ! command -v typst >/dev/null 2>&1; then
    echo "Installing Typst 0.15.1 for the CI benchmark"
    curl -fsSL https://github.com/typst/typst/releases/download/v0.15.1/typst-x86_64-unknown-linux-musl.tar.xz \
      -o "$WORK/typst.tar.xz"
    python3 - "$WORK" <<'PY'
import io
import lzma
import pathlib
import sys
import tarfile

dest = pathlib.Path(sys.argv[1])
data = lzma.open(dest / "typst.tar.xz").read()
with tarfile.open(fileobj=io.BytesIO(data)) as archive:
    archive.extractall(dest)
PY
    PATH="$WORK/typst-x86_64-unknown-linux-musl:$PATH"
    export PATH
  fi
  typst --version
  python3 scripts/bench_ci.py
fi

# Standard GitHub-runner timings for the Lean 4 and Z3 formalizations.
# Kept on the dedicated benchmark branch (or requested explicitly) so the
# normal CI run stays fast.
if [ "${GITHUB_REF_NAME:-}" = "bench-lean-z3" ] || [ "${RATTLE_LEAN_Z3_BENCH:-0}" = "1" ]; then
  sh scripts/bench_lean_z3.sh
fi
