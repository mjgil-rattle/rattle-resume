use resume_fonts::FontBook;
use resume_layout::layout;
use resume_model::*;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

static NEXT: AtomicUsize = AtomicUsize::new(1);

fn temp_dir(label: &str) -> PathBuf {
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

fn fake_checker(dir: &Path, name: &str, script: &str) -> PathBuf {
    let path = dir.join(format!("fake-checker-{name}.sh"));
    std::fs::write(&path, script).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    path
}

fn verdict_script(verdict: &str) -> String {
    format!(
        "#!/bin/sh\nread -r magic < \"$1\"\n[ \"$magic\" = RR1 ] || exit 1\nprintf 'verdict={verdict}\\n'\n"
    )
}

fn basic_doc() -> Document {
    Document::single(Block::bullet(
        "b",
        vec![Span::plain("A deterministic bullet")],
        2,
    ))
}

fn prebuilt_checker() -> Option<PathBuf> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../prebuilt/resume_rattle_check-linux-x86_64");
    if !path.is_file() {
        return None;
    }
    // A dataset or archive copy of the source tree can lose the executable
    // bit: make the shipped checker runnable when the file is ours to chmod.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).ok()?.permissions().mode();
        if mode & 0o111 == 0 {
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode | 0o755));
        }
    }
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    {
        Some(path)
    }
    #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
    {
        let has_qemu = std::process::Command::new("qemu-x86_64")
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
fn rr1_encoding_is_deterministic_and_starts_with_the_magic() {
    let book = FontBook::bundled().unwrap();
    let doc = basic_doc();
    let p = Profile::default();
    let plan = layout(&doc, &p, &book).unwrap();
    let a = resume_proof::encode_rattle(&doc, &p, &book, &plan).unwrap();
    let b = resume_proof::encode_rattle(&doc, &p, &book, &plan).unwrap();
    assert!(a.starts_with(b"RR1\n"));
    assert_eq!(a, b);
    assert!(a.len() > 100);
    assert!(a.starts_with(b"RR1\n"));
    assert!(a.windows(b"1\nb\n".len()).any(|w| w == b"1\nb\n"));
}

#[test]
fn rr1_encoding_changes_with_layout_document_and_profile() {
    let book = FontBook::bundled().unwrap();
    let doc = basic_doc();
    let p = Profile::default();
    let plan = layout(&doc, &p, &book).unwrap();
    let base = resume_proof::encode_rattle(&doc, &p, &book, &plan).unwrap();

    let mut moved = plan.clone();
    moved.blocks[0].lines[0].origin_x += GRID;
    assert_ne!(
        resume_proof::encode_rattle(&doc, &p, &book, &moved).unwrap(),
        base
    );

    let mut raised = plan.clone();
    raised.blocks[0].lines[0].baseline += GRID;
    assert_ne!(
        resume_proof::encode_rattle(&doc, &p, &book, &raised).unwrap(),
        base
    );

    let mut glyph = plan.clone();
    glyph.blocks[0].lines[0].runs[0].shape.glyphs[0].id += 1;
    assert_ne!(
        resume_proof::encode_rattle(&doc, &p, &book, &glyph).unwrap(),
        base
    );

    let mut p2 = p.clone();
    p2.block_gap = pt(1);
    assert_ne!(
        resume_proof::encode_rattle(&doc, &p2, &book, &plan).unwrap(),
        base
    );

    let mut doc2 = doc.clone();
    doc2.blocks[0].spans[0].text.push('!');
    let plan2 = layout(&doc2, &p, &book).unwrap();
    assert_ne!(
        resume_proof::encode_rattle(&doc2, &p, &book, &plan2).unwrap(),
        base
    );
}

#[test]
fn rr1_encoding_encodes_labels_right_fields_and_headers() {
    let book = FontBook::bundled().unwrap();
    let mut row = Block::bullet("row", vec![Span::plain("Title")], 1);
    row.kind = Kind::Row;
    row.right = vec![Span::plain("2024")];
    let mut bullet = Block::bullet("bullet", vec![Span::plain("Body")], 1);
    bullet.label = vec![Span::plain("Label: ")];
    let doc = Document {
        schema: SCHEMA,
        source_digest: None,
        profile: None,
        header: vec![
            HeaderCell {
                lines: vec![vec![Span::plain("Left")]],
            },
            HeaderCell {
                lines: vec![vec![Span::plain("Center")]],
            },
            HeaderCell {
                lines: vec![vec![Span::plain("Right")]],
            },
        ],
        blocks: vec![row, bullet],
        layout: None,
        decorations: vec![],
    };
    let p = Profile::default();
    let plan = layout(&doc, &p, &book).unwrap();
    let rr1 = resume_proof::encode_rattle(&doc, &p, &book, &plan).unwrap();
    assert!(rr1.windows(b"3\nrow\n".len()).any(|w| w == b"3\nrow\n"));
    assert!(rr1
        .windows(b"6\nbullet\n".len())
        .any(|w| w == b"6\nbullet\n"));
    assert_eq!(
        rr1,
        resume_proof::encode_rattle(&doc, &p, &book, &plan).unwrap()
    );
    let mut plain = doc.clone();
    plain.blocks[0].right[0].text = "2025".into();
    let plain_plan = layout(&plain, &p, &book).unwrap();
    let plain_rr1 = resume_proof::encode_rattle(&plain, &p, &book, &plain_plan).unwrap();
    assert_ne!(rr1, plain_rr1);
    let mut unlabeled = doc.clone();
    unlabeled.blocks[1].label.clear();
    let unlabeled_plan = layout(&unlabeled, &p, &book).unwrap();
    let unlabeled_rr1 =
        resume_proof::encode_rattle(&unlabeled, &p, &book, &unlabeled_plan).unwrap();
    assert_ne!(rr1, unlabeled_rr1);
}

#[test]
fn rr1_encoding_rejects_mismatched_block_counts() {
    let book = FontBook::bundled().unwrap();
    let doc = basic_doc();
    let p = Profile::default();
    let plan = layout(&doc, &p, &book).unwrap();
    let mut larger = doc.clone();
    larger
        .blocks
        .push(Block::bullet("second", vec![Span::plain("Second")], 1));
    assert!(resume_proof::encode_rattle(&larger, &p, &book, &plan).is_err());
}

#[test]
fn evidence_validation_rejects_stale_fonts_and_mutated_glyphs() {
    let book = FontBook::bundled().unwrap();
    let doc = basic_doc();
    let p = Profile::default();
    let mut plan = layout(&doc, &p, &book).unwrap();
    resume_proof::validate_plan(&doc, &p, &book, &plan).unwrap();
    plan.blocks[0].lines[0].runs[0].shape.glyphs[0].id += 1;
    assert!(resume_proof::validate_plan(&doc, &p, &book, &plan).is_err());
    let mut plan = layout(&doc, &p, &book).unwrap();
    plan.fonts[0] = "wrong".into();
    assert!(resume_proof::validate_plan(&doc, &p, &book, &plan).is_err());
    let mut plan = layout(&doc, &p, &book).unwrap();
    plan.revision = "stale".into();
    assert!(resume_proof::validate_plan(&doc, &p, &book, &plan).is_err());
}

#[test]
fn evidence_validation_rejects_each_mutated_run_field() {
    let book = FontBook::bundled().unwrap();
    let doc = basic_doc();
    let p = Profile::default();
    let clean = layout(&doc, &p, &book).unwrap();
    let mutations: Vec<(&str, Box<dyn Fn(&mut Plan)>)> = vec![
        (
            "glyph id",
            Box::new(|plan| plan.blocks[0].lines[0].runs[0].shape.glyphs[0].id += 1),
        ),
        (
            "glyph x",
            Box::new(|plan| plan.blocks[0].lines[0].runs[0].shape.glyphs[0].x += 1),
        ),
        (
            "glyph y",
            Box::new(|plan| plan.blocks[0].lines[0].runs[0].shape.glyphs[0].y += 1),
        ),
        (
            "glyph cluster",
            Box::new(|plan| plan.blocks[0].lines[0].runs[0].shape.glyphs[0].start += 1),
        ),
        (
            "glyph end",
            Box::new(|plan| plan.blocks[0].lines[0].runs[0].shape.glyphs[0].end -= 1),
        ),
        (
            "run x",
            Box::new(|plan| plan.blocks[0].lines[0].runs[0].x += 1),
        ),
        (
            "run y",
            Box::new(|plan| plan.blocks[0].lines[0].runs[0].y += 1),
        ),
        (
            "run advance",
            Box::new(|plan| plan.blocks[0].lines[0].runs[0].shape.advance += 1),
        ),
        (
            "run size",
            Box::new(|plan| plan.blocks[0].lines[0].runs[0].shape.size = pt(11)),
        ),
        (
            "run face",
            Box::new(|plan| plan.blocks[0].lines[0].runs[0].shape.face = Face::Bold),
        ),
        (
            "run text",
            Box::new(|plan| plan.blocks[0].lines[0].runs[0].shape.text.push('x')),
        ),
        (
            "run link",
            Box::new(|plan| {
                plan.blocks[0].lines[0].runs[0].shape.link = Some("https://example.com".into())
            }),
        ),
        (
            "run small",
            Box::new(|plan| plan.blocks[0].lines[0].runs[0].shape.small = true),
        ),
        (
            "run small caps",
            Box::new(|plan| plan.blocks[0].lines[0].runs[0].shape.small_caps = true),
        ),
        (
            "line origin",
            Box::new(|plan| plan.blocks[0].lines[0].origin_x += 1),
        ),
        (
            "line baseline",
            Box::new(|plan| plan.blocks[0].lines[0].baseline += 1),
        ),
        (
            "marker circle",
            Box::new(|plan| plan.blocks[0].markers[0].circle = false),
        ),
        (
            "rule circle",
            Box::new(|plan| {
                let mut d = plan.blocks[0].markers[0].clone();
                d.circle = true;
                plan.blocks[0].rules.push(d);
            }),
        ),
        ("empty lines", Box::new(|plan| plan.blocks[0].lines.clear())),
        (
            "glyph bounds",
            Box::new(|plan| {
                let bounds = plan.blocks[0].lines[0].runs[0].shape.glyphs[0]
                    .bounds
                    .as_mut()
                    .unwrap();
                bounds.left += 1;
            }),
        ),
    ];
    for (name, mutate) in mutations {
        let mut plan = clean.clone();
        mutate(&mut plan);
        assert!(
            resume_proof::validate_plan(&doc, &p, &book, &plan).is_err(),
            "{name} should be rejected"
        );
    }
}

#[test]
fn evidence_validation_rejects_invalid_ranges_and_header_mutations() {
    let book = FontBook::bundled().unwrap();
    let mut bullet = Block::bullet("cafe", vec![Span::plain("café words")], 1);
    bullet.kind = Kind::Paragraph;
    let mut doc = Document::single(bullet);
    doc.header = vec![
        HeaderCell {
            lines: vec![vec![Span::plain("A")]],
        },
        HeaderCell {
            lines: vec![vec![Span::plain("B")]],
        },
        HeaderCell {
            lines: vec![vec![Span::plain("C")]],
        },
    ];
    let p = Profile::default();
    let clean = layout(&doc, &p, &book).unwrap();
    resume_proof::validate_plan(&doc, &p, &book, &clean).unwrap();

    let mut wrong_start = clean.clone();
    wrong_start.blocks[0].lines[0].start = clean.blocks[0].lines[0].end + 1;
    assert!(resume_proof::validate_plan(&doc, &p, &book, &wrong_start).is_err());

    let mut not_boundary = clean.clone();
    not_boundary.blocks[0].lines[0].start = 4;
    not_boundary.blocks[0].lines[0].end = 5;
    assert!(resume_proof::validate_plan(&doc, &p, &book, &not_boundary).is_err());

    let mut beyond = clean.clone();
    beyond.blocks[0].lines[0].end = 1000;
    assert!(resume_proof::validate_plan(&doc, &p, &book, &beyond).is_err());

    let mut header = clean.clone();
    header.header[0].runs[0].shape.advance += 1;
    assert!(resume_proof::validate_plan(&doc, &p, &book, &header).is_err());

    let mut header_shape = clean.clone();
    header_shape.header[0].runs[0].shape.glyphs[0].id += 1;
    assert!(resume_proof::validate_plan(&doc, &p, &book, &header_shape).is_err());

    let mut empty_header = clean.clone();
    empty_header.header[0].runs.clear();
    assert!(resume_proof::validate_plan(&doc, &p, &book, &empty_header).is_err());

    let mut bad_header_index = clean.clone();
    bad_header_index.header[0].cell = 9;
    assert!(resume_proof::validate_plan(&doc, &p, &book, &bad_header_index).is_err());

    let mut extra_block = clean.clone();
    let clone = clean.blocks[0].clone();
    extra_block.blocks.push(clone);
    assert!(resume_proof::validate_plan(&doc, &p, &book, &extra_block).is_err());
}

#[test]
fn evidence_validation_rejects_invalid_document_and_profile() {
    let book = FontBook::bundled().unwrap();
    let mut doc = basic_doc();
    let p = Profile::default();
    let plan = layout(&doc, &p, &book).unwrap();
    doc.blocks[0].spans[0].text.clear();
    assert!(resume_proof::validate_plan(&doc, &p, &book, &plan).is_err());

    let mut bad_profile = p.clone();
    bad_profile.margin = 0;
    assert!(resume_proof::validate_plan(&basic_doc(), &bad_profile, &book, &plan).is_err());
}

#[test]
fn checker_accepts_and_rejects_by_exit_verdict_and_magic() {
    let book = FontBook::bundled().unwrap();
    let doc = Document::single(Block::bullet("b", vec![Span::plain("Checked layout")], 2));
    let p = Profile::default();
    let plan = layout(&doc, &p, &book).unwrap();
    let dir = temp_dir("checker");
    let checker =
        resume_proof::RattleChecker::load(&fake_checker(&dir, "true", &verdict_script("true")))
            .unwrap();
    assert_eq!(
        checker.digest(),
        digest(&std::fs::read(dir.join("fake-checker-true.sh")).unwrap())
    );
    let accepted = checker.certify(&doc, &p, &book, &plan, &dir).unwrap();
    assert!(accepted.report().contains("verdict=true"));
    assert_eq!(
        accepted.report().lines().count(),
        3,
        "checker digest, rr1 digest, and verdict"
    );
    assert!(dir.join("layout.rr1").exists());
    assert!(dir.join("proof.log").exists());
    assert!(!dir.join("resume_rattle_check").exists());

    let reject =
        resume_proof::RattleChecker::load(&fake_checker(&dir, "false", &verdict_script("false")))
            .unwrap();
    let error = reject
        .certify(&doc, &p, &book, &plan, &dir.join("bad"))
        .unwrap_err()
        .to_string();
    assert!(error.contains("rejected the layout"), "{error}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn checker_errors_on_failed_exit_and_unexpected_output() {
    let book = FontBook::bundled().unwrap();
    let doc = basic_doc();
    let p = Profile::default();
    let plan = layout(&doc, &p, &book).unwrap();
    let dir = temp_dir("checker-errors");

    let failing = resume_proof::RattleChecker::load(&fake_checker(
        &dir,
        "exit",
        "#!/bin/sh\necho bad >&2\nexit 7\n",
    ))
    .unwrap();
    let err = failing
        .certify(&doc, &p, &book, &plan, &dir.join("exit"))
        .unwrap_err()
        .to_string();
    assert!(err.contains("rattle checker failed"), "{err}");

    let weird =
        resume_proof::RattleChecker::load(&fake_checker(&dir, "weird", "#!/bin/sh\necho maybe\n"))
            .unwrap();
    let err = weird
        .certify(&doc, &p, &book, &plan, &dir.join("weird"))
        .unwrap_err()
        .to_string();
    assert!(err.contains("unexpected rattle checker output"), "{err}");

    let magic = resume_proof::RattleChecker::load(&fake_checker(
        &dir,
        "magic",
        "#!/bin/sh\nread -r magic < \"$1\"\n[ \"$magic\" = NOPE ] || exit 1\necho verdict=true\n",
    ))
    .unwrap();
    let err = magic
        .certify(&doc, &p, &book, &plan, &dir.join("magic"))
        .unwrap_err()
        .to_string();
    assert!(err.contains("rattle checker failed"), "{err}");

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn run_rattle_check_handles_verdicts_and_missing_binaries() {
    let dir = temp_dir("runner");
    let rr1 = dir.join("layout.rr1");
    std::fs::write(&rr1, b"RR1\n").unwrap();
    let path = fake_checker(&dir, "runner", &verdict_script("true"));
    assert!(resume_proof::run_rattle_check(&path, &rr1).unwrap());

    let path = fake_checker(&dir, "false", &verdict_script("false"));
    assert!(!resume_proof::run_rattle_check(&path, &rr1).unwrap());

    assert!(resume_proof::run_rattle_check(&dir.join("missing"), &rr1).is_err());
    assert!(resume_proof::RattleChecker::load(&dir.join("missing")).is_err());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn proof_record_hashes_match_the_shipped_sources() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let record_bytes = std::fs::read(root.join("docs/proof-verdict/record.json")).unwrap();
    let record: serde_json::Value = serde_json::from_slice(&record_bytes).unwrap();
    let files = record["programs"]["resume_rattle_check"]["files"]
        .as_object()
        .unwrap();
    assert_eq!(files.len(), 6);
    let pending_path = root.join("docs/proof-verdict/pending.json");
    // A pending-proof state is allowed only when a pending record documents
    // the exact shipped hashes and pins the record it supersedes.
    let mut actual_hashes = std::collections::BTreeMap::new();
    for key in files.keys() {
        let (crate_name, rest) = key.split_once(':').unwrap();
        let path = if crate_name == "resume_rattle_check" {
            root.join("bin").join(rest)
        } else {
            root.join("lib").join(rest)
        };
        actual_hashes.insert(key.clone(), digest(&std::fs::read(&path).unwrap()));
    }
    let matches_record = files
        .iter()
        .all(|(key, expected)| actual_hashes[key] == *expected.as_str().unwrap());
    if !matches_record {
        let pending: serde_json::Value = serde_json::from_slice(
            &std::fs::read(&pending_path)
                .expect("pending proof record (docs/proof-verdict/pending.json)"),
        )
        .unwrap();
        assert_eq!(pending["status"], "pending-reproof");
        assert_eq!(
            pending["superseded_record_sha256"].as_str().unwrap(),
            digest(&record_bytes),
            "pending record must pin the proof record it supersedes"
        );
        let pending_files = pending["files"].as_object().unwrap();
        assert_eq!(pending_files.len(), files.len());
        for (key, expected) in pending_files {
            assert_eq!(
                &actual_hashes[key],
                expected.as_str().unwrap(),
                "{key}: shipped source differs from the pending-proof record"
            );
        }
    }
    let goals = std::fs::read_to_string(root.join("docs/proof-verdict/goals.jsonl")).unwrap();
    let goal: serde_json::Value = serde_json::from_str(goals.lines().next().unwrap()).unwrap();
    assert_eq!(goal["verdict"], "proved");
    assert_eq!(goal["goals"], 0);
    assert_eq!(goal["errors"], 0);

    let checker = root.join("prebuilt/resume_rattle_check-linux-x86_64");
    let checksum = std::fs::read_to_string(root.join("docs/proof-verdict/checker.sha256")).unwrap();
    let expected = checksum.split_whitespace().next().unwrap();
    assert_eq!(digest(&std::fs::read(&checker).unwrap()), expected);
}

#[test]
fn prebuilt_checker_accepts_examples_when_runnable() {
    let Some(checker) = prebuilt_checker() else {
        eprintln!("skipping: prebuilt x86-64 checker is not runnable on this host");
        return;
    };
    let book = FontBook::bundled().unwrap();
    let dir = temp_dir("prebuilt");
    for file in ["examples/resume.json", "examples/cv.json"] {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join(file);
        let doc: Document = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        let p = doc.profile.clone().unwrap_or_default();
        let plan = layout(&doc, &p, &book).unwrap();
        let rr1 = resume_proof::encode_rattle(&doc, &p, &book, &plan).unwrap();
        let rr1_path = dir.join("layout.rr1");
        std::fs::write(&rr1_path, &rr1).unwrap();
        let started = Instant::now();
        let accepted = resume_proof::run_rattle_check(&checker, &rr1_path).unwrap();
        eprintln!(
            "prebuilt checker {file}: accepted={accepted} elapsed_ms={:.1} rr1_bytes={}",
            started.elapsed().as_secs_f64() * 1000.0,
            rr1.len()
        );
        assert!(accepted);
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn predicate_ir_evaluates_to_true_on_a_correct_plan() {
    let doc: Document =
        serde_json::from_str(include_str!("../../../examples/themes/sidebar.json")).unwrap();
    let p = doc.profile.clone().unwrap_or_default();
    let book = FontBook::bundled().unwrap();
    let plan = layout(&doc, &p, &book).unwrap();
    let preds = resume_proof::predicates::Predicates::load().unwrap();
    assert!(preds.names().contains(&"columnOrderValid"));
    assert!(preds.names().contains(&"flowValid"));
    assert!(resume_proof::predicates::column_order_valid(&plan).unwrap());
    assert!(resume_proof::predicates::flow_valid(&doc, &p, &plan).unwrap());
}

#[test]
fn a_wrong_reading_order_fails_column_order_valid() {
    let doc: Document =
        serde_json::from_str(include_str!("../../../examples/themes/sidebar.json")).unwrap();
    let p = doc.profile.clone().unwrap_or_default();
    let book = FontBook::bundled().unwrap();
    let plan = layout(&doc, &p, &book).unwrap();
    let mut wrong = plan.clone();
    // Swap the x positions of the first sidebar block and the first main
    // block: the reading order no longer matches the declared order.
    let mut sidebar = None;
    let mut main = None;
    for (i, b) in wrong.blocks.iter().enumerate() {
        match sidebar {
            None => sidebar = Some(i),
            Some(s) if main.is_none() && b.region.left != wrong.blocks[s].region.left => {
                main = Some(i)
            }
            _ => {}
        }
    }
    let (s, m) = (sidebar.unwrap(), main.unwrap());
    let left = wrong.blocks[s].region.left;
    wrong.blocks[s].region.left = wrong.blocks[m].region.left;
    wrong.blocks[m].region.left = left;
    assert!(!resume_proof::predicates::column_order_valid(&wrong).unwrap());
}

#[test]
fn flow_valid_holds_for_flowing_columns_and_fails_when_a_block_jumps_up() {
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
    let mut layout_node = LayoutNode::columns(
        &[1, 1],
        0,
        vec![LayoutNode::leaf(&refs[..30]), LayoutNode::leaf(&refs[30..])],
    );
    layout_node.flow = Some(Flow::Flowing);
    doc.layout = Some(layout_node);
    let mut p = Profile::default();
    p.max_pages = 1;
    let book = FontBook::bundled().unwrap();
    let plan = layout(&doc, &p, &book).unwrap();
    assert!(resume_proof::predicates::flow_valid(&doc, &p, &plan).unwrap());
    // Push a block in column 2 down so it is no longer at the column top.
    let mut wrong = plan.clone();
    let mid = (p.margin + (p.width - p.margin)) / 2;
    let target = wrong
        .blocks
        .iter()
        .position(|b| b.region.left >= mid)
        .unwrap();
    wrong.blocks[target].region.top += 500;
    assert!(!resume_proof::predicates::flow_valid(&doc, &p, &wrong).unwrap());
}

#[test]
fn decoration_contained_accepts_the_sidebar_fill_and_rejects_an_escaping_fill() {
    let doc: Document =
        serde_json::from_str(include_str!("../../../examples/themes/sidebar.json")).unwrap();
    let p = doc.profile.clone().unwrap_or_default();
    let book = FontBook::bundled().unwrap();
    let plan = layout(&doc, &p, &book).unwrap();
    assert!(!plan.decorations.is_empty());
    assert!(resume_proof::predicates::decoration_contained(&doc, &p, &plan).unwrap());
    let mut wrong = plan.clone();
    wrong.decorations[0].decoration.rect.right = p.width + 10;
    assert!(!resume_proof::predicates::decoration_contained(&doc, &p, &wrong).unwrap());
}

#[test]
fn image_decorations_require_the_matching_asset_digest() {
    let doc: Document =
        serde_json::from_str(include_str!("../../../examples/themes/moderncv.json")).unwrap();
    let p = doc.profile.clone().unwrap_or_default();
    let book = FontBook::bundled().unwrap();
    let plan = layout(&doc, &p, &book).unwrap();
    let image = plan
        .decorations
        .iter()
        .find(|d| d.decoration.image.is_some())
        .expect("moderncv has an avatar image decoration");
    let reference = image.decoration.image.as_ref().unwrap();
    assert_eq!(reference.asset, "avatar.png");
    assert_eq!(reference.sha256.len(), 64);
    assert!(resume_proof::predicates::decoration_contained(&doc, &p, &plan).unwrap());
    // Emitting without the asset bytes fails: the image cannot be dropped.
    let accepted = resume_proof::accepted_from_layout_owned(
        doc.clone(),
        p.clone(),
        plan.clone(),
        String::new(),
    );
    let error = resume_pdf::emit(&accepted, &book).unwrap_err().to_string();
    assert!(error.contains("image asset avatar.png"), "{error}");
    // With the exact bytes, the digest matches and emission succeeds.
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/themes/assets/avatar.png"
    ))
    .unwrap();
    assert_eq!(resume_model::digest(&bytes), reference.sha256);
    let mut assets = std::collections::HashMap::new();
    assets.insert(reference.asset.clone(), bytes);
    let pdf = resume_pdf::emit_with_assets(&accepted, &book, &assets).unwrap();
    assert!(pdf.windows(7).any(|w| w == b"XObject"));
    // A tampered asset is rejected.
    let mut bad = assets.clone();
    bad.insert(reference.asset.clone(), b"not the image".to_vec());
    let error = resume_pdf::emit_with_assets(&accepted, &book, &bad)
        .unwrap_err()
        .to_string();
    assert!(error.contains("digest differs"), "{error}");
}

#[test]
fn theme_preset_applies_profile_layout_and_decorations_to_a_plain_document() {
    let theme_json = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../themes/sidebar.json"
    ))
    .unwrap();
    let theme: Theme = serde_json::from_slice(&theme_json).unwrap();
    let doc: Document =
        serde_json::from_str(include_str!("../../../examples/resume.json")).unwrap();
    let merged = theme.apply(&doc);
    assert_eq!(merged.schema, SCHEMA);
    assert_eq!(merged.decorations.len(), 1);
    assert_eq!(merged.blocks.len(), doc.blocks.len());
    // Blocks are reordered into the layout's declared leaf order.
    let ids: Vec<String> = merged.blocks.iter().map(|b| b.id.clone()).collect();
    assert_eq!(ids, leaf_order(merged.layout.clone().unwrap()));
    for name in ["classic", "moderncv", "deedy"] {
        let path = format!("{}/../../themes/{name}.json", env!("CARGO_MANIFEST_DIR"));
        let theme: Theme = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        assert_eq!(theme.name, name);
    }
}

#[test]
fn coverage_holds_for_every_theme_and_fails_when_a_line_gap_is_introduced() {
    let doc: Document =
        serde_json::from_str(include_str!("../../../examples/themes/classic.json")).unwrap();
    let p = doc.profile.clone().unwrap_or_default();
    let book = FontBook::bundled().unwrap();
    let plan = layout(&doc, &p, &book).unwrap();
    assert!(resume_proof::predicates::coverage_valid(&doc, &plan).unwrap());
    // Find a block with at least two lines and introduce a gap in the source.
    let mut wrong = plan.clone();
    let mut changed = false;
    for b in &mut wrong.blocks {
        if b.lines.len() >= 2 && b.lines[0].end > b.lines[0].start {
            b.lines[0].end -= 1;
            changed = true;
            break;
        }
    }
    assert!(changed, "the fixture has a multi-line block");
    assert!(!resume_proof::predicates::coverage_valid(&doc, &wrong).unwrap());
}

#[test]
fn coverage_requires_each_block_in_exactly_one_leaf() {
    let doc: Document =
        serde_json::from_str(include_str!("../../../examples/themes/classic.json")).unwrap();
    let p = doc.profile.clone().unwrap_or_default();
    let book = FontBook::bundled().unwrap();
    let plan = layout(&doc, &p, &book).unwrap();
    assert!(resume_proof::predicates::coverage_valid(&doc, &plan).unwrap());
    // Duplicate one block id in the layout leaf: two leaves claim the block.
    let mut duplicated = doc.clone();
    if let Some(layout) = duplicated.layout.as_mut() {
        let first = layout.children[0].ids[0].clone();
        layout.children[0].ids.push(first);
    }
    assert!(!resume_proof::predicates::coverage_valid(&duplicated, &plan).unwrap());
}
