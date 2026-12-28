use resume_fonts::FontBook;
use resume_layout::layout;
use resume_model::*;

fn book() -> FontBook {
    FontBook::bundled().unwrap()
}
fn bullet(text: &str) -> Block {
    Block::bullet("b1", vec![Span::plain(text)], 2)
}

#[test]
fn ordinary_bullet_wraps_with_a_hanging_origin() {
    let doc = Document::single(bullet("Implemented the second version of software using React, Redux, TypeScript, Node.js, MySQL, and AWS"));
    let mut p = Profile::default();
    p.width = pt(330);
    let plan = layout(&doc, &p, &book()).unwrap();
    let lines = &plan.blocks[0].lines;
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0].origin_x, lines[1].origin_x);
    assert_eq!(plan.blocks[0].markers.len(), 1);
}

#[test]
fn labeled_continuation_starts_after_label() {
    let mut b =
        bullet("Nginx, Redis, AWS, MongoDB, Hive, Kubernetes Elasticsearch, PostgreSQL, SQLite");
    b.label = vec![Span::italic("Web Architecture"), Span::plain(": ")];
    b.required_breaks = vec![text(&b.spans).find(" Elasticsearch").unwrap()];
    let doc = Document::single(b);
    let plan = layout(&doc, &Profile::default(), &book()).unwrap();
    let b = &plan.blocks[0];
    assert_eq!(b.lines.len(), 2);
    assert!(b.lines[1].origin_x > b.region.left);
    assert_eq!(b.lines[0].origin_x, b.lines[1].origin_x);
}

#[test]
fn page_budget_failure_never_shrinks_or_drops_content() {
    let mut doc = Document::single(bullet("A complete bullet"));
    for n in 2..92 {
        let mut b = bullet("A complete bullet");
        b.id = format!("b{n}");
        doc.blocks.push(b);
    }
    let error = layout(&doc, &Profile::default(), &book())
        .unwrap_err()
        .to_string();
    assert!(error.contains("page budget"), "{error}");
}

#[test]
fn an_entry_taller_than_one_page_is_rejected_instead_of_split() {
    let mut doc = Document::single(bullet("Complete entry line"));
    for i in 2..=8 {
        let mut b = bullet("Complete entry line");
        b.id = format!("line-{i}");
        doc.blocks.push(b);
    }
    for b in &mut doc.blocks {
        b.page_group = Some("oversized-job".into());
    }
    let mut p = Profile::default();
    p.height = pt(144);
    p.max_pages = 8;
    let error = layout(&doc, &p, &book()).unwrap_err().to_string();
    assert!(error.contains("taller than usable page"), "{error}");
}

#[test]
fn overlong_token_is_a_diagnostic() {
    let doc = Document::single(bullet(&"unbreakable".repeat(80)));
    let error = layout(&doc, &Profile::default(), &book())
        .unwrap_err()
        .to_string();
    assert!(error.contains("b1"));
}

#[test]
fn right_aligned_dates_reserve_italic_ink_overhang() {
    let mut b = bullet("M.S. in Computer Science (in progress)");
    b.kind = Kind::Row;
    b.max_lines = 1;
    b.right = vec![Span::italic("September 2020 – May 2022")];
    let doc = Document::single(b);
    let p = Profile::default();
    let plan = layout(&doc, &p, &book()).unwrap();
    for r in &plan.blocks[0].right {
        assert!(resume_fonts::run_bounds(r).all(|b| b.right <= p.width - p.margin));
    }
}

#[test]
fn indented_compact_row_uses_its_allocated_region_for_ink_fit() {
    let mut b =
        bullet("Example High School | Example City, USA | Aug 2008 – May 2012 | GPA 3.9 – 4.0");
    b.kind = Kind::Compact;
    b.max_lines = 1;
    b.spans[0].face = Face::Bold;
    let doc = Document::single(b);
    let plan = layout(&doc, &Profile::default(), &book()).unwrap();
    for r in &plan.blocks[0].lines[0].runs {
        assert!(resume_fonts::run_bounds(r).all(|v| plan.blocks[0].region.contains(v)));
    }
}

#[test]
fn line_spacing_must_separate_visible_ink() {
    let mut b = bullet("gggg ÉÉÉÉ");
    b.required_breaks = vec![4];
    let mut p = Profile::default();
    p.leading = pt(10);
    assert!(layout(&Document::single(b), &p, &book()).is_err());
}

#[test]
fn default_profile_does_not_add_paragraph_gaps_between_resume_rows() {
    let mut doc = Document::single(bullet("First row"));
    let mut next = bullet("Second row");
    next.id = "second".into();
    doc.blocks.push(next);
    let plan = layout(&doc, &Profile::default(), &book()).unwrap();
    let delta = plan.blocks[1].lines[0].baseline - plan.blocks[0].lines[0].baseline;
    assert!(
        delta <= pt(13),
        "ordinary row baseline step is {} pt",
        delta as f64 / GRID as f64
    );
}

#[test]
fn example_resume_fits_one_page_without_shrinking() {
    let doc: Document =
        serde_json::from_str(include_str!("../../../examples/resume.json")).unwrap();
    doc.validate().unwrap();
    let p = Profile::default();
    let plan = layout(&doc, &p, &book()).unwrap();
    assert_eq!(plan.pages, 1);
    assert_eq!(plan.blocks.len(), doc.blocks.len());
    assert_eq!(plan.header.len(), 9);
    assert_eq!(
        plan.blocks.iter().map(|b| b.markers.len()).sum::<usize>(),
        doc.blocks.iter().filter(|b| b.kind == Kind::Bullet).count()
    );
    assert_eq!(p.body_size, pt(10));
    assert_eq!(p.margin, pt(36));
    assert_eq!(p.leading, pt(12));
    assert!(plan
        .blocks
        .iter()
        .flat_map(|b| &b.lines)
        .flat_map(|l| &l.runs)
        .all(|r| if r.shape.small {
            r.shape.size == pt(8)
        } else {
            r.shape.size >= pt(10)
        }));
    assert!(plan.blocks.last().unwrap().region.bottom <= p.height - p.margin);
}

#[test]
fn example_cv_paginates_and_keeps_entries_together() {
    let doc: Document = serde_json::from_str(include_str!("../../../examples/cv.json")).unwrap();
    doc.validate().unwrap();
    let p = doc.profile.clone().unwrap();
    let plan = layout(&doc, &p, &book()).unwrap();
    assert!(plan.pages > 1, "the CV example must exercise page breaks");
    let mut pages_by_group =
        std::collections::BTreeMap::<String, std::collections::BTreeSet<usize>>::new();
    for (spec, placed) in doc.blocks.iter().zip(&plan.blocks) {
        if let Some(group) = &spec.page_group {
            pages_by_group
                .entry(group.clone())
                .or_default()
                .insert(placed.page);
        }
    }
    for (group, pages) in pages_by_group {
        assert_eq!(pages.len(), 1, "page group {group} split across pages");
    }
    assert!(plan.pages <= p.max_pages);
}

#[test]
fn real_small_caps_preserve_text_case_size_and_normal_shape_cache() {
    let book = book();
    for face in [Face::Regular, Face::Bold, Face::Italic] {
        let span: Span = serde_json::from_value(
            serde_json::json!({"text":"Education","face":face,"small_caps":true}),
        )
        .unwrap();
        let normal = book.shape("Education", face, pt(12), None).unwrap();
        let caps = book
            .runs(&[span], pt(12), pt(40), pt(50))
            .unwrap()
            .remove(0)
            .shape;
        assert_eq!(caps.text, normal.text);
        assert_eq!(caps.size, normal.size);
        assert_eq!(
            caps.glyphs[0].id, normal.glyphs[0].id,
            "full uppercase must stay full uppercase"
        );
        assert_ne!(
            caps.glyphs[1].id, normal.glyphs[1].id,
            "lowercase must select real small-cap glyphs"
        );
        let upper = book.shape("EDUCATION", face, pt(12), None).unwrap();
        assert_ne!(
            caps.glyphs[1].id, upper.glyphs[1].id,
            "small caps must not be substituted full capitals"
        );
        assert!(caps.glyphs[1].bounds.unwrap().top > upper.glyphs[1].bounds.unwrap().top);
        assert_eq!(book.shape("Education", face, pt(12), None).unwrap(), normal);
    }
}
