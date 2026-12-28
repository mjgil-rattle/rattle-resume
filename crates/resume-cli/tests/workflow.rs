use resume_model::*;
use std::{path::Path, process::Command};

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
}

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_rattle-resume")
}

fn have_poppler() -> bool {
    Command::new("pdfinfo").arg("-v").output().is_ok()
        && Command::new("pdftotext").arg("-v").output().is_ok()
        && Command::new("pdffonts").arg("-v").output().is_ok()
}

fn fake_checker(dir: &Path, verdict: &str) -> std::path::PathBuf {
    let path = dir.join(format!("fake-checker-{verdict}.sh"));
    let script = format!(
        "#!/bin/sh\nread -r magic < \"$1\"\n[ \"$magic\" = RR1 ] || exit 1\nprintf 'verdict={verdict}\\n'\n"
    );
    std::fs::write(&path, script).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    path
}

fn temp_dir(label: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "rattle-resume-cli-{}-{}",
        std::process::id(),
        label
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn export_rattle_handles_the_one_page_resume_and_multi_page_cv() {
    let temp = temp_dir("rr1");
    for (name, path, expected_pages) in [
        ("resume", "examples/resume.json", 1usize),
        ("cv", "examples/cv.json", 2usize),
    ] {
        let out = temp.join(format!("{name}.rr1"));
        let output = Command::new(bin())
            .current_dir(root())
            .args(["export-rattle", "--input", path, "--out"])
            .arg(&out)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{name}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let bytes = std::fs::read(&out).unwrap();
        assert!(bytes.starts_with(b"RR1\n"));
        assert!(
            String::from_utf8_lossy(&output.stdout).contains(&format!("{expected_pages} page(s)")),
            "{name}: {}",
            String::from_utf8_lossy(&output.stdout)
        );
    }
    let _ = std::fs::remove_dir_all(temp);
}

#[test]
fn failed_export_preserves_existing_bundle_and_does_not_claim_success() {
    let temp = temp_dir("failed");
    let checker = fake_checker(&temp, "true");
    let out = temp.join("bundle");
    std::fs::create_dir_all(&out).unwrap();
    std::fs::write(out.join("sentinel"), "old bundle").unwrap();
    let input = temp.join("impossible.json");
    let doc = Document::single(Block::bullet(
        "long",
        vec![Span::plain(&"unbreakable".repeat(100))],
        2,
    ));
    std::fs::write(&input, canonical(&doc).unwrap()).unwrap();
    let output = Command::new(bin())
        .args(["export", "--input"])
        .arg(&input)
        .arg("--out")
        .arg(&out)
        .arg("--rattle-checker")
        .arg(&checker)
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert_eq!(
        std::fs::read_to_string(out.join("sentinel")).unwrap(),
        "old bundle"
    );
    let _ = std::fs::remove_dir_all(temp);
}

#[test]
fn export_verify_and_tamper_detection_with_a_supplied_checker() {
    if !have_poppler() {
        eprintln!("skipping: poppler-utils is not installed");
        return;
    }
    let temp = temp_dir("workflow");
    let checker = fake_checker(&temp, "true");
    let bundle = temp.join("bundle");
    let output = Command::new(bin())
        .current_dir(root())
        .args(["export", "--input", "examples/resume.json", "--out"])
        .arg(&bundle)
        .arg("--rattle-checker")
        .arg(&checker)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(bundle.join("resume.pdf").exists());
    assert!(bundle.join("layout.rr1").exists());
    let verify = |checker: Option<&Path>| {
        let mut command = Command::new(bin());
        command.arg("verify").arg(&bundle);
        if let Some(checker) = checker {
            command.arg("--rattle-checker").arg(checker);
        }
        command.output().unwrap()
    };
    let ok = verify(Some(&checker));
    assert!(
        ok.status.success(),
        "{}",
        String::from_utf8_lossy(&ok.stderr)
    );
    assert!(!verify(None).status.success());
    std::fs::write(&checker, b"#!/bin/sh\necho verdict=true\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&checker, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let wrong = verify(Some(&checker));
    assert!(!wrong.status.success());
    assert!(String::from_utf8_lossy(&wrong.stderr).contains("checker digest differs"));
    let _ = std::fs::remove_dir_all(temp);
}

#[cfg(unix)]
#[test]
fn rattle_bundle_requires_the_same_checker_and_replays_its_evidence() {
    if !have_poppler() {
        eprintln!("skipping: poppler-utils is not installed");
        return;
    }
    let temp = temp_dir("rattle-workflow");
    let bundle = temp.join("bundle");
    let input = temp.join("input.json");
    let doc = Document::single(Block::bullet("b", vec![Span::plain("Checked layout")], 2));
    std::fs::write(&input, canonical(&doc).unwrap()).unwrap();
    let checker = fake_checker(&temp, "true");
    let export = Command::new(bin())
        .args(["export", "--input"])
        .arg(&input)
        .arg("--out")
        .arg(&bundle)
        .arg("--rattle-checker")
        .arg(&checker)
        .output()
        .unwrap();
    assert!(
        export.status.success(),
        "{}",
        String::from_utf8_lossy(&export.stderr)
    );

    let verify = |checker: Option<&Path>| {
        let mut command = Command::new(bin());
        command.arg("verify").arg(&bundle);
        if let Some(checker) = checker {
            command.arg("--rattle-checker").arg(checker);
        }
        command.output().unwrap()
    };
    let verified = verify(Some(&checker));
    assert!(
        verified.status.success(),
        "{}",
        String::from_utf8_lossy(&verified.stderr)
    );
    assert!(!verify(None).status.success());
    std::fs::write(&checker, stub_script()).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&checker, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let wrong_checker = verify(Some(&checker));
    assert!(!wrong_checker.status.success());
    assert!(String::from_utf8_lossy(&wrong_checker.stderr).contains("checker digest differs"));
    let _ = std::fs::remove_dir_all(temp);
}

fn stub_script() -> Vec<u8> {
    b"#!/bin/sh\necho verdict=true\n".to_vec()
}
