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

fn header() -> Vec<HeaderCell> {
    vec![
        HeaderCell {
            lines: vec![
                vec![Span::plain("GitHub")],
                vec![Span::plain("LinkedIn")],
                vec![Span::plain("example.dev")],
            ],
        },
        HeaderCell {
            lines: vec![
                vec![Span::plain("Jane Doe")],
                vec![Span::plain("Engineer")],
                vec![Span::plain("jane@example.invalid")],
            ],
        },
        HeaderCell {
            lines: vec![
                vec![Span::plain("Example City")],
                vec![Span::plain("Remote")],
                vec![Span::plain("Available")],
            ],
        },
    ]
}

#[test]
fn slice_spans_preserves_style_links_and_utf8_boundaries() {
    let mut link = Span::plain("café ");
    link.link = Some("https://example.com".into());
    link.face = Face::Bold;
    let mut small = Span::plain("note");
    small.small = true;
    small.small_caps = true;
    let spans = vec![link, small];
    let joined = text(&spans);
    assert_eq!(joined, "café note");
    let slice = resume_layout::slice_spans(&spans, 3, 8);
    assert_eq!(text(&slice), "é no");
    assert_eq!(slice[0].face, Face::Bold);
    assert_eq!(slice[0].link.as_deref(), Some("https://example.com"));
    assert!(slice.last().unwrap().small);
    assert!(slice.last().unwrap().small_caps);
    assert_eq!(
        text(&resume_layout::slice_spans(&spans, 0, joined.len())),
        joined
    );
    assert!(resume_layout::slice_spans(&spans, 5, 5).is_empty());
}

#[test]
fn layout_is_deterministic_and_revision_tracks_inputs() {
    let doc: Document =
        serde_json::from_str(include_str!("../../../examples/resume.json")).unwrap();
    let p = doc.profile.clone().unwrap();
    let book = book();
    let a = layout(&doc, &p, &book).unwrap();
    let b = layout(&doc, &p, &book).unwrap();
    assert_eq!(a, b);
    assert_eq!(a.fonts, book.hashes());
    assert_eq!(a.revision, revision(&doc, &p, &book.hashes()).unwrap());

    let mut p2 = p.clone();
    p2.max_pages = 2;
    let c = layout(&doc, &p2, &book).unwrap();
    assert_ne!(a.revision, c.revision);
}

#[test]
fn header_lines_are_positioned_inside_reserved_cells() {
    let doc = Document {
        schema: SCHEMA,
        source_digest: None,
        profile: None,
        header: header(),
        blocks: vec![Block::bullet("b", vec![Span::plain("Body")], 1)],
        layout: None,
        decorations: vec![],
    };
    let p = Profile::default();
    let plan = layout(&doc, &p, &book()).unwrap();
    assert_eq!(plan.pages, 1);
    assert_eq!(plan.header.len(), 9);
    for h in &plan.header {
        assert_eq!(h.page, 0);
        assert_eq!(h.region.top, p.vmargin());
        assert_eq!(h.region.bottom, p.vmargin() + p.header_height);
        let fraction = match h.cell {
            0 => 0,
            1 => 23,
            _ => 77,
        };
        assert_eq!(
            h.region.left,
            p.edge_left() + (p.edge_right() - p.edge_left()) * fraction / 100
        );
        assert!(resume_fonts::fits(&h.runs, h.region.left, h.region.right));
        assert!(h
            .runs
            .iter()
            .all(|r| r.y == p.header_y() + h.line as i64 * p.header_leading));
        assert!(h.rules.is_empty());
    }
    let mut repeated = doc.clone();
    repeated
        .blocks
        .push(Block::bullet("b2", vec![Span::plain("Second page")], 1));
    let mut p2 = p.clone();
    p2.max_pages = 2;
    p2.height = pt(144);
    p2.header_height = pt(48);
    p2.vertical_margin = Some(pt(36));
    let plan2 = layout(&repeated, &p2, &book()).unwrap();
    assert!(plan2.pages >= 2);
    assert_eq!(plan2.header.len(), 9 * plan2.pages);

    let mut no_repeat = p2.clone();
    no_repeat.repeat_header = false;
    let plan3 = layout(&repeated, &no_repeat, &book()).unwrap();
    assert_eq!(plan3.header.len(), 9);
    assert!(plan3.header.iter().all(|h| h.page == 0));
}

#[test]
fn header_rule_and_overflow_diagnostics_follow_profile() {
    let mut p = Profile::default();
    p.header_rule = Some(pt(60));
    p.header_rule_thickness = pt(1);
    let mut header = header();
    header[0].lines[0] = vec![Span::plain("GitHub")];
    let doc = Document {
        schema: SCHEMA,
        source_digest: None,
        profile: None,
        header,
        blocks: vec![Block::bullet("b", vec![Span::plain("Body")], 1)],
        layout: None,
        decorations: vec![],
    };
    let plan = layout(&doc, &p, &book()).unwrap();
    let rule = &plan
        .header
        .iter()
        .find(|h| h.cell == 0 && h.line == 0)
        .unwrap()
        .rules;
    assert_eq!(rule.len(), 1);
    assert_eq!(rule[0].rect.left, p.edge_left());
    assert_eq!(rule[0].rect.right, p.edge_right());
    assert_eq!(rule[0].rect.top, pt(60) - pt(1) / 2);
    assert_eq!(rule[0].rect.bottom, rule[0].rect.top + pt(1));

    let mut wide = doc.header.clone();
    wide[1].lines[0] = vec![Span::plain(&"Wide ".repeat(40))];
    let mut overflow_doc = doc.clone();
    overflow_doc.header = wide;
    let err = layout(&overflow_doc, &Profile::default(), &book())
        .unwrap_err()
        .to_string();
    assert!(err.contains("header cell 1 line 0"), "{err}");
}

#[test]
fn section_rules_spacing_and_paragraph_gaps_match_profile() {
    let mut doc = Document::single(Block::bullet("s", vec![Span::plain("Section")], 1));
    doc.blocks[0].kind = Kind::Section;
    doc.blocks[0].keep_next = true;
    doc.blocks[0].space_after = pt(3);
    let mut row = Block::bullet("r", vec![Span::plain("Row")], 1);
    row.paragraph_before = true;
    doc.blocks.push(row);
    let mut p = Profile::default();
    p.section_tail = pt(5);
    p.paragraph_gap = pt(4);
    p.section_gap = pt(6);
    p.rule_offset = pt(2);
    p.rule_thickness = pt(1);
    let plan = layout(&doc, &p, &book()).unwrap();
    let section = &plan.blocks[0];
    assert_eq!(section.rules.len(), 1);
    let rule = section.rules[0].rect;
    assert_eq!(rule.left, p.edge_left());
    assert_eq!(rule.right, p.edge_right());
    assert_eq!(rule.bottom - rule.top, pt(1));
    let last_baseline = section.lines.last().unwrap().baseline;
    assert_eq!(rule.top, last_baseline + pt(2));
    assert_eq!(
        section.region.bottom,
        last_baseline + p.descent(p.heading_size) + p.block_gap + p.section_tail + pt(3)
    );
    let row = &plan.blocks[1];
    assert_eq!(row.rules.len(), 0);
    assert_eq!(
        row.lines[0].baseline - section.region.bottom,
        p.ascent(p.body_size) + pt(4)
    );
}

#[test]
fn bullet_markers_labels_and_hanging_origins_follow_layout() {
    let mut b = Block::bullet(
        "b",
        vec![Span::plain(
            "alpha beta gamma delta epsilon zeta eta theta iota kappa",
        )],
        2,
    );
    b.label = vec![Span::italic("Label"), Span::plain(": ")];
    b.required_breaks = vec![text(&b.spans).find(" epsilon").unwrap()];
    let doc = Document::single(b);
    let p = Profile::default();
    let plan = layout(&doc, &p, &book()).unwrap();
    let block = &plan.blocks[0];
    assert_eq!(block.lines.len(), 2);
    assert_eq!(block.markers.len(), 1);
    let marker = &block.markers[0];
    assert!(marker.circle);
    assert_eq!(marker.rect.left, p.margin + p.indent);
    assert_eq!(marker.rect.right - marker.rect.left, p.marker_width);
    assert!(!block.prefix.is_empty());
    assert_eq!(
        block.prefix[0].x,
        p.margin + p.indent + p.marker_width + p.marker_gap
    );
    assert_eq!(block.prefix[0].y, block.lines[0].baseline);
    assert!(block
        .lines
        .iter()
        .all(|l| l.origin_x == block.lines[0].origin_x));
    assert_eq!(
        block.lines[0].origin_x,
        block.prefix[0].x + resume_fonts::width(&block.prefix)
    );
    let first_line: String = block.lines[0]
        .runs
        .iter()
        .map(|r| r.shape.text.as_str())
        .collect();
    assert_eq!(first_line, "alpha beta gamma delta");
    assert!(block.lines[0].end < block.lines[1].end);
}

#[test]
fn paragraph_lines_follow_required_breaks() {
    let body = "one two three four";
    let mut b = Block::bullet("p", vec![Span::plain(body)], 4);
    b.kind = Kind::Paragraph;
    b.min_lines = 4;
    b.max_lines = 4;
    b.required_breaks = vec![
        body.find(" two").unwrap(),
        body.find(" three").unwrap(),
        body.find(" four").unwrap(),
    ];
    let plan = layout(&Document::single(b), &Profile::default(), &book()).unwrap();
    let lines = &plan.blocks[0].lines;
    assert_eq!(lines.len(), 4);
    for (line, word) in lines.iter().zip(["one", "two", "three", "four"]) {
        let line_text: String = line.runs.iter().map(|r| r.shape.text.as_str()).collect();
        assert_eq!(line_text, word);
    }
    for pair in lines.windows(2) {
        assert!(pair[1].baseline - pair[0].baseline == Profile::default().leading);
    }
}

#[test]
fn row_right_fields_keep_gap_and_report_collisions() {
    let mut b = Block::bullet("row", vec![Span::plain("Staff Engineer, Example Corp")], 1);
    b.kind = Kind::Row;
    b.right = vec![Span::italic("January 2020 – Present")];
    let p = Profile::default();
    let plan = layout(&Document::single(b), &p, &book()).unwrap();
    let block = &plan.blocks[0];
    assert_eq!(block.right.len(), 1);
    let right = &block.right[0];
    assert!(resume_fonts::run_bounds(right).all(|x| x.right <= p.edge_right()));
    let left_edge = block.lines[0]
        .runs
        .iter()
        .flat_map(resume_fonts::run_bounds)
        .map(|x| x.right)
        .max()
        .unwrap();
    let right_edge = resume_fonts::run_bounds(right)
        .map(|x| x.left)
        .min()
        .unwrap();
    assert!(left_edge + p.row_gap <= right_edge);

    let mut colliding = Block::bullet(
        "row",
        vec![Span::plain(&("Long title ".repeat(11) + "Long title"))],
        1,
    );
    colliding.kind = Kind::Row;
    colliding.right = vec![Span::plain("September 2020 – Present")];
    let err = format!(
        "{:#}",
        layout(&Document::single(colliding), &p, &book()).unwrap_err()
    );
    assert!(
        err.contains("row gap") || err.contains("does not fit"),
        "{err}"
    );

    let mut overflow = Block::bullet("row", vec![Span::plain("Title")], 1);
    overflow.kind = Kind::Row;
    overflow.right = vec![Span::plain(&("Very long date ".repeat(20) + "end"))];
    let err = format!(
        "{:#}",
        layout(&Document::single(overflow), &p, &book()).unwrap_err()
    );
    assert!(
        err.contains("right field glyph bounds overflow") || err.contains("does not fit"),
        "{err}"
    );
}

#[test]
fn single_line_rows_and_compact_blocks_report_overflow() {
    for kind in [Kind::Row, Kind::Compact, Kind::Section] {
        let mut b = Block::bullet("wide", vec![Span::plain(&("word ".repeat(99) + "word"))], 1);
        b.kind = kind;
        b.keep_next = kind == Kind::Section;
        if kind == Kind::Row {
            b.right = vec![Span::plain("2024")];
        }
        let doc = if kind == Kind::Section {
            let mut doc = Document::single(b);
            doc.blocks
                .push(Block::bullet("next", vec![Span::plain("After")], 1));
            doc
        } else {
            Document::single(b)
        };
        let err = format!(
            "{:#}",
            layout(&doc, &Profile::default(), &book()).unwrap_err()
        );
        assert!(
            err.contains("does not fit") || err.contains("no accepted line layout"),
            "{kind:?}: {err}"
        );
    }
}

#[test]
fn min_lines_and_max_lines_are_enforced() {
    let mut b = Block::bullet("b", vec![Span::plain("Short text")], 2);
    b.min_lines = 2;
    let plan = layout(&Document::single(b.clone()), &Profile::default(), &book()).unwrap();
    assert_eq!(plan.blocks[0].lines.len(), 2);

    let mut impossible = b;
    impossible.spans = vec![Span::plain("one")];
    impossible.min_lines = 2;
    impossible.max_lines = 2;
    let err = format!(
        "{:#}",
        layout(&Document::single(impossible), &Profile::default(), &book()).unwrap_err()
    );
    assert!(err.contains("no accepted line layout"), "{err}");
}

#[test]
fn pagination_respects_page_groups_and_header_repetition() {
    let mut blocks = vec![];
    for group in 0..6 {
        for j in 0..2 {
            let mut b = Block::bullet(
                &format!("g{group}-{j}"),
                vec![Span::plain("Line of text")],
                1,
            );
            b.page_group = Some(format!("group{group}"));
            blocks.push(b);
        }
    }
    let mut p = Profile::default();
    p.height = pt(144);
    p.max_pages = 8;
    let doc = Document {
        schema: SCHEMA,
        source_digest: None,
        profile: None,
        header: vec![],
        blocks,
        layout: None,
        decorations: vec![],
    };
    let plan = layout(&doc, &p, &book()).unwrap();
    assert!(plan.pages > 1);
    assert!(plan.blocks.windows(2).all(|w| w[0].page <= w[1].page));
    let mut group_pages =
        std::collections::BTreeMap::<&str, std::collections::BTreeSet<usize>>::new();
    for (spec, placed) in doc.blocks.iter().zip(&plan.blocks) {
        group_pages
            .entry(spec.page_group.as_deref().unwrap())
            .or_default()
            .insert(placed.page);
    }
    for (group, pages) in group_pages {
        assert_eq!(pages.len(), 1, "page group {group} must stay together");
    }
    assert_eq!(plan.header.len(), 0);

    let mut header_doc = doc.clone();
    header_doc.blocks = (0..8)
        .map(|i| Block::bullet(&format!("h{i}"), vec![Span::plain("Line of text")], 1))
        .collect();
    header_doc.header = header();
    let mut repeat = p.clone();
    repeat.height = pt(200);
    repeat.repeat_header = true;
    repeat.max_pages = 20;
    let plan = layout(&header_doc, &repeat, &book()).unwrap();
    assert!(plan.pages > 1);
    assert_eq!(plan.header.len(), 9 * plan.pages);
    assert!(plan.blocks.windows(2).all(|w| w[0].page <= w[1].page));

    let mut no_repeat = repeat.clone();
    no_repeat.repeat_header = false;
    let plan = layout(&header_doc, &no_repeat, &book()).unwrap();
    assert!(plan.pages > 1);
    assert_eq!(plan.header.len(), 9);
    assert!(plan.header.iter().all(|h| h.page == 0));
}

#[test]
fn plan_regions_stay_inside_page_margins_for_examples() {
    for source in [
        include_str!("../../../examples/resume.json"),
        include_str!("../../../examples/cv.json"),
    ] {
        let doc: Document = serde_json::from_str(source).unwrap();
        let p = doc.profile.clone().unwrap_or_default();
        let plan = layout(&doc, &p, &book()).unwrap();
        for b in &plan.blocks {
            assert!(b.region.left >= p.edge_left());
            assert!(b.region.right <= p.edge_right());
            assert!(b.region.top >= p.vmargin());
            assert!(b.region.bottom <= p.height - p.vmargin());
            for l in &b.lines {
                assert!(l.origin_x >= p.edge_left());
                assert!(resume_fonts::fits(&l.runs, p.edge_left(), p.edge_right()));
            }
            for d in b.markers.iter().chain(&b.rules) {
                assert!(d.rect.left >= p.margin);
                assert!(d.rect.right <= p.width - p.margin);
                assert!(d.rect.top >= p.vmargin());
                assert!(d.rect.bottom <= p.height - p.vmargin());
            }
        }
        for h in &plan.header {
            assert!(h.region.left >= p.edge_left());
            assert!(h.region.right <= p.edge_right());
            assert!(h.region.bottom <= p.height - p.vmargin());
        }
    }
}

#[test]
fn profile_insets_and_spacing_shift_origins() {
    let mut b = Block::bullet("b", vec![Span::plain("Text")], 1);
    b.label = vec![Span::plain("L")];
    let doc = Document::single(b);
    let base = Profile::default();
    let mut inset = base.clone();
    inset.left_inset = pt(10);
    inset.right_inset = pt(12);
    inset.indent = pt(20);
    inset.marker_width = pt(6);
    inset.marker_gap = pt(9);
    let a = layout(&doc, &base, &book()).unwrap();
    let c = layout(&doc, &inset, &book()).unwrap();
    let shift = pt(20) - base.indent + (pt(6) - base.marker_width) + (pt(9) - base.marker_gap);
    assert_eq!(
        c.blocks[0].lines[0].origin_x - a.blocks[0].lines[0].origin_x,
        shift
    );

    let mut spaced = base.clone();
    spaced.block_gap = pt(2);
    let mut section = Block::bullet("s", vec![Span::plain("S")], 1);
    section.kind = Kind::Section;
    section.keep_next = true;
    let doc2 = Document::single(section);
    let mut doc3 = doc2.clone();
    doc3.blocks
        .push(Block::bullet("b", vec![Span::plain("B")], 1));
    let p1 = layout(&doc3, &base, &book()).unwrap();
    let p2 = layout(&doc3, &spaced, &book()).unwrap();
    assert_eq!(
        p2.blocks[1].lines[0].baseline - p1.blocks[1].lines[0].baseline,
        pt(2)
    );
}

#[test]
fn invalid_inputs_fail_before_layout() {
    let mut doc = Document::single(Block::bullet("b", vec![Span::plain("Text")], 1));
    doc.blocks.push(doc.blocks[0].clone());
    assert!(layout(&doc, &Profile::default(), &book()).is_err());

    let doc = Document::single(Block::bullet("b", vec![Span::plain("Text")], 1));
    let mut p = Profile::default();
    p.margin = pt(10);
    assert!(layout(&doc, &p, &book()).is_err());
}

#[test]
fn no_header_produces_no_header_lines() {
    let doc = Document::single(Block::bullet("b", vec![Span::plain("Text")], 1));
    let plan = layout(&doc, &Profile::default(), &book()).unwrap();
    assert!(plan.header.is_empty());
    assert_eq!(
        plan.blocks[0].lines[0].baseline,
        Profile::default().body_top(false, 0) + pt(10)
    );
}

#[test]
fn region_tree_places_columns_side_by_side() {
    // Two blocks in a 50/50 synchronized column tree: the second block must
    // start at the second column's left edge, on the same baseline.
    let mut doc = Document::single(Block::bullet("a", vec![Span::plain("Left")], 1));
    doc.blocks.push(Block::bullet("b", vec![Span::plain("Right")], 1));
    doc.schema = 2;
    doc.layout = Some(LayoutNode::columns(
        &[1, 1],
        0,
        vec![
            LayoutNode::leaf(&["a"]).named("left"),
            LayoutNode::leaf(&["b"]).named("right"),
        ],
    ));
    let p = Profile::default();
    let plan = layout(&doc, &p, &book()).unwrap();
    let mid = (p.margin + (p.width - p.margin)) / 2;
    assert_eq!(plan.blocks[0].region.right, mid);
    assert_eq!(plan.blocks[1].region.left, mid);
    assert_eq!(
        plan.blocks[0].lines[0].baseline,
        plan.blocks[1].lines[0].baseline
    );
    assert_eq!(plan.pages, 1);
}

#[test]
fn schema_v1_documents_keep_the_single_column_frames() {
    let doc: Document =
        serde_json::from_str(include_str!("../../../examples/resume.json")).unwrap();
    let p = Profile::default();
    let plan = layout(&doc, &p, &book()).unwrap();
    for b in &plan.blocks {
        assert_eq!(b.region.left, p.margin);
        assert_eq!(b.region.right, p.width - p.margin);
    }
}

#[test]
fn synchronized_sidebar_repeats_on_every_page() {
    // Main column overflows to page 2; the sidebar block repeats there.
    let mut doc = Document::single(Block::bullet("side", vec![Span::plain("Side")], 1));
    for i in 0..80 {
        doc.blocks.push(Block::bullet(
            &format!("main-{i}"),
            vec![Span::plain("Main column content line")],
            1,
        ));
    }
    doc.schema = 2;
    let main_ids: Vec<String> = doc.blocks[1..].iter().map(|b| b.id.clone()).collect();
    let main_refs: Vec<&str> = main_ids.iter().map(|s| s.as_str()).collect();
    let mut p = Profile::default();
    p.max_pages = 4;
    p.repeat_header = false;
    doc.layout = Some(LayoutNode::columns(
        &[30, 70],
        pt(14),
        vec![
            LayoutNode::leaf(&["side"]).named("sidebar"),
            LayoutNode::leaf(&main_refs).named("main"),
        ],
    ));
    let plan = layout(&doc, &p, &book()).unwrap();
    assert!(plan.pages >= 2, "main column must paginate");
    assert_eq!(plan.blocks[0].page, 0);
    assert_eq!(
        plan.blocks[0].repeat_pages,
        (1..plan.pages).collect::<Vec<_>>()
    );
    // Main blocks are not repeated.
    assert!(plan.blocks[1..].iter().all(|b| b.repeat_pages.is_empty()));
}

#[test]
fn flowing_columns_fill_the_first_column_then_the_second() {
    // Two 50/50 columns, flowing: overflow of column 1 continues in column 2.
    let mut doc = Document::single(Block::bullet("b0", vec![Span::plain("Flow item")], 1));
    for i in 1..60 {
        doc.blocks.push(Block::bullet(
            &format!("b{i}"),
            vec![Span::plain("Flow item")],
            1,
        ));
    }
    doc.schema = 2;
    let ids: Vec<String> = doc.blocks.iter().map(|b| b.id.clone()).collect();
    let refs: Vec<&str> = ids.iter().map(|s| s.as_str()).collect();
    let split = 30;
    doc.layout = Some(LayoutNode::columns(
        &[1, 1],
        pt(14),
        vec![
            LayoutNode::leaf(&refs[..split]),
            LayoutNode::leaf(&refs[split..]),
        ],
    ));
    if let Some(node) = doc.layout.as_mut() {
        node.flow = Some(Flow::Flowing);
    }
    let mut p = Profile::default();
    p.max_pages = 1;
    let plan = layout(&doc, &p, &book()).unwrap();
    assert_eq!(plan.pages, 1);
    let mid = (p.margin + (p.width - p.margin)) / 2;
    // Reading order: column 1 first, then column 2; column 2 starts again at
    // the top of the page.
    let mut saw_second = false;
    let mut last_first_baseline = i64::MIN;
    for b in &plan.blocks {
        if b.region.left < mid {
            assert!(!saw_second, "block in column 1 after column 2 started");
            last_first_baseline = last_first_baseline.max(b.lines[0].baseline);
        } else {
            if !saw_second {
                assert_eq!(
                    b.lines[0].baseline,
                    plan.blocks[0].lines[0].baseline,
                    "column 2 restarts at the page top"
                );
                saw_second = true;
            }
            let first_top = plan.blocks[0].lines[0].baseline;
            assert!(b.lines[0].baseline >= first_top);
            let _ = last_first_baseline;
        }
    }
    assert!(saw_second, "column 2 must receive the overflow");
}
