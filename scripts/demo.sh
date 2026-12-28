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
