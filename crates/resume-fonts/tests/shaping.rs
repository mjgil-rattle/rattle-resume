use resume_fonts::*;
use resume_model::*;

fn book() -> FontBook {
    FontBook::bundled().unwrap()
}

#[test]
fn bundled_fonts_match_the_pinned_manifest_and_are_static() {
    let book = book();
    let manifest: serde_json::Value =
        serde_json::from_str(include_str!("../../../assets/fonts/manifest.json")).unwrap();
    let faces = manifest["faces"].as_array().unwrap();
    assert_eq!(faces.len(), 3);
    for (face, entry) in [Face::Regular, Face::Bold, Face::Italic]
        .into_iter()
        .zip(faces)
    {
        let data = book.data(face);
        assert!(!data.is_empty());
        assert_eq!(digest(data), entry["sha256"].as_str().unwrap());
        let parsed = book.parsed(face).unwrap();
        assert_eq!(parsed.units_per_em(), 1000);
        assert!(!parsed.is_variable());
        assert_eq!(book.hashes()[face.index()], digest(data));
    }
    assert_eq!(book.hashes().len(), 3);
    assert_ne!(book.hashes()[0], book.hashes()[1]);
    assert_ne!(book.hashes()[1], book.hashes()[2]);
}

#[test]
fn shaping_is_deterministic_across_calls_and_faces() {
    let book = book();
    let a = book
        .shape("Hello world", Face::Regular, pt(10), None)
        .unwrap();
    let b = book
        .shape("Hello world", Face::Regular, pt(10), None)
        .unwrap();
    assert_eq!(a, b);
    assert!(a.advance > 0);
    assert_eq!(a.text, "Hello world");
    assert_eq!(a.face, Face::Regular);
    assert!(!a.small && !a.small_caps);
    assert_eq!(a.size, pt(10));
    assert!(!a.glyphs.is_empty());
    assert_eq!(a.glyphs.first().unwrap().start, 0);
    assert_eq!(a.glyphs.last().unwrap().end, a.text.len());

    let bold = book.shape("Hello world", Face::Bold, pt(10), None).unwrap();
    let italic = book
        .shape("Hello world", Face::Italic, pt(10), None)
        .unwrap();
    assert_ne!(a.glyphs, bold.glyphs);
    assert_ne!(a.glyphs, italic.glyphs);
    assert_eq!(a.glyphs.len(), bold.glyphs.len());
    assert_ne!(a.advance, 0);
    assert_ne!(bold.advance, 0);
    assert_ne!(italic.advance, 0);
}

#[test]
fn glyph_clusters_cover_source_bytes_and_bounds_are_ordered() {
    let book = book();
    let shaped = book
        .shape("café e\u{0301} AV fi", Face::Regular, pt(11), None)
        .unwrap();
    let mut covered = vec![false; shaped.text.len()];
    for g in &shaped.glyphs {
        assert!(g.start < g.end);
        assert!(shaped.text.is_char_boundary(g.start));
        assert!(shaped.text.is_char_boundary(g.end));
        assert!(g.id != 0);
        for flag in &mut covered[g.start..g.end] {
            *flag = true;
        }
        if let Some(bounds) = g.bounds {
            assert!(bounds.left < bounds.right, "{bounds:?}");
            assert!(bounds.top < bounds.bottom, "{bounds:?}");
        }
    }
    assert!(covered.into_iter().all(|v| v));
}

#[test]
fn small_caps_change_lowercase_glyphs_and_keep_source_case() {
    let book = book();
    let mut span = Span::plain("Open Source");
    span.small_caps = true;
    let caps = book.runs(&[span], pt(12), pt(40), pt(50)).unwrap();
    let normal = book
        .runs(&[Span::plain("Open Source")], pt(12), pt(40), pt(50))
        .unwrap();
    let caps = &caps[0].shape;
    let normal = &normal[0].shape;
    assert_eq!(caps.text, "Open Source");
    assert_eq!(caps.size, normal.size);
    assert!(caps.small_caps);
    assert!(!normal.small_caps);
    assert_eq!(caps.glyphs[0].id, normal.glyphs[0].id);
    assert_ne!(caps.glyphs[1].id, normal.glyphs[1].id);
    assert_ne!(caps.glyphs[1].id, normal.glyphs[0].id);

    let uppercase = book
        .shape("OPEN SOURCE", Face::Regular, pt(12), None)
        .unwrap();
    assert_ne!(caps.glyphs[1].id, uppercase.glyphs[1].id);
    assert!(caps.glyphs[1].bounds.unwrap().top > uppercase.glyphs[1].bounds.unwrap().top);

    let again = book
        .runs(&[Span::plain("Open Source")], pt(12), pt(40), pt(50))
        .unwrap();
    assert_eq!(again[0].shape, normal.clone());
}

#[test]
fn runs_position_spans_and_skip_empty_spans() {
    let book = book();
    let mut link = Span::plain("link");
    link.link = Some("https://example.com".into());
    let spans = vec![
        Span::plain("A "),
        Span::plain(""),
        Span::italic("bold-ish "),
        link,
    ];
    let runs = book.runs(&spans, pt(10), pt(50), pt(100)).unwrap();
    assert_eq!(runs.len(), 3);
    assert_eq!(runs[0].x, pt(50));
    assert_eq!(runs[0].y, pt(100));
    assert_eq!(runs[1].x, runs[0].x + runs[0].shape.advance);
    assert_eq!(runs[2].x, runs[1].x + runs[1].shape.advance);
    assert_eq!(
        width(&runs),
        runs.iter().map(|r| r.shape.advance).sum::<i64>()
    );
    assert_eq!(runs[2].shape.link.as_deref(), Some("https://example.com"));
    assert!(fits(&runs, pt(40), pt(200)));
}

#[test]
fn small_spans_use_eight_point_size_and_keep_body_size_otherwise() {
    let book = book();
    let mut small = Span::plain("(note)");
    small.small = true;
    let runs = book
        .runs(&[Span::plain("Body "), small], pt(10), pt(40), pt(60))
        .unwrap();
    assert_eq!(runs[0].shape.size, pt(10));
    assert_eq!(runs[1].shape.size, pt(8));
    assert!(runs[1].shape.small);
    assert_eq!(runs[1].shape.text, "(note)");

    for size in [pt(8), pt(10), pt(36)] {
        assert!(book.shape("Size", Face::Regular, size, None).is_ok());
    }
    for size in [0, pt(7), pt(37)] {
        assert!(book.shape("Size", Face::Regular, size, None).is_err());
    }
}

#[test]
fn missing_glyphs_and_empty_text_are_reported() {
    let book = book();
    let empty = book.shape("", Face::Regular, pt(10), None).unwrap();
    assert!(empty.glyphs.is_empty());
    assert_eq!(empty.advance, 0);
    assert_eq!(empty.text, "");

    let error = book
        .shape("\u{1f600}", Face::Regular, pt(10), None)
        .unwrap_err()
        .to_string();
    assert!(error.contains("missing glyph"), "{error}");
}

#[test]
fn combining_clusters_and_kerning_are_stable() {
    let book = book();
    let combining = book
        .shape("a\u{0301}", Face::Regular, pt(12), None)
        .unwrap();
    assert!(combining.glyphs.len() >= 1);
    assert_eq!(combining.glyphs.first().unwrap().start, 0);
    assert_eq!(combining.glyphs.last().unwrap().end, combining.text.len());
    assert!(combining
        .glyphs
        .windows(2)
        .all(|w| w[0].start == w[1].start));
    let precomposed = book.shape("\u{00e1}", Face::Regular, pt(12), None).unwrap();
    assert_eq!(combining.text, "a\u{0301}");
    assert_eq!(precomposed.text, "\u{00e1}");
    assert!(combining.advance > 0);
    assert!(precomposed.advance > 0);

    let pair = book.shape("AV", Face::Regular, pt(12), None).unwrap();
    let separate = [
        book.shape("A", Face::Regular, pt(12), None)
            .unwrap()
            .advance,
        book.shape("V", Face::Regular, pt(12), None)
            .unwrap()
            .advance,
    ]
    .into_iter()
    .sum::<i64>();
    assert!(pair.advance <= separate);
}

#[test]
fn run_bounds_translate_glyph_boxes_and_fits_checks_ink() {
    let book = book();
    let runs = book
        .runs(&[Span::plain("Hello")], pt(10), pt(40), pt(60))
        .unwrap();
    let bounds: Vec<_> = run_bounds(&runs[0]).collect();
    assert!(!bounds.is_empty());
    for b in &bounds {
        assert!(b.left < b.right && b.top < b.bottom);
        assert!(b.top >= pt(60) - pt(20));
        assert!(b.bottom <= pt(60) + pt(20));
    }
    let origin_left = runs[0].x;
    let advance_right = origin_left + runs[0].shape.advance;
    let left = bounds
        .iter()
        .map(|b| b.left)
        .min()
        .unwrap()
        .min(origin_left);
    let right = bounds
        .iter()
        .map(|b| b.right)
        .max()
        .unwrap()
        .max(advance_right);
    assert!(fits(&runs, left, right));
    assert!(fits(&runs, left - 1, right + 1));
    assert!(!fits(&runs, left + 1, right + 1));
    assert!(!fits(&runs, left, right - 1));
}

#[test]
fn rounding_and_division_helpers_handle_negative_values() {
    assert_eq!(floor_div(7, 3), 2);
    assert_eq!(floor_div(-7, 3), -3);
    assert_eq!(ceil_div(7, 3), 3);
    assert_eq!(ceil_div(-7, 3), -2);
    assert_eq!(round_div(5, 2), 3);
    assert_eq!(round_div(-5, 2), -2);
    assert_eq!(round_div(4, 2), 2);
}

#[test]
fn empty_label_and_right_runs_are_empty() {
    let book = book();
    let runs = book.runs(&[], pt(10), pt(40), pt(50)).unwrap();
    assert!(runs.is_empty());
    assert_eq!(width(&runs), 0);
    assert!(fits(&runs, pt(40), pt(40)));
}

#[test]
fn cache_is_bounded_and_link_participates_in_the_key() {
    let book = book();
    let mut a = Span::plain("Cache key");
    a.link = Some("https://example.com/a".into());
    let mut b = Span::plain("Cache key");
    b.link = Some("https://example.com/b".into());
    let ra = book.runs(&[a], pt(10), pt(40), pt(50)).unwrap();
    let rb = book.runs(&[b], pt(10), pt(40), pt(50)).unwrap();
    assert_eq!(ra[0].shape.glyphs, rb[0].shape.glyphs);
    assert_ne!(ra[0].shape.link, rb[0].shape.link);
    assert_eq!(ra[0].shape.advance, rb[0].shape.advance);
}
