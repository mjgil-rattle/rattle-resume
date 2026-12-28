#!/bin/sh
# Run the full Rattle proof natively on an x86-64 Linux host with the
# v0.1.0-preview.2 proof kit, recording the step log and total wall time.
set -eu

if [ ! -x /usr/bin/time ]; then
  sudo apt-get update
  sudo apt-get install -y time
fi

ROOT=$(cd "$(dirname "$0")/.." && pwd)
cd "$ROOT"

WORK=/tmp/rattle-proof-release
rm -rf "$WORK"
mkdir -p "$WORK"
curl -fsSL \
  https://github.com/rattle-foundation/rattle/releases/download/v0.1.0-preview.2/SHA256SUMS \
  -o "$WORK/SHA256SUMS"
curl -fsSL \
  https://github.com/rattle-foundation/rattle/releases/download/v0.1.0-preview.2/rattle-x86_64-linux.tar.xz \
  -o "$WORK/rattle-x86_64-linux.tar.xz"
(cd "$WORK" && grep 'rattle-x86_64-linux.tar.xz' SHA256SUMS | sha256sum -c -)
tar -xJf "$WORK/rattle-x86_64-linux.tar.xz" -C "$WORK"
RATTLE_DIR=$(dirname "$(find "$WORK" -maxdepth 3 -type f -name cargo-rattle | head -1)")
echo "Rattle kit directory: $RATTLE_DIR"
PATH="$RATTLE_DIR:$PATH"
export PATH

echo "== Rattle proof on $(uname -a) =="
{
  date -u
  "$RATTLE_DIR/cargo-rattle" --help >/dev/null 2>&1 || true
  ls -la "$RATTLE_DIR" | head -20
  nproc
  free -m || true
} || true

set +e
/usr/bin/time -v -o /tmp/bench-proof.time \
  cargo-rattle prove --message-format json \
  > /tmp/bench-proof.jsonl 2> /tmp/bench-proof.log
RC=$?
set -e

echo "proof exit status: $RC"
echo "== proof timing =="
cat /tmp/bench-proof.time || true
echo "== proof log =="
cat /tmp/bench-proof.log || true
echo "== proof goals tail =="
tail -3 /tmp/bench-proof.jsonl || true
echo "== produced binary =="
if [ -x target/prove/bin/resume_rattle_check ]; then
  sha256sum target/prove/bin/resume_rattle_check
  sha256sum prebuilt/resume_rattle_check-linux-x86_64
else
  echo "no target/prove/bin/resume_rattle_check produced"
fi
exit "$RC"
