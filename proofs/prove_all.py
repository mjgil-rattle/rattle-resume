#!/usr/bin/env python3
"""Prove every obligation in proofs/obligations/ and verify the certificates.

For each `proofs/obligations/<name>.json` this calls the z3-proof-engine's
`prove_obligation`, records the result (verdict, goal_status, strategy, unsat
core, minimized core) into `proofs/certificates/<name>.json`, then re-checks
the certificate with `verify_certificate` against the exact SMT-LIB2 script
that was proved (a different Z3 strategy + unsat-core subset re-check).

The certificate carries the engine's `input_sha256` and the script itself; the
ledger `proofs/manifest.json` records the SHA-256 of each obligation file and
certificate so a change to either is detectable.

Run:  PYTHONPATH=/home/m/workspaces/z3-proof-engine/.z3lib \
        python3 proofs/prove_all.py
"""

import hashlib
import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent
OBLIGATIONS = ROOT / "obligations"
CERTIFICATES = ROOT / "certificates"
MANIFEST = ROOT / "manifest.json"

ENGINE = Path("/home/m/workspaces/z3-proof-engine")
sys.path.insert(0, str(ENGINE))

from z3proof.solver import prove_obligation  # noqa: E402
from z3proof.certificate import verify_certificate  # noqa: E402


def sha256_file(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main():
    CERTIFICATES.mkdir(parents=True, exist_ok=True)
    manifest = {"schema": 1, "obligations": {}}
    failures = []
    for path in sorted(OBLIGATIONS.glob("*.json")):
        name = path.stem
        obligation = json.loads(path.read_text())
        result = prove_obligation(
            obligation,
            timeout_ms=10000,
            want_model=False,
            want_core=True,
            minimize_core=True,
            want_proof=False,
        )
        script = result["script"]
        certificate = result["certificate"]
        check = verify_certificate(certificate, script, timeout_ms=5000)
        record = {
            "name": name,
            "obligation": f"proofs/obligations/{name}.json",
            "obligation_sha256": sha256_file(path),
            "verdict": result.get("verdict"),
            "goal_status": result.get("goal_status"),
            "proved": bool(result.get("proved")),
            "strategy": result.get("strategy"),
            "logic": result.get("logic"),
            "unsat_core": result.get("unsat_core"),
            "minimized_core": result.get("minimized_core"),
            "used_assumptions": result.get("used_assumptions"),
            "smt2_sha256": result.get("smt2_sha256"),
            "certificate": certificate,
            "verify": check,
            "verify_valid": bool(check.get("valid")),
            "script": script,
        }
        (CERTIFICATES / f"{name}.json").write_text(json.dumps(record, indent=2) + "\n")
        manifest["obligations"][name] = {
            "obligation_sha256": record["obligation_sha256"],
            "certificate_sha256": sha256_file(CERTIFICATES / f"{name}.json"),
            "verdict": record["verdict"],
            "goal_status": record["goal_status"],
            "proved": record["proved"],
            "verify_valid": record["verify_valid"],
        }
        ok = record["proved"] and record["verify_valid"]
        print(
            f"{name}: verdict={record['verdict']} goal={record['goal_status']} "
            f"core={record['unsat_core']} verify_valid={record['verify_valid']}"
        )
        if not ok:
            failures.append(name)
    MANIFEST.write_text(json.dumps(manifest, indent=2) + "\n")
    if failures:
        print(f"FAILED: {failures}")
        sys.exit(1)
    print(f"all {len(manifest['obligations'])} obligations proved and verified")


if __name__ == "__main__":
    main()
