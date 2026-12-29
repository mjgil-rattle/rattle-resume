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

fn normalize_page_marker(text: &str) -> String {
    // Poppler releases differ on whether the final line break before a page's
    // form feed is emitted ("\n\f" vs "\f").
    text.replace("\n\u{c}", "\u{c}")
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
    assert_eq!(
        normalize_page_marker(&resume_pdf::extract_pdf_bytes(&pdf).unwrap()),
        normalize_page_marker(&extracted)
    );
    assert_eq!(resume_pdf::audit_geometry(&pdf, &plan).unwrap().1, 1);
    let legacy = resume_pdf::emit_legacy(&accepted, &book).unwrap();
    assert_eq!(
        normalize_page_marker(&resume_pdf::extract_pdf_bytes(&legacy).unwrap()),
        normalize_page_marker(&extracted)
    );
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
    assert_eq!(
        normalize_page_marker(&resume_pdf::extract_pdf_bytes(&bytes).unwrap()),
        normalize_page_marker(&extracted)
    );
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
    let extracted = String::from_utf8(out.stdout).unwrap();
    assert_eq!(
        extracted.split_whitespace().collect::<Vec<_>>().join(" "),
        "Open Source (Example)"
    );
    assert_eq!(
        normalize_page_marker(&resume_pdf::extract_pdf_bytes(&pdf).unwrap()),
        normalize_page_marker(&extracted)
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
    let bytes = resume_pdf::emit_compact(&accepted, &book).unwrap();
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

fn link_annotation_count(bytes: &[u8]) -> usize {
    use lopdf::Object;
    let pdf = lopdf::Document::load_mem(bytes).unwrap();
    let mut count = 0;
    for page_id in pdf.get_pages().into_values() {
        let Ok(page) = pdf.get_dictionary(page_id) else {
            continue;
        };
        let Ok(annots) = page.get(b"Annots") else {
            continue;
        };
        if let Ok((_, Object::Array(items))) = pdf.dereference(annots) {
            count += items.len();
        }
    }
    count
}

#[test]
fn emit_is_deterministic_compact_and_tagged() {
    let book = FontBook::bundled().unwrap();
    let doc: Document =
        serde_json::from_str(include_str!("../../../examples/resume.json")).unwrap();
    let p = doc.profile.clone().unwrap();
    let plan = layout(&doc, &p, &book).unwrap();
    let accepted = accepted(&doc, &p, &book, &plan);
    let compact = resume_pdf::emit(&accepted, &book).unwrap();
    let compact_again = resume_pdf::emit(&accepted, &book).unwrap();
    assert_eq!(compact, compact_again);
    assert!(compact.starts_with(b"%PDF-1.7") || compact.starts_with(b"%PDF-1."));
    let legacy = resume_pdf::emit_legacy(&accepted, &book).unwrap();
    let legacy_again = resume_pdf::emit_legacy(&accepted, &book).unwrap();
    assert_eq!(legacy, legacy_again);
    assert!(legacy.starts_with(b"%PDF-1."));
    assert!(compact.len() <= legacy.len());
    assert_eq!(
        link_annotation_count(&compact),
        link_annotation_count(&legacy)
    );

    let pdf = lopdf::Document::load_mem(&compact).unwrap();
    let pages = pdf.get_pages();
    assert_eq!(pages.len(), plan.pages);
    let catalog = pdf.catalog().unwrap();
    assert!(
        catalog.get(b"StructTreeRoot").is_ok(),
        "PDF must carry a tag tree"
    );
    let first_page = pdf.get_dictionary(*pages.get(&1).unwrap()).unwrap();
    let media = pdf
        .dereference(first_page.get(b"MediaBox").unwrap())
        .unwrap()
        .1;
    let values: Vec<f64> = media
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_float_f64().unwrap())
        .collect();
    assert_eq!(values, vec![0.0, 0.0, 612.0, 792.0]);
}

#[test]
fn link_annotations_match_audit_and_links_survive_both_renderers() {
    let book = FontBook::bundled().unwrap();
    let mut header = vec![
        HeaderCell {
            lines: vec![vec![{
                let mut s = Span::plain("GitHub");
                s.link = Some("https://github.com/example".into());
                s
            }]],
        },
        HeaderCell {
            lines: vec![vec![Span::plain("Jane Doe")]],
        },
        HeaderCell {
            lines: vec![vec![{
                let mut s = Span::plain("Site");
                s.link = Some("https://example.dev".into());
                s
            }]],
        },
    ];
    header.truncate(3);
    while header.len() < 3 {
        header.push(HeaderCell {
            lines: vec![vec![Span::plain("Header")]],
        });
    }
    let mut link_span = Span::plain("example link");
    link_span.link = Some("https://example.com".into());
    let doc = Document {
        schema: SCHEMA,
        source_digest: None,
        profile: None,
        header,
        blocks: vec![
            Block::bullet("b", vec![Span::plain("See "), link_span], 2),
            Block::bullet("plain", vec![Span::plain("No link here")], 1),
        ],
    };
    let p = Profile::default();
    let plan = layout(&doc, &p, &book).unwrap();
    let accepted = accepted(&doc, &p, &book, &plan);
    let bytes = resume_pdf::emit(&accepted, &book).unwrap();
    let legacy = resume_pdf::emit_legacy(&accepted, &book).unwrap();
    let (clusters, links) = resume_pdf::audit_geometry(&bytes, &plan).unwrap();
    assert!(clusters > 0);
    assert_eq!(links, 3);
    assert_eq!(link_annotation_count(&bytes), 3);
    assert_eq!(link_annotation_count(&legacy), 3);
    assert_eq!(resume_pdf::audit_geometry(&legacy, &plan).unwrap().1, 3);
}

#[test]
fn multi_page_example_renders_with_headers_on_each_page() {
    if !have_poppler() {
        eprintln!("skipping: poppler-utils is not installed");
        return;
    }
    let book = FontBook::bundled().unwrap();
    let doc: Document = serde_json::from_str(include_str!("../../../examples/cv.json")).unwrap();
    let p = doc.profile.clone().unwrap();
    let plan = layout(&doc, &p, &book).unwrap();
    assert!(plan.pages > 1);
    let accepted = accepted(&doc, &p, &book, &plan);
    let bytes = resume_pdf::emit(&accepted, &book).unwrap();
    let dir = temp_dir("multipage");
    std::fs::write(dir.join("resume.pdf"), &bytes).unwrap();
    let info = Command::new("pdfinfo")
        .arg(dir.join("resume.pdf"))
        .output()
        .unwrap();
    let info_text = String::from_utf8(info.stdout).unwrap();
    assert!(info_text
        .lines()
        .any(|l| l.starts_with("Pages:") && l.trim().ends_with(&plan.pages.to_string())));
    assert!(info_text
        .lines()
        .any(|l| l.starts_with("Tagged:") && l.trim().ends_with("yes")));

    let out = Command::new("pdftotext")
        .arg("-raw")
        .arg(dir.join("resume.pdf"))
        .arg("-")
        .output()
        .unwrap();
    let extracted = String::from_utf8(out.stdout).unwrap();
    assert_eq!(
        normalize_page_marker(&resume_pdf::extract_pdf_bytes(&bytes).unwrap()),
        normalize_page_marker(&extracted)
    );
    assert!(extracted.contains("Jane Doe"));
    assert!(extracted.contains("Acme Analytics"));
    assert!(extracted.contains("Selected Projects"));
    let (clusters, links) = resume_pdf::audit_geometry(&bytes, &plan).unwrap();
    assert!(clusters > 100);
    assert!(links >= 4);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn styled_and_unicode_text_extracts_in_order() {
    if !have_poppler() {
        eprintln!("skipping: poppler-utils is not installed");
        return;
    }
    let book = FontBook::bundled().unwrap();
    let bold = Span {
        face: Face::Bold,
        ..Span::plain("Bold")
    };
    let italic = Span {
        face: Face::Italic,
        ..Span::plain("Italic")
    };
    let mut caps = Span::plain("Small Caps");
    caps.small_caps = true;
    let doc = Document::single(Block::bullet(
        "styled",
        vec![
            bold,
            Span::plain(" "),
            italic,
            Span::plain(" "),
            caps,
            Span::plain(" café e\u{0301}"),
        ],
        1,
    ));
    let p = Profile::default();
    let plan = layout(&doc, &p, &book).unwrap();
    let accepted = accepted(&doc, &p, &book, &plan);
    for bytes in [
        resume_pdf::emit(&accepted, &book).unwrap(),
        resume_pdf::emit_legacy(&accepted, &book).unwrap(),
    ] {
        let dir = temp_dir("styled");
        std::fs::write(dir.join("resume.pdf"), &bytes).unwrap();
        let out = Command::new("pdftotext")
            .arg("-raw")
            .arg(dir.join("resume.pdf"))
            .arg("-")
            .output()
            .unwrap();
        let extracted = String::from_utf8(out.stdout).unwrap();
        assert_eq!(
            normalize_page_marker(&resume_pdf::extract_pdf_bytes(&bytes).unwrap()),
            normalize_page_marker(&extracted)
        );
        assert!(
            extracted.contains("Bold Italic Small Caps"),
            "{extracted:?}"
        );
        assert!(extracted.contains("café e"), "{extracted:?}");
        assert!(resume_pdf::audit_geometry(&bytes, &plan).is_ok());
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[test]
fn audit_geometry_rejects_a_changed_plan() {
    let book = FontBook::bundled().unwrap();
    let doc = Document::single(Block::bullet(
        "b",
        vec![Span::plain("Compiler audit test")],
        1,
    ));
    let p = Profile::default();
    let plan = layout(&doc, &p, &book).unwrap();
    let accepted = accepted(&doc, &p, &book, &plan);
    let bytes = resume_pdf::emit(&accepted, &book).unwrap();
    assert!(resume_pdf::audit_geometry(&bytes, &plan).is_ok());

    let mut shifted = plan.clone();
    shifted.blocks[0].lines[0].runs[0].x += GRID;
    assert!(resume_pdf::audit_geometry(&bytes, &shifted).is_err());

    let mut missing_page = plan.clone();
    missing_page.pages = 2;
    assert!(resume_pdf::audit_geometry(&bytes, &missing_page).is_err());

    let mut extra_block = plan.clone();
    extra_block.blocks[0].lines[0].runs.clear();
    assert!(resume_pdf::audit_geometry(&bytes, &extra_block).is_err());
}

#[test]
fn decorations_and_empty_blocks_render() {
    let book = FontBook::bundled().unwrap();
    let mut doc = Document::single(Block::bullet("s", vec![Span::plain("Section")], 1));
    doc.blocks[0].kind = Kind::Section;
    doc.blocks[0].keep_next = true;
    let mut second = Block::bullet("b", vec![Span::plain("Bullet")], 1);
    second.label = vec![Span::plain("Label: ")];
    doc.blocks.push(second);
    let mut p = Profile::default();
    p.header_rule = Some(pt(58));
    p.header_rule_thickness = pt(1);
    let plan = layout(&doc, &p, &book).unwrap();
    let accepted = accepted(&doc, &p, &book, &plan);
    let bytes = resume_pdf::emit(&accepted, &book).unwrap();
    let (clusters, links) = resume_pdf::audit_geometry(&bytes, &plan).unwrap();
    assert!(clusters > 0);
    assert_eq!(links, 0);
    assert_eq!(link_annotation_count(&bytes), 0);
    let pdf = lopdf::Document::load_mem(&bytes).unwrap();
    assert_eq!(pdf.get_pages().len(), 1);
}

#[test]
fn custom_page_size_is_emitted_accurately() {
    let book = FontBook::bundled().unwrap();
    let doc = Document::single(Block::bullet("b", vec![Span::plain("A4 test")], 1));
    let mut p = Profile::default();
    p.width = pt(595);
    p.height = pt(842);
    let plan = layout(&doc, &p, &book).unwrap();
    let accepted = accepted(&doc, &p, &book, &plan);
    let bytes = resume_pdf::emit(&accepted, &book).unwrap();
    let pdf = lopdf::Document::load_mem(&bytes).unwrap();
    let page = pdf
        .get_dictionary(*pdf.get_pages().get(&1).unwrap())
        .unwrap();
    let media = pdf
        .dereference(page.get(b"MediaBox").unwrap())
        .unwrap()
        .1
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_float_f64().unwrap())
        .collect::<Vec<_>>();
    assert!((media[2] - 595.0).abs() < 0.01);
    assert!((media[3] - 842.0).abs() < 0.01);
    assert!(resume_pdf::audit_geometry(&bytes, &plan).is_ok());
}
