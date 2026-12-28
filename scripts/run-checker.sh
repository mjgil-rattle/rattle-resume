#!/bin/sh
# Run the proved checker on an RR1 file using a native binary, qemu-x86_64,
# or Docker when the host architecture differs from the checker.
set -eu

if [ $# -lt 2 ]; then
  echo "usage: $0 CHECKER RR1" >&2
  exit 2
fi
CHECKER=$1
RR1=$2
HOST=$(uname -m 2>/dev/null || echo unknown)
MAGIC=$(dd if="$CHECKER" bs=1 count=20 2>/dev/null | od -An -tx1 | tr -d ' \n')

case "$HOST:$MAGIC" in
  x86_64:*7f454c460201*3e00*)
    exec "$CHECKER" "$RR1"
    ;;
  *:*7f454c460201*3e00*)
    if command -v qemu-x86_64 >/dev/null 2>&1; then
      exec qemu-x86_64 "$CHECKER" "$RR1"
    fi
    if command -v docker >/dev/null 2>&1; then
      exec docker run --rm --platform linux/amd64 \
        -v "$CHECKER:/checker:ro" -v "$RR1:/layout.rr1:ro" \
        python:3.12-slim /checker /layout.rr1
    fi
    echo "x86-64 checker requires qemu-x86_64 or docker on $HOST" >&2
    exit 1
    ;;
  *)
    exec "$CHECKER" "$RR1"
    ;;
esac
