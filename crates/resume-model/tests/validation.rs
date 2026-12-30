use resume_model::*;

fn doc_with(blocks: Vec<Block>) -> Document {
    let mut doc = Document::single(blocks[0].clone());
    doc.blocks = blocks;
    doc
}

fn row(id: &str, text: &str, right: &str) -> Block {
    let mut b = Block::bullet(id, vec![Span::plain(text)], 1);
    b.kind = Kind::Row;
    b.right = vec![Span::plain(right)];
    b
}

fn section(id: &str, text: &str) -> Block {
    let mut b = Block::bullet(id, vec![Span::plain(text)], 1);
    b.kind = Kind::Section;
    b.keep_next = true;
    b
}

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

#[test]
fn schema_and_header_shape_are_validated() {
    let mut doc = Document::single(Block::bullet("b", vec![Span::plain("Text")], 1));
    doc.schema = SCHEMA + 1;
    assert!(doc.validate().unwrap_err().to_string().contains("schema"));
    doc.schema = 1;
    assert!(doc.validate().is_ok());
    doc.schema = SCHEMA;

    doc.header = vec![HeaderCell {
        lines: vec![vec![Span::plain("Only one cell")]],
    }];
    assert!(doc.validate().is_err());

    doc.header = (0..3)
        .map(|i| HeaderCell {
            lines: vec![vec![Span::plain(&format!("Header {i}"))]],
        })
        .collect();
    assert!(doc.validate().is_ok());

    doc.header[0].lines.clear();
    assert!(doc.validate().is_err());

    doc.header[0].lines = (0..4)
        .map(|i| vec![Span::plain(&format!("L{i}"))])
        .collect();
    assert!(doc.validate().is_err());

    doc.header[0].lines = vec![vec![Span::plain("")]];
    assert!(doc.validate().is_err());
}

#[test]
fn block_kind_specific_fields_are_validated() {
    let mut labelled = Block::bullet("label-on-row", vec![Span::plain("Title")], 1);
    labelled.kind = Kind::Row;
    labelled.label = vec![Span::plain("Label")];
    labelled.right = vec![Span::plain("2024")];
    assert!(doc_with(vec![labelled])
        .validate()
        .unwrap_err()
        .to_string()
        .contains("labels require bullets"));

    let mut right_on_bullet = Block::bullet("right-on-bullet", vec![Span::plain("Text")], 1);
    right_on_bullet.right = vec![Span::plain("Right")];
    assert!(doc_with(vec![right_on_bullet])
        .validate()
        .unwrap_err()
        .to_string()
        .contains("right field requires a row"));

    let mut empty_right = Block::bullet("empty-right", vec![Span::plain("Text")], 1);
    empty_right.kind = Kind::Row;
    assert!(doc_with(vec![empty_right]).validate().is_err());

    let bullet = Block::bullet("three-line-bullet", vec![Span::plain("Text")], 3);
    assert!(doc_with(vec![bullet]).validate().is_err());

    let mut zero_lines = Block::bullet("zero-lines", vec![Span::plain("Text")], 0);
    zero_lines.min_lines = 0;
    assert!(doc_with(vec![zero_lines]).validate().is_err());

    let mut too_many_lines = Block::bullet("many-lines", vec![Span::plain("Text")], 9);
    assert!(doc_with(vec![too_many_lines.clone()]).validate().is_err());

    too_many_lines.kind = Kind::Paragraph;
    too_many_lines.max_lines = 8;
    assert!(doc_with(vec![too_many_lines]).validate().is_ok());

    let last_keep = Block::bullet("last-keep", vec![Span::plain("Text")], 1);
    let mut keep = last_keep.clone();
    keep.keep_next = true;
    assert!(doc_with(vec![keep]).validate().is_err());
}

#[test]
fn text_and_links_are_normalized_and_character_checked() {
    for bad in [
        Block::bullet("leading", vec![Span::plain(" leading")], 1),
        Block::bullet("trailing", vec![Span::plain("trailing ")], 1),
        Block::bullet("double", vec![Span::plain("double  space")], 1),
    ] {
        assert!(doc_with(vec![bad]).validate().is_err());
    }

    let empty = Block::bullet("empty", vec![Span::plain("   ")], 1);
    assert!(doc_with(vec![empty]).validate().is_err());

    let newline = Block::bullet("newline", vec![Span::plain("line\nbreak")], 1);
    assert!(doc_with(vec![newline]).validate().is_err());

    let nbhyphen = Block::bullet("soft", vec![Span::plain("in\u{00ad}visible")], 1);
    assert!(doc_with(vec![nbhyphen]).validate().is_err());

    let nbsp = Block::bullet("nbsp", vec![Span::plain("non\u{00a0}breaking")], 1);
    assert!(doc_with(vec![nbsp]).validate().is_err());

    let allowed = Block::bullet(
        "allowed",
        vec![Span::plain("caf\u{00e9} e\u{0301} “quotes” – —")],
        1,
    );
    assert!(doc_with(vec![allowed]).validate().is_ok());

    let mut good_link = Block::bullet("link", vec![Span::plain("Link")], 1);
    good_link.spans[0].link = Some("https://example.com".into());
    assert!(doc_with(vec![good_link]).validate().is_ok());

    for link in [
        "ftp://example.com",
        "example.com",
        "mailto:user@example.invalid\ntrailer",
    ] {
        let mut b = Block::bullet("bad-link", vec![Span::plain("Link")], 1);
        b.spans[0].link = Some(link.into());
        assert!(doc_with(vec![b]).validate().is_err(), "{link}");
    }

    let mut mailto = Block::bullet("mailto", vec![Span::plain("Mail")], 1);
    mailto.spans[0].link = Some("mailto:user@example.invalid".into());
    assert!(doc_with(vec![mailto]).validate().is_ok());
}

#[test]
fn required_breaks_must_be_sorted_interior_spaces() {
    let mut b = Block::bullet("breaks", vec![Span::plain("one two three")], 2);
    b.required_breaks = vec![3];
    assert!(doc_with(vec![b.clone()]).validate().is_ok());

    b.required_breaks = vec![7, 3];
    assert!(doc_with(vec![b.clone()])
        .validate()
        .unwrap_err()
        .to_string()
        .contains("sorted"));

    b.required_breaks = vec![0];
    assert!(doc_with(vec![b.clone()]).validate().is_err());

    b.required_breaks = vec![4];
    assert!(doc_with(vec![b.clone()]).validate().is_err());

    b.required_breaks = vec![2];
    assert!(doc_with(vec![b]).validate().is_err());

    let mut multi = Block::bullet("multi", vec![Span::plain("a é b")], 2);
    multi.required_breaks = vec![1];
    assert!(doc_with(vec![multi.clone()]).validate().is_ok());
    multi.required_breaks = vec![2];
    assert!(doc_with(vec![multi]).validate().is_err());
}

#[test]
fn page_group_names_are_bounded_and_contiguous() {
    let mut doc = doc_with(vec![
        Block::bullet("a", vec![Span::plain("A")], 1),
        Block::bullet("b", vec![Span::plain("B")], 1),
    ]);
    for bad in ["-lead", "_lead", "has space", "unicode-é", &"x".repeat(129)] {
        doc.blocks[0].page_group = Some(bad.into());
        assert!(doc.validate().is_err(), "{bad}");
    }
    doc.blocks[0].page_group = Some("job_1-ok".into());
    doc.blocks[1].page_group = Some("job_1-ok".into());
    assert!(doc.validate().is_ok());

    doc.blocks[1].page_group = None;
    let mut third = Block::bullet("c", vec![Span::plain("C")], 1);
    third.page_group = Some("job_1-ok".into());
    doc.blocks.push(third);
    assert!(doc.validate().is_err());
}

#[test]
fn block_spacing_is_bounded() {
    let mut b = Block::bullet("spacing", vec![Span::plain("Text")], 1);
    b.space_after = pt(144);
    assert!(doc_with(vec![b.clone()]).validate().is_ok());
    b.space_after = -1;
    assert!(doc_with(vec![b.clone()]).validate().is_err());
    b.space_after = pt(144) + 1;
    assert!(doc_with(vec![b]).validate().is_err());
}

#[test]
fn profile_schema_pages_and_dimensions_are_bounded() {
    let mut p = Profile::default();
    assert!(p.validate().is_ok());
    p.schema = SCHEMA + 1;
    assert!(p.validate().is_err());
    p.schema = 1;
    assert!(p.validate().is_ok());
    p.schema = SCHEMA;

    p.max_pages = 0;
    assert!(p.validate().is_err());
    p.max_pages = 20;
    assert!(p.validate().is_ok());
    p.max_pages = 21;
    assert!(p.validate().is_err());
    p.max_pages = 1;

    p.width = pt(144) - 1;
    assert!(p.validate().is_err());
    p.width = pt(1440) + 1;
    assert!(p.validate().is_err());
    p.width = pt(612);
    p.height = pt(143);
    assert!(p.validate().is_err());
    p.height = pt(792);

    p.margin = pt(36);
    p.width = pt(60);
    assert!(p.validate().is_err());
}

#[test]
fn profile_typography_spacing_and_inset_bounds_are_checked() {
    let mut p = Profile::default();
    for (name, value) in [("body_size", pt(9)), ("body_size", pt(25))] {
        let mut q = p.clone();
        match name {
            "body_size" => q.body_size = value,
            _ => unreachable!(),
        }
        assert!(q.validate().is_err());
    }

    p.body_size = pt(12);
    p.heading_size = pt(10);
    assert!(p.validate().is_err());
    p.heading_size = pt(12);
    p.heading_size = pt(37);
    assert!(p.validate().is_err());
    p.heading_size = pt(12);
    p.leading = pt(11);
    assert!(p.validate().is_err());
    p.leading = pt(49);
    assert!(p.validate().is_err());
    p.leading = pt(12);

    for field in [
        "block_gap",
        "paragraph_gap",
        "section_tail",
        "left_inset",
        "right_inset",
        "rule_offset",
        "rule_thickness",
        "header_rule_thickness",
        "section_gap",
        "row_gap",
        "header_height",
        "indent",
        "marker_gap",
        "label_gap",
    ] {
        let mut q = p.clone();
        match field {
            "block_gap" => q.block_gap = pt(145),
            "paragraph_gap" => q.paragraph_gap = pt(145),
            "section_tail" => q.section_tail = pt(145),
            "left_inset" => q.left_inset = pt(145),
            "right_inset" => q.right_inset = pt(145),
            "rule_offset" => q.rule_offset = pt(145),
            "rule_thickness" => q.rule_thickness = pt(145),
            "header_rule_thickness" => q.header_rule_thickness = pt(145),
            "section_gap" => q.section_gap = pt(145),
            "row_gap" => q.row_gap = pt(145),
            "header_height" => q.header_height = pt(145),
            "indent" => q.indent = pt(145),
            "marker_gap" => q.marker_gap = pt(145),
            "label_gap" => q.label_gap = pt(145),
            _ => unreachable!(),
        }
        assert!(q.validate().is_err(), "{field}");
    }

    let mut q = p.clone();
    q.marker_width = pt(9);
    assert!(q.validate().is_err());
    q.marker_width = pt(1);
    assert!(q.validate().is_ok());
    q.marker_width = pt(8);
    assert!(q.validate().is_ok());

    let mut q = p.clone();
    q.header_leading = pt(9);
    assert!(q.validate().is_err());
    q.header_leading = pt(49);
    assert!(q.validate().is_err());
    q.header_leading = p.body_size;
    assert!(q.validate().is_ok());

    let mut q = p.clone();
    q.left_inset = pt(144);
    q.right_inset = pt(144);
    q.width = pt(612);
    assert!(q.validate().is_ok());
    q.width = pt(144);
    q.margin = pt(36);
    q.left_inset = pt(72);
    assert!(q.validate().is_err());

    let mut q = p.clone();
    q.vertical_margin = Some(pt(35));
    assert!(q.validate().is_err());
    q.vertical_margin = Some(pt(145));
    assert!(q.validate().is_err());
    q.vertical_margin = Some(pt(144));
    assert!(q.validate().is_ok());

    for set in 0..4 {
        let mut q = p.clone();
        match set {
            0 => q.line_ascent = Some(pt(145)),
            1 => q.line_descent = Some(pt(145)),
            2 => q.header_baseline = Some(pt(145)),
            3 => q.header_rule = Some(pt(145)),
            _ => unreachable!(),
        }
        assert!(q.validate().is_err());
    }
}

#[test]
fn profile_helpers_apply_defaults_and_headers() {
    let p = Profile::default();
    assert_eq!(p.edge_left(), pt(36));
    assert_eq!(p.edge_right(), pt(612) - pt(36));
    assert_eq!(p.vmargin(), pt(36));
    assert_eq!(p.header_y(), pt(52));
    assert_eq!(p.ascent(pt(10)), pt(10));
    assert_eq!(p.descent(pt(10)), pt(3));
    assert_eq!(p.body_top(false, 0), pt(36));
    assert_eq!(p.body_top(true, 0), pt(36) + p.header_height);
    assert_eq!(p.body_top(true, 3), pt(36) + p.header_height);

    let mut q = p.clone();
    q.repeat_header = false;
    assert_eq!(q.body_top(true, 3), pt(36));
    q.vertical_margin = Some(pt(40));
    q.header_baseline = Some(pt(55));
    q.line_ascent = Some(pt(11));
    q.line_descent = Some(pt(4));
    assert_eq!(q.vmargin(), pt(40));
    assert_eq!(q.header_y(), pt(55));
    assert_eq!(q.ascent(pt(20)), pt(11));
    assert_eq!(q.descent(pt(20)), pt(4));
}

#[test]
fn canonical_serialization_and_revision_track_inputs() {
    let doc = Document::single(Block::bullet("b", vec![Span::plain("Stable text")], 2));
    let p = Profile::default();
    let fonts = vec!["a".repeat(64), "b".repeat(64), "c".repeat(64)];
    let a = canonical(&doc).unwrap();
    let b = canonical(&doc).unwrap();
    assert_eq!(a, b);
    let round: Document = serde_json::from_slice(&a).unwrap();
    assert_eq!(round, doc);

    let r1 = revision(&doc, &p, &fonts).unwrap();
    let r2 = revision(&doc, &p, &fonts).unwrap();
    assert_eq!(r1, r2);
    assert_eq!(r1.len(), 64);

    let mut doc2 = doc.clone();
    doc2.blocks[0].spans[0].text.push('!');
    assert_ne!(revision(&doc2, &p, &fonts).unwrap(), r1);

    let mut p2 = p.clone();
    p2.max_pages = 2;
    assert_ne!(revision(&doc, &p2, &fonts).unwrap(), r1);

    let mut fonts2 = fonts.clone();
    fonts2[0] = "d".repeat(64);
    assert_ne!(revision(&doc, &p, &fonts2).unwrap(), r1);
}

#[test]
fn constructors_text_and_rect_helpers_work() {
    let plain = Span::plain("plain");
    assert_eq!(plain.face, Face::Regular);
    assert_eq!(plain.link, None);
    assert!(!plain.small && !plain.small_caps);
    let italic = Span::italic("italic");
    assert_eq!(italic.face, Face::Italic);
    assert_eq!(text(&[plain, italic]), "plainitalic");

    let block = Block::bullet("b", vec![Span::plain("text")], 2);
    assert_eq!(block.kind, Kind::Bullet);
    assert_eq!(block.min_lines, 1);
    assert!(!block.keep_next);
    assert_eq!(block.space_after, 0);

    let outer = Rect {
        left: 0,
        top: 0,
        right: 100,
        bottom: 100,
    };
    assert!(outer.contains(Rect {
        left: 10,
        top: 10,
        right: 90,
        bottom: 90,
    }));
    assert!(!outer.contains(Rect {
        left: 10,
        top: 10,
        right: 101,
        bottom: 90,
    }));

    assert_eq!(Face::Regular.index(), 0);
    assert_eq!(Face::Bold.index(), 1);
    assert_eq!(Face::Italic.index(), 2);
}

#[test]
fn document_single_has_no_header_and_one_block() {
    let doc = Document::single(Block::bullet("b", vec![Span::plain("Text")], 1));
    assert_eq!(doc.schema, SCHEMA);
    assert!(doc.header.is_empty());
    assert_eq!(doc.blocks.len(), 1);
    assert!(doc.source_digest.is_none());
    assert!(doc.profile.is_none());
}

#[test]
fn row_and_section_helpers_validate_as_expected() {
    let mut doc = doc_with(vec![
        section("s", "Work"),
        row("r", "Acme", "Example City"),
        Block::bullet("b", vec![Span::plain("A bullet")], 2),
    ]);
    assert!(doc.validate().is_ok());
    doc.blocks[0].keep_next = false;
    assert!(doc.validate().is_err());
}

fn layout_doc(ids: &[&str]) -> Document {
    let mut doc = Document::single(Block::bullet(ids[0], vec![Span::plain("Body text")], 1));
    doc.blocks.clear();
    for id in ids {
        doc.blocks
            .push(Block::bullet(id, vec![Span::plain("Body text")], 1));
    }
    doc.schema = SCHEMA;
    doc
}

#[test]
fn layout_tree_accepts_a_valid_two_column_tree() {
    let mut doc = layout_doc(&["skills", "education", "work"]);
    doc.layout = Some(two_columns(
        &["skills"],
        &["education", "work"],
        &[32, 68],
        pt(14),
        Flow::Synchronized,
    ));
    assert!(doc.validate().is_ok());
    // A layout tree is only legal in schema 2.
    doc.schema = 1;
    assert!(doc.validate().unwrap_err().to_string().contains("schema 2"));
    doc.schema = SCHEMA;
    assert!(doc.validate().is_ok());
}

#[test]
fn layout_tree_rejects_unknown_ids_missing_ids_and_duplicates() {
    let mut doc = layout_doc(&["a", "b"]);
    // id order must equal document order
    doc.layout = Some(two_columns(
        &["b"],
        &["a"],
        &[50, 50],
        0,
        Flow::Synchronized,
    ));
    assert!(doc
        .validate()
        .unwrap_err()
        .to_string()
        .contains("document order"));
    // unknown id
    doc.layout = Some(two_columns(
        &["a"],
        &["b", "zzz"],
        &[50, 50],
        0,
        Flow::Synchronized,
    ));
    assert!(doc
        .validate()
        .unwrap_err()
        .to_string()
        .contains("unknown block id"));
    // a block in two leaves
    doc.layout = Some(two_columns(
        &["a"],
        &["a", "b"],
        &[50, 50],
        0,
        Flow::Synchronized,
    ));
    assert!(doc
        .validate()
        .unwrap_err()
        .to_string()
        .contains("two leaves"));
    // a missing block
    doc.layout = Some(two_columns(&["a"], &[], &[50, 50], 0, Flow::Synchronized));
    assert!(doc.validate().is_err());
}

#[test]
fn layout_tree_rejects_bad_column_fields_and_names() {
    let mut doc = layout_doc(&["a", "b"]);
    // widths must match children
    let mut tree = two_columns(&["a"], &["b"], &[50, 50], 0, Flow::Synchronized);
    tree.children[0].widths = Some(vec![100]);
    doc.layout = Some(tree);
    assert!(doc.validate().unwrap_err().to_string().contains("widths"));

    // zero weight
    let mut tree = two_columns(&["a"], &["b"], &[50, 50], 0, Flow::Synchronized);
    tree.children[0].widths = Some(vec![0, 100]);
    doc.layout = Some(tree);
    assert!(doc.validate().unwrap_err().to_string().contains("positive"));

    // duplicate names
    let mut tree = two_columns(&["a"], &["b"], &[50, 50], 0, Flow::Synchronized);
    tree.children[0].children[1].name = Some("sidebar".into());
    doc.layout = Some(tree);
    assert!(doc
        .validate()
        .unwrap_err()
        .to_string()
        .contains("duplicate region name"));

    // gutter out of bounds
    let mut tree = two_columns(&["a"], &["b"], &[50, 50], pt(200), Flow::Synchronized);
    doc.layout = Some(tree.clone());
    assert!(doc.validate().unwrap_err().to_string().contains("gutter"));
    tree.children[0].gutter = Some(0);
    doc.layout = Some(tree);
    assert!(doc.validate().is_ok());

    // the duplicate-name child is named "main"; renamed, the tree is valid
    let mut tree = two_columns(&["a"], &["b"], &[50, 50], 0, Flow::Synchronized);
    tree.children[0].children[0].children[0].ids = vec!["a".into()];
    doc.layout = Some(tree.clone());
    assert!(doc.validate().is_ok());

    // a blocks leaf must carry ids, and only a leaf may carry them
    let mut tree = two_columns(&["a"], &["b"], &[50, 50], 0, Flow::Synchronized);
    tree.children[0].children[0].children[0].ids.clear();
    doc.layout = Some(tree);
    assert!(doc.validate().unwrap_err().to_string().contains("ids"));
}

#[test]
fn layout_tree_rejects_deep_and_unknown_fields() {
    let mut doc = layout_doc(&["a"]);
    let mut node = LayoutNode::leaf(&["a"]);
    for _ in 0..9 {
        node = LayoutNode {
            kind: NodeKind::Stack,
            children: vec![node],
            ..LayoutNode::default()
        };
    }
    doc.layout = Some(node);
    assert!(doc.validate().unwrap_err().to_string().contains("deeper"));

    let json = r#"{"kind":"stack","children":[{"kind":"blocks","ids":["a"],"bogus":1}]}"#;
    let parsed: Result<LayoutNode, _> = serde_json::from_str(json);
    assert!(parsed.is_err(), "unknown layout fields must be rejected");
}

#[test]
fn theme_fixtures_all_validate_against_schema_v2() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let dir = root.join("examples/themes");
    let names = [
        "academic",
        "classic",
        "compact",
        "deedy",
        "engineering",
        "modern-deedy",
        "moderncv",
        "sb2nov",
        "sidebar",
    ];
    for name in names {
        let path = dir.join(format!("{name}.json"));
        let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{path:?}: {e}"));
        let doc: Document =
            serde_json::from_slice(&bytes).unwrap_or_else(|e| panic!("{name}: {e}"));
        doc.validate().unwrap_or_else(|e| panic!("{name}: {e}"));
        // Each theme carries a schema v2 region tree.
        assert_eq!(doc.schema, SCHEMA, "{name}: schema");
        assert!(doc.layout.is_some(), "{name}: layout tree");
    }
}
