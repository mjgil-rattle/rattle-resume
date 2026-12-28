#!/bin/sh
# Same-host CI benchmark for the Lean 4 and Z3 formalizations.
# Runs only on the dedicated bench-lean-z3 branch (or when run explicitly).
set -eu

ROOT=$(cd "$(dirname "$0")/.." && pwd)
cd "$ROOT"

if [ ! -x /usr/bin/time ]; then
  sudo apt-get update
  sudo apt-get install -y time
fi

if [ ! -x "$HOME/.elan/bin/elan" ]; then
  echo "Installing elan/Lean"
  curl -sSf https://raw.githubusercontent.com/leanprover/elan/master/elan-init.sh \
    | sh -s -- -y --default-toolchain none
fi
PATH="$HOME/.elan/bin:$PATH"
export PATH
elan toolchain install leanprover/lean4:v4.29.1
lean +leanprover/lean4:v4.29.1 --version
lake +leanprover/lean4:v4.29.1 --version

echo "Setting up Z3 Python environment"
rm -rf .venv-z3
python3 -m venv .venv-z3
.venv-z3/bin/python -m pip install --upgrade pip >/dev/null
.venv-z3/bin/python -m pip install -r z3/requirements.txt

{
  date -u
  uname -a
  echo "nproc=$(nproc)"
  lscpu | grep -E 'Model name|^CPU\(s\)|Thread|Core|Socket' || true
  free -m || true
  python3 --version
  .venv-z3/bin/python -c 'import z3; print("z3-solver", z3.get_version_string())'
  lean +leanprover/lean4:v4.29.1 --version
  rustc --version
  cargo --version
} > /tmp/runner-info.txt
cat /tmp/runner-info.txt

echo "== Lean clean library build x2 =="
for i in 1 2; do
  rm -rf lean/.lake
  /usr/bin/time -v -o "/tmp/bench-lean-build-$i.time" \
    lake +leanprover/lean4:v4.29.1 -d lean build
done
cat /tmp/bench-lean-build-1.time /tmp/bench-lean-build-2.time

echo "== Lean one-page certificate check x3 =="
cd "$ROOT/lean"
for i in 1 2 3; do
  LEAN_PATH="$PWD/.lake/build/lib/lean" /usr/bin/time -v \
    -o "/tmp/bench-lean-cert-$i.time" \
    lean +leanprover/lean4:v4.29.1 --root="$ROOT/bench" \
    "$ROOT/bench/Certificate.lean"
done
cd "$ROOT"

echo "== Z3 general proofs x3 =="
for i in 1 2 3; do
  /usr/bin/time -v -o "/tmp/bench-z3-general-$i.time" \
    .venv-z3/bin/python z3/ResumeVerify.py
done

echo "== Z3 --tests (13 proofs) x3 =="
for i in 1 2 3; do
  /usr/bin/time -v -o "/tmp/bench-z3-tests-$i.time" \
    .venv-z3/bin/python z3/ResumeVerify.py --tests
done

echo "== Benchmark summary =="
python3 scripts/bench_summary.py
