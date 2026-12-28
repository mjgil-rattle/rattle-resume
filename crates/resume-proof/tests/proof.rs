use resume_fonts::FontBook;
use resume_layout::layout;
use resume_model::*;
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT: AtomicUsize = AtomicUsize::new(1);

fn temp_dir(label: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "rattle-resume-proof-{}-{}-{}",
        std::process::id(),
        label,
        NEXT.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn fake_checker(dir: &std::path::Path, verdict: &str) -> std::path::PathBuf {
    let path = dir.join("fake-checker.sh");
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

#[test]
fn rr1_encoding_is_deterministic_and_starts_with_the_magic() {
    let book = FontBook::bundled().unwrap();
    let doc = Document::single(Block::bullet(
        "b",
        vec![Span::plain("A deterministic bullet")],
        2,
    ));
    let p = Profile::default();
    let plan = layout(&doc, &p, &book).unwrap();
    let a = resume_proof::encode_rattle(&doc, &p, &book, &plan).unwrap();
    let b = resume_proof::encode_rattle(&doc, &p, &book, &plan).unwrap();
    assert!(a.starts_with(b"RR1\n"));
    assert_eq!(a, b);
}

#[test]
fn evidence_validation_rejects_stale_fonts_and_mutated_glyphs() {
    let book = FontBook::bundled().unwrap();
    let doc = Document::single(Block::bullet("b", vec![Span::plain("A real bullet")], 2));
    let p = Profile::default();
    let mut plan = layout(&doc, &p, &book).unwrap();
    resume_proof::validate_plan(&doc, &p, &book, &plan).unwrap();
    plan.blocks[0].lines[0].runs[0].shape.glyphs[0].id += 1;
    assert!(resume_proof::validate_plan(&doc, &p, &book, &plan).is_err());
    let mut plan = layout(&doc, &p, &book).unwrap();
    plan.fonts[0] = "wrong".into();
    assert!(resume_proof::validate_plan(&doc, &p, &book, &plan).is_err());
}

#[test]
fn checker_accepts_and_rejects_by_exit_verdict_and_magic() {
    let book = FontBook::bundled().unwrap();
    let doc = Document::single(Block::bullet("b", vec![Span::plain("Checked layout")], 2));
    let p = Profile::default();
    let plan = layout(&doc, &p, &book).unwrap();
    let dir = temp_dir("checker");
    let checker = resume_proof::RattleChecker::load(&fake_checker(&dir, "true")).unwrap();
    let accepted = checker.certify(&doc, &p, &book, &plan, &dir).unwrap();
    assert!(accepted.report().contains("verdict=true"));
    assert_eq!(
        accepted.report().lines().count(),
        3,
        "checker digest, rr1 digest, and verdict"
    );
    let reject = resume_proof::RattleChecker::load(&fake_checker(&dir, "false")).unwrap();
    let error = reject
        .certify(&doc, &p, &book, &plan, &dir.join("bad"))
        .unwrap_err()
        .to_string();
    assert!(error.contains("rejected the layout"), "{error}");
    let _ = std::fs::remove_dir_all(dir);
}
