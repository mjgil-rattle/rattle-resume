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

# The Rattle PDF emitter is opt-in only. The default and CI hot path uses the
# Krilla emitter; set RATTLE_PDF_EMITTER explicitly (after building the emitter)
# to exercise the Rattle emitter and its dedicated benchmark.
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
  if [ -n "${RATTLE_PDF_EMITTER:-}" ]; then
    "$BIN" export \
      --input "examples/$name.json" \
      --out "$WORK/$name-bundle" \
      --rattle-checker "$CHECKER" \
      --rattle-pdf-emitter "$RATTLE_PDF_EMITTER"
    "$BIN" verify "$WORK/$name-bundle" \
      --rattle-checker "$CHECKER" \
      --rattle-pdf-emitter "$RATTLE_PDF_EMITTER"
  else
    "$BIN" export \
      --input "examples/$name.json" \
      --out "$WORK/$name-bundle" \
      --rattle-checker "$CHECKER"
    "$BIN" verify "$WORK/$name-bundle" \
      --rattle-checker "$CHECKER"
  fi
  echo "verified bundle: $WORK/$name-bundle"
  ls "$WORK/$name-bundle"
done

if [ -n "${RATTLE_PDF_EMITTER:-}" ]; then
  echo "== Rattle PDF emitter native benchmark =="
  python3 scripts/bench_rattle_pdf.py \
    --emitter "$RATTLE_PDF_EMITTER" \
    --bundle "resume=$WORK/resume-bundle" \
    --bundle "cv=$WORK/cv-bundle" \
    --cli "$BIN" --checker "$CHECKER"
fi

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

# Temporary same-runner A/B benchmark for the ab-bench branch.
if [ "${GITHUB_REF_NAME:-}" = "ab-bench" ]; then
  echo "== same-runner branch A/B benchmark =="
  python3 scripts/ab_bench.py
fi

# Temporary same-runner Rattle emitter benchmark for the perf-opt branch.
if [ "${GITHUB_REF_NAME:-}" = "perf-opt" ]; then
  echo "== same-runner Rattle PDF emitter A/B benchmark =="
  python3 scripts/bench_rattle_emitter_ci.py
fi
