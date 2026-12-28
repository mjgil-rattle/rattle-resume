use resume_model::*;
#[test]
fn document_block_limit_accepts_192_and_rejects_193() {
    let mut doc = Document::single(Block::bullet("b-0", vec![Span::plain("Content")], 2));
    for i in 1..192 {
        doc.blocks.push(Block::bullet(
            &format!("b-{i}"),
            vec![Span::plain("Content")],
            2,
        ));
    }
    assert!(doc.validate().is_ok());
    doc.blocks
        .push(Block::bullet("b-192", vec![Span::plain("Content")], 2));
    assert!(doc.validate().is_err());
}
#[test]
fn section_heading_requires_following_content_and_a_keep_rule() {
    let mut heading = Block::bullet("section", vec![Span::plain("Skills")], 1);
    heading.kind = Kind::Section;
    let mut doc = Document::single(heading);
    doc.blocks
        .push(Block::bullet("b", vec![Span::plain("Content")], 2));
    assert!(doc.validate().is_err());
    doc.blocks[0].keep_next = true;
    assert!(doc.validate().is_ok());
}
#[test]
fn invisible_soft_hyphen_and_zero_width_marker_are_unsupported() {
    let doc = Document::single(Block::bullet("b", vec![Span::plain("hid\u{00ad}den")], 2));
    assert!(doc.validate().is_err());
    let mut p = Profile::default();
    p.marker_width = 0;
    assert!(p.validate().is_err());
}
#[test]
fn duplicate_ids_and_invalid_utf8_break_offsets_are_rejected() {
    let b = Block::bullet("b", vec![Span::plain("café words")], 2);
    let mut doc = Document::single(b.clone());
    doc.blocks.push(b);
    assert!(doc.validate().is_err());
    doc.blocks.pop();
    doc.blocks[0].required_breaks = vec![4];
    assert!(doc.validate().is_err());
}

#[test]
fn page_groups_must_be_named_and_contiguous_in_the_source() {
    let mut doc = Document::single(Block::bullet("one", vec![Span::plain("First")], 1));
    doc.blocks[0].page_group = Some("job".into());
    let mut second = Block::bullet("two", vec![Span::plain("Second")], 1);
    second.page_group = Some("job".into());
    doc.blocks.push(second.clone());
    assert!(doc.validate().is_ok());
    doc.blocks[0].page_group = Some(String::new());
    assert!(doc.validate().is_err());
    doc.blocks[0].page_group = Some("job".into());
    doc.blocks[1].page_group = None;
    second.id = "three".into();
    doc.blocks.push(second);
    assert!(doc
        .validate()
        .unwrap_err()
        .to_string()
        .contains("contiguous"));
}

#[test]
fn margins_require_at_least_half_inch_on_all_sides() {
    let mut p = Profile::default();
    assert_eq!(p.margin, pt(36));
    assert_eq!(p.vmargin(), pt(36));
    assert!(p.validate().is_ok());

    p.margin = pt(36) - 1;
    assert!(p.validate().is_err());

    p.margin = pt(36);
    p.vertical_margin = Some(pt(16));
    assert!(p.validate().is_err());

    p.vertical_margin = Some(pt(36) - 1);
    assert!(p.validate().is_err());

    p.vertical_margin = Some(pt(36));
    assert!(p.validate().is_ok());
}
