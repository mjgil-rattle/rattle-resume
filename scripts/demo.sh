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

# Native CI builds the Rattle PDF emitter from the pinned preview kit so the
# same job exercises PDF emission, verify replay, and native timing.
if [ -z "${RATTLE_PDF_EMITTER:-}" ] && [ "${CI:-}" = "true" ] && [ "$(uname -s)" = "Linux" ]; then
  KITROOT="${RUNNER_TEMP:-/tmp}/rattle-kit-preview.2"
  mkdir -p "$KITROOT/unpack"
  echo "== fetching Rattle preview.2 kit and building resume_pdf_emit =="
  curl -fsSL https://github.com/rattle-foundation/rattle/releases/download/v0.1.0-preview.2/rattle-x86_64-linux.tar.xz \
    -o "$KITROOT/rattle-x86_64-linux.tar.xz"
  tar -xJf "$KITROOT/rattle-x86_64-linux.tar.xz" -C "$KITROOT/unpack"
  KIT=$(find "$KITROOT/unpack" -maxdepth 2 -name cargo-rattle -printf '%h\n' | head -n 1)
  if [ -z "$KIT" ]; then
    echo "cannot find cargo-rattle in extracted kit" >&2
    exit 1
  fi
  python3 "$KIT/cargo-rattle" build --release --bin resume_pdf_emit --compiler "$KIT"
  RATTLE_PDF_EMITTER=target/release/resume_pdf_emit
  export RATTLE_PDF_EMITTER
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
