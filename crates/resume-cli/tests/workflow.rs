use resume_model::*;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    process::{Command, Output},
};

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
}

fn fake_checker(dir: &Path, name: &str, verdict: &str) -> PathBuf {
    let path = dir.join(format!("fake-checker-{name}.sh"));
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

fn bad_checker(dir: &Path, name: &str) -> PathBuf {
    let path = dir.join(format!("bad-checker-{name}.sh"));
    std::fs::write(&path, "#!/bin/sh\necho nope\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    path
}

fn temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "rattle-resume-cli-{}-{}",
        std::process::id(),
        label
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let src = entry.path();
        let dst = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&src, &dst);
        } else {
            std::fs::copy(&src, &dst).unwrap();
        }
    }
}

fn run(args: &[&str]) -> Output {
    let mut command = Command::new(bin());
    command.current_dir(root()).env_remove("RATTLE_CHECKER");
    command.args(args);
    command.output().unwrap()
}

fn run_with_checker(args: &[&str], checker: &Path) -> Output {
    let mut command = Command::new(bin());
    command.current_dir(root()).env_remove("RATTLE_CHECKER");
    command.args(args);
    command.arg("--rattle-checker").arg(checker);
    command.output().unwrap()
}

fn assert_ok(output: &Output, context: &str) {
    assert!(
        output.status.success(),
        "{context}: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).to_string()
}

fn manifest(bundle: &Path) -> serde_json::Value {
    serde_json::from_slice(&std::fs::read(bundle.join("manifest.json")).unwrap()).unwrap()
}

fn refresh_manifest_digest(bundle: &Path, name: &str) {
    let mut data = manifest(bundle);
    let bytes = std::fs::read(bundle.join(name)).unwrap();
    data["artifacts"][name] = serde_json::Value::String(digest(&bytes));
    std::fs::write(bundle.join("manifest.json"), canonical(&data).unwrap()).unwrap();
}

fn rattle_pdf_emitter() -> Option<PathBuf> {
    let configured = std::env::var_os("RATTLE_PDF_EMITTER")
        .map(PathBuf::from)
        .unwrap_or_else(|| root().join("target/debug/resume_pdf_emit"));
    if !configured.is_file() {
        return None;
    }
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    {
        Some(configured)
    }
    #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
    {
        let has_qemu = Command::new("qemu-x86_64")
            .arg("--version")
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        has_qemu.then_some(configured)
    }
    #[cfg(not(any(
        all(target_os = "linux", target_arch = "x86_64"),
        all(target_os = "linux", target_arch = "aarch64")
    )))]
    {
        None
    }
}

fn prebuilt_checker() -> Option<PathBuf> {
    let path = root().join("prebuilt/resume_rattle_check-linux-x86_64");
    if !path.is_file() {
        return None;
    }
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    {
        Some(path)
    }
    #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
    {
        let has_qemu = Command::new("qemu-x86_64")
            .arg("--version")
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        has_qemu.then_some(path)
    }
    #[cfg(not(any(
        all(target_os = "linux", target_arch = "x86_64"),
        all(target_os = "linux", target_arch = "aarch64")
    )))]
    {
        None
    }
}

#[test]
fn help_profile_and_unknown_commands() {
    for args in [vec![], vec!["--help"], vec!["help"]] {
        let output = run(&args);
        assert_ok(&output, "help");
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(stdout.contains("rattle-resume export"));
        assert!(stdout.contains("rattle-resume verify"));
        assert!(stdout.contains("RATTLE_CHECKER"));
    }

    let output = run(&["profile"]);
    assert_ok(&output, "profile");
    let profile: Profile = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(profile, Profile::default());

    let output = run(&["nope"]);
    assert!(!output.status.success());
    assert!(stderr(&output).contains("unknown command"));

    let output = run(&["export", "--input"]);
    assert!(!output.status.success());
    assert!(stderr(&output).contains("options require values"));

    let output = run(&["export", "--input", "a", "--input", "b"]);
    assert!(!output.status.success());
    assert!(stderr(&output).contains("duplicate option"));

    let output = run(&["profile", "--extra"]);
    assert!(!output.status.success());
    assert!(stderr(&output).contains("unknown command"));

    let output = run(&[
        "export",
        "--input",
        "examples/resume.json",
        "--out",
        "x",
        "--bogus",
    ]);
    assert!(!output.status.success());
    assert!(stderr(&output).contains("options require values"));
}

#[test]
fn export_rattle_handles_the_one_page_resume_and_multi_page_cv() {
    let temp = temp_dir("rr1");
    for (name, path, expected_pages) in [
        ("resume", "examples/resume.json", 1usize),
        ("cv", "examples/cv.json", 2usize),
    ] {
        let out = temp.join(format!("{name}.rr1"));
        let output = run(&[
            "export-rattle",
            "--input",
            path,
            "--out",
            out.to_str().unwrap(),
        ]);
        assert_ok(&output, name);
        let bytes = std::fs::read(&out).unwrap();
        assert!(bytes.starts_with(b"RR1\n"));
        assert!(
            String::from_utf8_lossy(&output.stdout).contains(&format!("{expected_pages} page(s)"))
        );
    }

    let too_small = temp.join("too-small.rr1");
    let output = run(&[
        "export-rattle",
        "--input",
        "examples/cv.json",
        "--out",
        too_small.to_str().unwrap(),
        "--max-pages",
        "1",
    ]);
    assert!(!output.status.success());
    assert!(
        stderr(&output).contains("page budget"),
        "{}",
        stderr(&output)
    );
    assert!(!too_small.exists());

    let missing = temp.join("missing.rr1");
    let output = run(&[
        "export-rattle",
        "--input",
        "missing.json",
        "--out",
        missing.to_str().unwrap(),
    ]);
    assert!(!output.status.success());
    assert!(stderr(&output).contains("read"));

    let output = run(&[
        "export-rattle",
        "--input",
        "examples/resume.json",
        "--out",
        missing.to_str().unwrap(),
        "--extra",
        "value",
    ]);
    assert!(!output.status.success());
    assert!(stderr(&output).contains("unknown export-rattle options"));
    let _ = std::fs::remove_dir_all(temp);
}

#[test]
fn confidential_documents_are_refused_both_commands() {
    let temp = temp_dir("confidential");
    let doc = Document::single(Block::bullet(
        "b",
        vec![Span::plain("This confidential document")],
        1,
    ));
    let input = temp.join("input.json");
    std::fs::write(&input, canonical(&doc).unwrap()).unwrap();
    let checker = fake_checker(&temp, "true", "true");
    let out = temp.join("bundle");
    let rr1 = temp.join("out.rr1");
    let output = run(&[
        "export-rattle",
        "--input",
        input.to_str().unwrap(),
        "--out",
        rr1.to_str().unwrap(),
    ]);
    assert!(!output.status.success());
    assert!(stderr(&output).contains("CONFIDENTIAL"));
    assert!(!rr1.exists());

    let output = run_with_checker(
        &[
            "export",
            "--input",
            input.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ],
        &checker,
    );
    assert!(!output.status.success());
    assert!(stderr(&output).contains("CONFIDENTIAL"));
    assert!(!out.exists());
    let _ = std::fs::remove_dir_all(temp);
}

#[test]
fn failed_export_preserves_existing_bundle_and_does_not_claim_success() {
    let temp = temp_dir("failed");
    let checker = fake_checker(&temp, "true", "true");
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
    let output = run_with_checker(
        &[
            "export",
            "--input",
            input.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ],
        &checker,
    );
    assert!(!output.status.success());
    assert_eq!(
        std::fs::read_to_string(out.join("sentinel")).unwrap(),
        "old bundle"
    );
    assert!(std::fs::read_dir(&temp).unwrap().all(|entry| !entry
        .unwrap()
        .file_name()
        .to_string_lossy()
        .contains(".staging-")));
    let _ = std::fs::remove_dir_all(temp);
}

#[test]
fn output_directory_must_be_new() {
    let temp = temp_dir("existing");
    let checker = fake_checker(&temp, "true", "true");
    let out = temp.join("bundle");
    std::fs::create_dir_all(&out).unwrap();
    let output = run_with_checker(
        &[
            "export",
            "--input",
            "examples/resume.json",
            "--out",
            out.to_str().unwrap(),
        ],
        &checker,
    );
    assert!(!output.status.success());
    assert!(stderr(&output).contains("output already exists"));
    let _ = std::fs::remove_dir_all(temp);
}

#[test]
fn export_returns_a_clear_error_without_a_checker() {
    let temp = temp_dir("no-checker");
    let out = temp.join("bundle");
    let output = run(&[
        "export",
        "--input",
        "examples/resume.json",
        "--out",
        out.to_str().unwrap(),
    ]);
    assert!(!output.status.success());
    assert!(
        stderr(&output).contains("a proved checker is required"),
        "{}",
        stderr(&output)
    );
    assert!(!out.exists());
    let _ = std::fs::remove_dir_all(temp);
}

#[test]
fn export_verify_and_tamper_detection_with_a_supplied_checker() {
    if !have_poppler() {
        eprintln!("skipping: poppler-utils is not installed");
        return;
    }
    let temp = temp_dir("workflow");
    let checker = fake_checker(&temp, "true", "true");
    let bundle = temp.join("bundle");
    let output = run_with_checker(
        &[
            "export",
            "--input",
            "examples/resume.json",
            "--out",
            bundle.to_str().unwrap(),
        ],
        &checker,
    );
    assert_ok(&output, "export");
    assert!(bundle.join("resume.pdf").exists());
    assert!(bundle.join("layout.rr1").exists());
    assert!(bundle.join("proof.log").exists());
    assert!(bundle.join("pdf-audit.txt").exists());

    let ok = run_with_checker(&["verify", bundle.to_str().unwrap()], &checker);
    assert_ok(&ok, "verify");
    assert!(String::from_utf8_lossy(&ok.stdout).contains("Verified bundle"));

    let missing = run(&["verify", bundle.to_str().unwrap()]);
    assert!(!missing.status.success());
    assert!(stderr(&missing).contains("a proved checker is required"));

    let data = manifest(&bundle);
    assert_eq!(data["schema"], 1);
    assert_eq!(data["pages"], 1);
    assert_eq!(
        data["rattle_checker_digest"],
        digest(&std::fs::read(&checker).unwrap())
    );
    assert_eq!(data["pdf_encoding"], "fast");
    assert_eq!(data["artifacts"].as_object().unwrap().len(), 13);
    assert!(data["guarantee"]
        .as_str()
        .unwrap()
        .contains("Rattle checker"));
    for (name, expected) in data["artifacts"].as_object().unwrap() {
        let actual = digest(&std::fs::read(bundle.join(name)).unwrap());
        assert_eq!(actual, expected.as_str().unwrap(), "{name}");
    }
    let audit = std::fs::read_to_string(bundle.join("pdf-audit.txt")).unwrap();
    assert!(audit.contains("pages=1"));
    assert!(audit.contains("searchable text and reading order matched"));
    assert!(audit.contains("links="));
    let proof = std::fs::read_to_string(bundle.join("proof.log")).unwrap();
    assert_eq!(proof.lines().count(), 3);
    assert!(proof.contains("verdict=true"));

    let rr1_again = temp.join("direct.rr1");
    let direct = run(&[
        "export-rattle",
        "--input",
        "examples/resume.json",
        "--out",
        rr1_again.to_str().unwrap(),
    ]);
    assert_ok(&direct, "export-rattle");
    assert_eq!(
        std::fs::read(bundle.join("layout.rr1")).unwrap(),
        std::fs::read(&rr1_again).unwrap()
    );
    let _ = std::fs::remove_dir_all(temp);
}

#[test]
fn env_rattle_checker_is_used_by_all_commands() {
    if !have_poppler() {
        eprintln!("skipping: poppler-utils is not installed");
        return;
    }
    let temp = temp_dir("env-checker");
    let checker = fake_checker(&temp, "true", "true");
    let bundle = temp.join("bundle");
    let output = Command::new(bin())
        .current_dir(root())
        .env("RATTLE_CHECKER", &checker)
        .args([
            "export",
            "--input",
            "examples/resume.json",
            "--out",
            bundle.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_ok(&output, "export");
    let output = Command::new(bin())
        .current_dir(root())
        .env("RATTLE_CHECKER", &checker)
        .args(["verify", bundle.to_str().unwrap()])
        .output()
        .unwrap();
    assert_ok(&output, "verify");
    let rr1 = temp.join("r.rr1");
    let output = run(&[
        "export-rattle",
        "--input",
        "examples/resume.json",
        "--out",
        rr1.to_str().unwrap(),
    ]);
    assert_ok(&output, "export-rattle");
    let output = Command::new(bin())
        .current_dir(root())
        .env("RATTLE_CHECKER", &checker)
        .args(["check", "--input", rr1.to_str().unwrap()])
        .output()
        .unwrap();
    assert_ok(&output, "check");
    assert!(String::from_utf8_lossy(&output.stdout).contains("checker_verdict=true"));
    let _ = std::fs::remove_dir_all(temp);
}

#[test]
fn wrong_checker_and_rejected_checker_fail() {
    if !have_poppler() {
        eprintln!("skipping: poppler-utils is not installed");
        return;
    }
    let temp = temp_dir("bad-checker");
    let good = fake_checker(&temp, "good", "true");
    let other = fake_checker(&temp, "other", "true");
    std::fs::write(&other, "#!/bin/sh\necho verdict=true\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&other, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let bundle = temp.join("bundle");
    let output = run_with_checker(
        &[
            "export",
            "--input",
            "examples/resume.json",
            "--out",
            bundle.to_str().unwrap(),
        ],
        &good,
    );
    assert_ok(&output, "export");
    let wrong = run_with_checker(&["verify", bundle.to_str().unwrap()], &other);
    assert!(!wrong.status.success());
    assert!(stderr(&wrong).contains("checker digest differs"));
    let missing = run_with_checker(&["verify", bundle.to_str().unwrap()], &temp.join("none"));
    assert!(!missing.status.success());

    let rejected = fake_checker(&temp, "rejected", "false");
    let refused = temp.join("refused");
    let output = run_with_checker(
        &[
            "export",
            "--input",
            "examples/resume.json",
            "--out",
            refused.to_str().unwrap(),
        ],
        &rejected,
    );
    assert!(!output.status.success());
    assert!(stderr(&output).contains("rejected the layout"));
    assert!(!refused.exists());

    let weird = bad_checker(&temp, "weird");
    let output = run_with_checker(
        &[
            "export",
            "--input",
            "examples/resume.json",
            "--out",
            refused.to_str().unwrap(),
        ],
        &weird,
    );
    assert!(!output.status.success());
    assert!(stderr(&output).contains("unexpected rattle checker output"));

    let missing_bundle = run_with_checker(&["verify", temp.join("gone").to_str().unwrap()], &good);
    assert!(!missing_bundle.status.success());
    assert!(stderr(&missing_bundle).contains("read"));

    let unknown = run_with_checker(
        &["verify", bundle.to_str().unwrap(), "--extra", "value"],
        &good,
    );
    assert!(!unknown.status.success());
    assert!(stderr(&unknown).contains("unknown verify options"));
    let _ = std::fs::remove_dir_all(temp);
}

#[test]
fn check_command_reports_verdicts_and_errors() {
    let temp = temp_dir("check");
    let rr1 = temp.join("doc.rr1");
    let output = run(&[
        "export-rattle",
        "--input",
        "examples/resume.json",
        "--out",
        rr1.to_str().unwrap(),
    ]);
    assert_ok(&output, "export-rattle");
    let good = fake_checker(&temp, "true", "true");
    let output = run_with_checker(&["check", "--input", rr1.to_str().unwrap()], &good);
    assert_ok(&output, "check-true");
    assert!(String::from_utf8_lossy(&output.stdout).contains("checker_verdict=true"));

    let bad = fake_checker(&temp, "false", "false");
    let output = run_with_checker(&["check", "--input", rr1.to_str().unwrap()], &bad);
    assert!(!output.status.success());
    assert!(stderr(&output).contains("rejected the layout"));
    assert!(String::from_utf8_lossy(&output.stdout).contains("checker_verdict=false"));

    let missing = run_with_checker(
        &["check", "--input", temp.join("no").to_str().unwrap()],
        &good,
    );
    assert!(!missing.status.success());
    assert!(
        stderr(&missing).contains("rattle checker failed"),
        "{}",
        stderr(&missing)
    );

    let output = run_with_checker(&["check"], &good);
    assert!(!output.status.success());
    assert!(stderr(&output).contains("--input is required"));
    let _ = std::fs::remove_dir_all(temp);
}

#[test]
fn every_manifest_artifact_is_tamper_detected() {
    if !have_poppler() {
        eprintln!("skipping: poppler-utils is not installed");
        return;
    }
    let temp = temp_dir("tamper");
    let checker = fake_checker(&temp, "true", "true");
    let base = temp.join("base");
    let output = run_with_checker(
        &[
            "export",
            "--input",
            "examples/resume.json",
            "--out",
            base.to_str().unwrap(),
        ],
        &checker,
    );
    assert_ok(&output, "export");
    let artifacts: Vec<String> = manifest(&base)["artifacts"]
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect();
    assert_eq!(artifacts.len(), 13);
    for (index, name) in artifacts.iter().enumerate() {
        let bundle = temp.join(format!("tampered-{index}"));
        copy_tree(&base, &bundle);
        let path = bundle.join(name);
        let mut bytes = std::fs::read(&path).unwrap();
        bytes.push(b'\n');
        std::fs::write(&path, &bytes).unwrap();
        let output = run_with_checker(&["verify", bundle.to_str().unwrap()], &checker);
        assert!(!output.status.success(), "{name} should be tamper detected");
        assert!(
            stderr(&output).contains("artifact digest mismatch"),
            "{name}: {}",
            stderr(&output)
        );
    }
    let _ = std::fs::remove_dir_all(temp);
}

#[test]
fn manifest_updated_tampering_still_fails_semantic_replay() {
    if !have_poppler() {
        eprintln!("skipping: poppler-utils is not installed");
        return;
    }
    let temp = temp_dir("semantic-tamper");
    let checker = fake_checker(&temp, "true", "true");
    let base = temp.join("base");
    let output = run_with_checker(
        &[
            "export",
            "--input",
            "examples/resume.json",
            "--out",
            base.to_str().unwrap(),
        ],
        &checker,
    );
    assert_ok(&output, "export");

    for (index, (name, expected)) in [
        ("layout.rr1", "RR1 evidence differs"),
        ("proof.log", "Rattle receipt differs"),
        ("resume.pdf", "PDF bytes differ"),
    ]
    .into_iter()
    .enumerate()
    {
        let bundle = temp.join(format!("semantic-{index}"));
        copy_tree(&base, &bundle);
        let mut bytes = std::fs::read(bundle.join(name)).unwrap();
        bytes.push(b'\n');
        std::fs::write(bundle.join(name), &bytes).unwrap();
        refresh_manifest_digest(&bundle, name);
        let output = run_with_checker(&["verify", bundle.to_str().unwrap()], &checker);
        assert!(!output.status.success(), "{name}");
        assert!(
            stderr(&output).contains(expected),
            "{name}: expected {expected:?}, got {}",
            stderr(&output)
        );
    }

    let bundle = temp.join("semantic-doc");
    copy_tree(&base, &bundle);
    let mut doc: Document =
        serde_json::from_slice(&std::fs::read(bundle.join("document.json")).unwrap()).unwrap();
    doc.blocks[0].spans[0].text.push('!');
    std::fs::write(bundle.join("document.json"), canonical(&doc).unwrap()).unwrap();
    refresh_manifest_digest(&bundle, "document.json");
    let output = run_with_checker(&["verify", bundle.to_str().unwrap()], &checker);
    assert!(!output.status.success());
    assert!(
        stderr(&output).contains("revision") || stderr(&output).contains("evidence"),
        "{}",
        stderr(&output)
    );
    let _ = std::fs::remove_dir_all(temp);
}

#[test]
fn export_verify_profiles_and_max_page_overrides() {
    if !have_poppler() {
        eprintln!("skipping: poppler-utils is not installed");
        return;
    }
    let temp = temp_dir("profile");
    let checker = fake_checker(&temp, "true", "true");
    let profile_path = temp.join("profile.json");
    let p = Profile {
        section_tail: pt(2),
        header_rule: Some(pt(60)),
        ..Profile::default()
    };
    std::fs::write(&profile_path, serde_json::to_vec(&p).unwrap()).unwrap();
    let bundle = temp.join("bundle");
    let output = run_with_checker(
        &[
            "export",
            "--input",
            "examples/resume.json",
            "--out",
            bundle.to_str().unwrap(),
            "--profile",
            profile_path.to_str().unwrap(),
            "--max-pages",
            "2",
        ],
        &checker,
    );
    assert_ok(&output, "export");
    let written: Profile =
        serde_json::from_slice(&std::fs::read(bundle.join("profile.json")).unwrap()).unwrap();
    assert_eq!(written.section_tail, pt(2));
    assert_eq!(written.header_rule, Some(pt(60)));
    assert_eq!(written.max_pages, 2);
    assert_eq!(manifest(&bundle)["pages"], 1);
    let verified = run_with_checker(&["verify", bundle.to_str().unwrap()], &checker);
    assert_ok(&verified, "verify");
    let _ = std::fs::remove_dir_all(temp);
}

#[test]
fn deterministic_bundles_replay_byte_for_byte() {
    if !have_poppler() {
        eprintln!("skipping: poppler-utils is not installed");
        return;
    }
    let temp = temp_dir("deterministic");
    let checker = fake_checker(&temp, "true", "true");
    let a = temp.join("a");
    let b = temp.join("b");
    for bundle in [&a, &b] {
        let output = run_with_checker(
            &[
                "export",
                "--input",
                "examples/resume.json",
                "--out",
                bundle.to_str().unwrap(),
            ],
            &checker,
        );
        assert_ok(&output, "export");
    }
    let artifacts = manifest(&a)["artifacts"].as_object().unwrap().clone();
    for name in artifacts.keys() {
        assert_eq!(
            std::fs::read(a.join(name)).unwrap(),
            std::fs::read(b.join(name)).unwrap(),
            "{name}"
        );
    }
    assert_eq!(
        std::fs::read(a.join("manifest.json")).unwrap(),
        std::fs::read(b.join("manifest.json")).unwrap()
    );
    let _ = std::fs::remove_dir_all(temp);
}

#[test]
fn examples_export_verify_and_match_committed_pdfs_with_prebuilt_checker() {
    if !have_poppler() {
        eprintln!("skipping: poppler-utils is not installed");
        return;
    }
    let Some(checker) = prebuilt_checker() else {
        eprintln!("skipping: prebuilt x86-64 checker is not runnable on this host");
        return;
    };
    let temp = temp_dir("examples");
    for (name, pages) in [("resume", 1usize), ("cv", 2usize)] {
        let bundle = temp.join(format!("{name}-bundle"));
        let started = std::time::Instant::now();
        let output = run_with_checker(
            &[
                "export",
                "--input",
                &format!("examples/{name}.json"),
                "--out",
                bundle.to_str().unwrap(),
            ],
            &checker,
        );
        assert_ok(&output, name);
        assert_eq!(manifest(&bundle)["pages"], pages);
        let verified = run_with_checker(&["verify", bundle.to_str().unwrap()], &checker);
        assert_ok(&verified, "verify");
        assert_eq!(
            std::fs::read(bundle.join("resume.pdf")).unwrap(),
            std::fs::read(root().join(format!("examples/{name}.pdf"))).unwrap(),
            "{name}.pdf regression"
        );
        eprintln!(
            "full export+verify {name}: {:.1} ms",
            started.elapsed().as_secs_f64() * 1000.0
        );
    }
    let _ = std::fs::remove_dir_all(temp);
}

#[test]
fn export_rattle_and_verify_do_not_require_poppler() {
    let temp = temp_dir("no-poppler");
    let checker = fake_checker(&temp, "true", "true");
    let input = temp.join("input.json");
    let doc = basic_doc_for_cli();
    std::fs::write(&input, canonical(&doc).unwrap()).unwrap();
    let rr1 = temp.join("out.rr1");
    let output = run(&[
        "export-rattle",
        "--input",
        input.to_str().unwrap(),
        "--out",
        rr1.to_str().unwrap(),
    ]);
    assert_ok(&output, "export-rattle");
    let output = run_with_checker(&["check", "--input", rr1.to_str().unwrap()], &checker);
    assert_ok(&output, "check");
    // Full export and verify must also work without any external PDF tool on
    // PATH: the text audit is in-process.
    let bundle = temp.join("bundle");
    let output = Command::new(bin())
        .env("PATH", "/nonexistent")
        .args([
            "export",
            "--input",
            input.to_str().unwrap(),
            "--out",
            bundle.to_str().unwrap(),
            "--rattle-checker",
            checker.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_ok(&output, "export without poppler");
    let output = Command::new(bin())
        .env("PATH", "/nonexistent")
        .args([
            "verify",
            bundle.to_str().unwrap(),
            "--rattle-checker",
            checker.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_ok(&output, "verify without poppler");
    let _ = std::fs::remove_dir_all(temp);
}

fn basic_doc_for_cli() -> Document {
    Document::single(Block::bullet("b", vec![Span::plain("Checked layout")], 2))
}

#[test]
fn duplicate_and_unknown_options_are_reported() {
    let temp = temp_dir("options");
    let input = temp.join("input.json");
    std::fs::write(&input, canonical(&basic_doc_for_cli()).unwrap()).unwrap();
    let out = temp.join("bundle");
    for (args, needle) in [
        (
            vec![
                "export",
                "--input",
                input.to_str().unwrap(),
                "--input",
                input.to_str().unwrap(),
            ],
            "duplicate option",
        ),
        (
            vec![
                "export",
                "--input",
                input.to_str().unwrap(),
                "--out",
                out.to_str().unwrap(),
                "--unknown",
                "x",
            ],
            "unknown export options",
        ),
        (
            vec!["verify", out.to_str().unwrap(), "--bogus", "x"],
            "unknown verify options",
        ),
        (vec!["export-rattle"], "--input is required"),
        (
            vec!["check", "--input", input.to_str().unwrap(), "--x", "y"],
            "unknown check options",
        ),
    ] {
        let mut command = Command::new(bin());
        command
            .current_dir(root())
            .env_remove("RATTLE_CHECKER")
            .args(&args);
        if args.first() != Some(&"verify") && args.first() != Some(&"check") {
            // export-rattle/export do not need a checker unless parsing gets past flags.
        }
        let output = command.output().unwrap();
        assert!(!output.status.success(), "{args:?}");
        let text = stderr(&output);
        assert!(text.contains(needle), "{args:?}: {text}");
    }
    let _ = std::fs::remove_dir_all(temp);
}

#[test]
fn checker_path_flag_wins_over_environment() {
    if !have_poppler() {
        eprintln!("skipping: poppler-utils is not installed");
        return;
    }
    let temp = temp_dir("flag-env");
    let flag_checker = fake_checker(&temp, "flag", "true");
    let env_checker = fake_checker(&temp, "env", "false");
    let bundle = temp.join("bundle");
    let output = Command::new(bin())
        .current_dir(root())
        .env("RATTLE_CHECKER", &env_checker)
        .args([
            "export",
            "--input",
            "examples/resume.json",
            "--out",
            bundle.to_str().unwrap(),
            "--rattle-checker",
            flag_checker.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_ok(&output, "export");
    assert_eq!(
        manifest(&bundle)["rattle_checker_digest"],
        digest(&std::fs::read(&flag_checker).unwrap())
    );
    let _ = std::fs::remove_dir_all(temp);
}

#[test]
fn example_cv_bundle_contains_expected_artifact_set_and_links() {
    if !have_poppler() {
        eprintln!("skipping: poppler-utils is not installed");
        return;
    }
    let temp = temp_dir("cv-bundle");
    let checker = fake_checker(&temp, "true", "true");
    let bundle = temp.join("cv");
    let output = run_with_checker(
        &[
            "export",
            "--input",
            "examples/cv.json",
            "--out",
            bundle.to_str().unwrap(),
        ],
        &checker,
    );
    assert_ok(&output, "export");
    let data = manifest(&bundle);
    assert_eq!(data["pages"], 2);
    assert_eq!(data["artifacts"].as_object().unwrap().len(), 13);
    let audit = std::fs::read_to_string(bundle.join("pdf-audit.txt")).unwrap();
    assert!(audit.contains("pages=2"));
    let verified = run_with_checker(&["verify", bundle.to_str().unwrap()], &checker);
    assert_ok(&verified, "verify");
    let _ = std::fs::remove_dir_all(temp);
}

#[test]
fn rattle_pdf_emitter_roundtrip_when_available() {
    if !have_poppler() {
        eprintln!("skipping: poppler-utils is not installed");
        return;
    }
    let Some(emitter) = rattle_pdf_emitter() else {
        eprintln!("skipping: Rattle PDF emitter is not built/runnable on this host");
        return;
    };
    let temp = temp_dir("rattle-pdf");
    let checker = fake_checker(&temp, "true", "true");
    let bundle = temp.join("bundle");
    let export = Command::new(bin())
        .current_dir(root())
        .env_remove("RATTLE_CHECKER")
        .env_remove("RATTLE_PDF_EMITTER")
        .args([
            "export",
            "--input",
            "examples/resume.json",
            "--out",
            bundle.to_str().unwrap(),
            "--rattle-checker",
            checker.to_str().unwrap(),
            "--rattle-pdf-emitter",
            emitter.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_ok(&export, "export with Rattle PDF emitter");
    let data = manifest(&bundle);
    assert_eq!(
        data["rattle_pdf_emitter_digest"],
        digest(&std::fs::read(&emitter).unwrap())
    );
    let direct_pdf = temp.join("direct.pdf");
    let direct = Command::new(bin())
        .current_dir(root())
        .env_remove("RATTLE_CHECKER")
        .env_remove("RATTLE_PDF_EMITTER")
        .args([
            "export-pdf",
            "--input",
            "examples/resume.json",
            "--out",
            direct_pdf.to_str().unwrap(),
            "--rattle-pdf-emitter",
            emitter.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_ok(&direct, "export-pdf with Rattle PDF emitter");
    assert_eq!(
        std::fs::read(&direct_pdf).unwrap(),
        std::fs::read(bundle.join("resume.pdf")).unwrap()
    );
    let verify = Command::new(bin())
        .current_dir(root())
        .env_remove("RATTLE_CHECKER")
        .env_remove("RATTLE_PDF_EMITTER")
        .args([
            "verify",
            bundle.to_str().unwrap(),
            "--rattle-checker",
            checker.to_str().unwrap(),
            "--rattle-pdf-emitter",
            emitter.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_ok(&verify, "verify with Rattle PDF emitter");
    let missing = Command::new(bin())
        .current_dir(root())
        .env_remove("RATTLE_CHECKER")
        .env_remove("RATTLE_PDF_EMITTER")
        .args([
            "verify",
            bundle.to_str().unwrap(),
            "--rattle-checker",
            checker.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(!missing.status.success());
    assert!(stderr(&missing).contains("requires --rattle-pdf-emitter"));
    let _ = std::fs::remove_dir_all(temp);
}

#[allow(dead_code)]
fn _unused(_: BTreeMap<String, String>) {}
