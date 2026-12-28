#!/bin/sh
# Full GitHub Actions benchmark run: Rattle, Typst, Tectonic, Chromium,
# Lean 4, and Z3. Runs from scripts/demo.sh on the bench-full branch.
set -eu

ROOT=$(cd "$(dirname "$0")/.." && pwd)
cd "$ROOT"

if [ ! -x /usr/bin/time ]; then
  sudo apt-get update
  sudo apt-get install -y time
fi

mkdir -p .bench-tools/bin

if [ ! -x .bench-tools/bin/typst ]; then
  echo "== Installing Typst 0.15.1 =="
  curl -fsSL https://github.com/typst/typst/releases/download/v0.15.1/typst-x86_64-unknown-linux-musl.tar.xz \
    -o /tmp/bench-typst.tar.xz
  rm -rf /tmp/bench-typst-extract
  python3 - <<'PY'
import io
import lzma
import tarfile

data = lzma.open('/tmp/bench-typst.tar.xz').read()
with tarfile.open(fileobj=io.BytesIO(data)) as archive:
    archive.extractall('/tmp/bench-typst-extract')
PY
  cp /tmp/bench-typst-extract/typst-x86_64-unknown-linux-musl/typst .bench-tools/bin/typst
  chmod +x .bench-tools/bin/typst
fi

if [ ! -x .bench-tools/bin/tectonic ]; then
  echo "== Installing Tectonic 0.17.0 =="
  curl -fsSL "https://github.com/tectonic-typesetting/tectonic/releases/download/tectonic%400.17.0/tectonic-0.17.0-x86_64-unknown-linux-musl.tar.gz" \
    -o /tmp/bench-tectonic.tar.gz
  rm -rf /tmp/bench-tectonic-extract
  mkdir -p /tmp/bench-tectonic-extract
  tar -xzf /tmp/bench-tectonic.tar.gz -C /tmp/bench-tectonic-extract
  TECTONIC=$(find /tmp/bench-tectonic-extract -type f -name tectonic | head -1)
  cp "$TECTONIC" .bench-tools/bin/tectonic
  chmod +x .bench-tools/bin/tectonic
fi

if [ ! -x "$HOME/.elan/bin/elan" ]; then
  echo "== Installing elan/Lean =="
  curl -sSf https://raw.githubusercontent.com/leanprover/elan/master/elan-init.sh \
    | sh -s -- -y --default-toolchain none
fi
PATH="$HOME/.elan/bin:$PATH"
export PATH
elan toolchain install leanprover/lean4:v4.29.1

if [ ! -x .venv-z3/bin/python ]; then
  echo "== Installing Z3 Python environment =="
  python3 -m venv .venv-z3
  .venv-z3/bin/python -m pip install --upgrade pip >/dev/null
  .venv-z3/bin/python -m pip install -r z3/requirements.txt
fi

PATH="$ROOT/.bench-tools/bin:$PATH"
export PATH

if [ "${RATTLE_SKIP_PROOF:-0}" = "1" ]; then
  echo "Skipping proof on bench-full; see the bench-proof branch."
fi

echo "== Full benchmark: Rattle / Typst / Tectonic / Chromium =="
python3 scripts/bench_full_rattle.py | tee /tmp/bench-full-rattle.log

echo "== Full benchmark: Lean 4 / Z3 =="
python3 scripts/bench_full_lean_z3.py | tee /tmp/bench-full-lean-z3.log

echo "== Full benchmark: native x86-64 Rattle proof =="
sh scripts/bench_proof.sh | tee /tmp/bench-full-proof.log
