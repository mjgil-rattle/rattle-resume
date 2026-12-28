use resume_fonts::FontBook;
use resume_layout::layout;
use resume_model::*;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT: AtomicUsize = AtomicUsize::new(1);

fn temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "rattle-resume-pdf-{}-{}-{}",
        std::process::id(),
        label,
        NEXT.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn have_poppler() -> bool {
    Command::new("pdftotext").arg("-v").output().is_ok()
        && Command::new("pdfinfo").arg("-v").output().is_ok()
}

fn accepted(
    doc: &Document,
    p: &Profile,
    book: &FontBook,
    plan: &Plan,
) -> resume_proof::AcceptedPlan {
    resume_proof::accepted_from_evidence(doc, p, book, plan, "test report\n".into()).unwrap()
}

#[test]
fn exported_pdf_is_searchable_and_has_the_checked_page_size() {
    if !have_poppler() {
        eprintln!("skipping: poppler-utils is not installed");
        return;
    }
    let book = FontBook::bundled().unwrap();
    let mut span = Span::plain("Efficient office café e\u{0301} links");
    span.link = Some("https://example.com".into());
    let doc = Document::single(Block::bullet("slice", vec![span], 2));
    let p = Profile::default();
    let plan = layout(&doc, &p, &book).unwrap();
    let dir = temp_dir("slice");
    let accepted = accepted(&doc, &p, &book, &plan);
    let pdf = resume_pdf::emit(&accepted, &book).unwrap();
    std::fs::write(dir.join("resume.pdf"), &pdf).unwrap();
    let out = Command::new("pdftotext")
        .arg("-raw")
        .arg(dir.join("resume.pdf"))
        .arg("-")
        .output()
        .unwrap();
    assert!(out.status.success());
    let extracted = String::from_utf8(out.stdout).unwrap();
    assert!(
        extracted.contains("Efficient office café e\u{0301} links"),
        "{extracted:?}"
    );
    assert_eq!(resume_pdf::audit_geometry(&pdf, &plan).unwrap().1, 1);
    let legacy = resume_pdf::emit_legacy(&accepted, &book).unwrap();
    assert_eq!(resume_pdf::audit_geometry(&legacy, &plan).unwrap().1, 1);
    let info = Command::new("pdfinfo")
        .arg(dir.join("resume.pdf"))
        .output()
        .unwrap();
    assert!(String::from_utf8(info.stdout)
        .unwrap()
        .contains("612 x 792 pts"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn multi_glyph_combining_cluster_extracts_source_once() {
    if !have_poppler() {
        eprintln!("skipping: poppler-utils is not installed");
        return;
    }
    let book = FontBook::bundled().unwrap();
    let source = "Marks: a\u{0323}\u{0301} and regular a.";
    let doc = Document::single(Block::bullet("marks", vec![Span::plain(source)], 2));
    let p = Profile::default();
    let plan = layout(&doc, &p, &book).unwrap();
    assert!(plan.blocks[0].lines[0].runs[0]
        .shape
        .glyphs
        .windows(2)
        .any(|g| g[0].start == g[1].start));
    let dir = temp_dir("cluster");
    let accepted = accepted(&doc, &p, &book, &plan);
    std::fs::write(
        dir.join("resume.pdf"),
        resume_pdf::emit(&accepted, &book).unwrap(),
    )
    .unwrap();
    let out = Command::new("pdftotext")
        .arg("-raw")
        .arg(dir.join("resume.pdf"))
        .arg("-")
        .output()
        .unwrap();
    assert!(out.status.success());
    let extracted = String::from_utf8(out.stdout).unwrap();
    assert_eq!(
        extracted.split_whitespace().collect::<Vec<_>>().join(" "),
        source
    );
    let bytes = std::fs::read(dir.join("resume.pdf")).unwrap();
    assert!(resume_pdf::audit_geometry(&bytes, &plan).is_ok());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn small_caps_export_retains_original_case_and_small_annotation_links() {
    if !have_poppler() {
        eprintln!("skipping: poppler-utils is not installed");
        return;
    }
    let book = FontBook::bundled().unwrap();
    let mut title = Span::plain("Open Source ");
    title.face = Face::Bold;
    title.small_caps = true;
    let mut note = Span::plain("(Example)");
    note.face = Face::Bold;
    note.small_caps = true;
    note.small = true;
    note.link = Some("https://example.com".into());
    let doc = Document::single(Block::bullet("caps", vec![title, note], 1));
    let p = Profile::default();
    let plan = layout(&doc, &p, &book).unwrap();
    let dir = temp_dir("caps");
    let accepted = accepted(&doc, &p, &book, &plan);
    let pdf = resume_pdf::emit(&accepted, &book).unwrap();
    std::fs::write(dir.join("resume.pdf"), &pdf).unwrap();
    let out = Command::new("pdftotext")
        .arg("-raw")
        .arg(dir.join("resume.pdf"))
        .arg("-")
        .output()
        .unwrap();
    assert!(out.status.success());
    assert_eq!(
        String::from_utf8(out.stdout)
            .unwrap()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" "),
        "Open Source (Example)"
    );
    assert_eq!(resume_pdf::audit_geometry(&pdf, &plan).unwrap().1, 1);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn position_audit_rejects_a_shift_inside_a_compacted_text_run() {
    use lopdf::{content::Content, Document as Pdf, Object};

    let book = FontBook::bundled().unwrap();
    let doc = Document::single(Block::bullet(
        "position",
        vec![Span::plain("AVATAR and VAVAVA test repeated kerned pairs.")],
        2,
    ));
    let profile = Profile::default();
    let plan = layout(&doc, &profile, &book).unwrap();
    let accepted = accepted(&doc, &profile, &book, &plan);
    let bytes = resume_pdf::emit(&accepted, &book).unwrap();
    resume_pdf::audit_geometry(&bytes, &plan).unwrap();

    let mut pdf = Pdf::load_mem(&bytes).unwrap();
    let page = pdf.get_pages()[&1];
    let mut content = Content::decode(&pdf.get_page_content(page)).unwrap();
    let kern = content
        .operations
        .iter_mut()
        .find(|op| op.operator == "TJ")
        .expect("the renderer should group adjacent glyphs")
        .operands[0]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|item| matches!(item, Object::Integer(_)))
        .expect("the fixture has a kerned pair");
    *kern = Object::Integer(kern.as_i64().unwrap() + 1);
    pdf.change_page_content(page, content.encode().unwrap())
        .unwrap();
    let mut tampered = Vec::new();
    pdf.save_modern(&mut tampered).unwrap();
    let err = resume_pdf::audit_geometry(&tampered, &plan).unwrap_err();
    assert!(err.to_string().contains("origin shifted"), "{err:#}");
}
