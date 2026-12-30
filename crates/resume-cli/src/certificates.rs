//! Z3 proof certificates bundled with an export and re-checked by `verify`.
//!
//! The certificates are the ones produced by `proofs/prove_all.py` (the
//! reviewed `proofs/certificates/<name>.json` files, each carrying its SMT-LIB2
//! `script`). `export` copies them into `certificates/<name>.json` and records
//! their digests in the manifest; `verify` re-checks every certificate with
//! z3-proof-engine's `verify_certificate` (a different Z3 strategy plus the
//! unsat-core subset re-check) — a tampered certificate is rejected.

use anyhow::{bail, ensure, Context, Result};
use std::path::{Path, PathBuf};

/// The six predicate certificates, compiled into the binary so a bundle's
/// certificate bytes are pinned to the reviewed proof run.
pub const CERTIFICATES: &[(&str, &str)] = &[
    (
        "regionValid",
        include_str!("../../../proofs/certificates/regionValid.json"),
    ),
    (
        "regionLeafValid",
        include_str!("../../../proofs/certificates/regionLeafValid.json"),
    ),
    (
        "columnOrderValid",
        include_str!("../../../proofs/certificates/columnOrderValid.json"),
    ),
    (
        "flowValid",
        include_str!("../../../proofs/certificates/flowValid.json"),
    ),
    (
        "decorationContained",
        include_str!("../../../proofs/certificates/decorationContained.json"),
    ),
    (
        "coverage",
        include_str!("../../../proofs/certificates/coverage.json"),
    ),
];

/// Directory in the bundle holding the certificates.
pub const DIR: &str = "certificates";

/// Write every bundled certificate into `dir/certificates/` and return the
/// artifact names with their digests.
pub fn write_into(dir: &Path) -> Result<Vec<(String, String)>> {
    std::fs::create_dir_all(dir.join(DIR))?;
    let mut artifacts = Vec::with_capacity(CERTIFICATES.len());
    for (name, bytes) in CERTIFICATES {
        let relative = format!("{DIR}/{name}.json");
        std::fs::write(dir.join(&relative), bytes)?;
        artifacts.push((relative, resume_model::digest(bytes.as_bytes())));
    }
    Ok(artifacts)
}

/// The z3-proof-engine directory: `$Z3PROOF_ENGINE` or the recorded host
/// path. The engine is pure-Python z3 (`.z3lib`), so any host can run it.
fn engine_dir() -> PathBuf {
    std::env::var_os("Z3PROOF_ENGINE")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/home/m/workspaces/z3-proof-engine"))
}

/// Re-check one certificate record with z3-proof-engine's
/// `verify_certificate`: schema + input hash, a different Z3 strategy, and
/// the unsat-core subset.
fn verify_one(name: &str, record: &Path) -> Result<()> {
    let engine = engine_dir();
    ensure!(
        engine.join("z3proof").is_dir(),
        "z3-proof-engine not found at {} (set Z3PROOF_ENGINE)",
        engine.display()
    );
    let python = std::env::var_os("PYTHON").unwrap_or_else(|| "python3".into());
    let script = r#"
import json, sys
from z3proof.certificate import verify_certificate
with open(sys.argv[1], "r", encoding="utf-8") as fh:
    rec = json.load(fh)
res = verify_certificate(rec["certificate"], rec["script"], timeout_ms=5000)
print("valid" if res.get("valid") else "invalid")
"#;
    let output = std::process::Command::new(&python)
        .arg("-c")
        .arg(script)
        .arg(record)
        .env(
            "PYTHONPATH",
            format!(
                "{}:{}",
                engine.display(),
                engine.join(".z3lib").display()
            ),
        )
        .output()
        .with_context(|| format!("run z3-proof-engine verifier for {name}"))?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    ensure!(
        output.status.success(),
        "{name}: z3 certificate verifier failed: {stderr}"
    );
    ensure!(
        stdout.trim() == "valid",
        "{name}: z3 certificate rejected: {stdout}{stderr}"
    );
    Ok(())
}

/// `verify`: every certificate in the bundle must be byte-identical to the
/// bundled one (pinned digest) and must re-verify with z3-proof-engine.
pub fn verify_dir(dir: &Path) -> Result<()> {
    for (name, bundled) in CERTIFICATES {
        let path = dir.join(DIR).join(format!("{name}.json"));
        let bytes = std::fs::read(&path)
            .with_context(|| format!("missing certificate {}", path.display()))?;
        ensure!(
            bytes == bundled.as_bytes(),
            "{name}: bundle certificate differs from the bundled proof certificate"
        );
        let record: serde_json::Value =
            serde_json::from_slice(&bytes).with_context(|| format!("parse {}", path.display()))?;
        ensure!(
            record["proved"].as_bool() == Some(true)
                && record["verify_valid"].as_bool() == Some(true)
                && record["verdict"].as_str() == Some("unsat"),
            "{name}: certificate record is not a proved/verified unsat proof"
        );
        verify_one(name, &path).with_context(|| format!("re-check {name}"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_certificates_reverify_and_a_tampered_one_is_rejected() {
        let dir = std::env::temp_dir().join(format!(
            "rattle-resume-certificates-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let artifacts = write_into(&dir).unwrap();
        assert_eq!(artifacts.len(), CERTIFICATES.len());
        verify_dir(&dir).unwrap();

        // Tamper: change one byte of the coverage certificate.
        let path = dir.join(DIR).join("coverage.json");
        let mut bytes = std::fs::read(&path).unwrap();
        let pos = bytes.len() / 2;
        bytes[pos] = if bytes[pos] == b' ' { b'\n' } else { b' ' };
        std::fs::write(&path, &bytes).unwrap();
        let error = verify_dir(&dir).unwrap_err().to_string();
        assert!(
            error.contains("differs from the bundled proof certificate"),
            "{error}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_certificate_directory_missing_one_file_fails() {
        let dir = std::env::temp_dir().join(format!(
            "rattle-resume-certificates-missing-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        write_into(&dir).unwrap();
        std::fs::remove_file(dir.join(DIR).join("flowValid.json")).unwrap();
        let error = verify_dir(&dir).unwrap_err().to_string();
        assert!(error.contains("missing certificate"), "{error}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
