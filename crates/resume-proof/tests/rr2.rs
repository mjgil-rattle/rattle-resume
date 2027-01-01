//! RR2 region record encoding and the region-aware Rattle checker
//! (RTP-06/19 middleware slice).

use resume_fonts::FontBook;
use resume_layout::layout;
use resume_model::*;
use std::path::PathBuf;

fn dataset(name: &str) -> Document {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/themes")
        .join(name);
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

fn unproved_checker() -> Option<PathBuf> {
    let checker =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/debug/resume_rattle_check");
    if checker.is_file() {
        Some(checker)
    } else {
        eprintln!("skipping: unproved Rattle checker was not built in target/debug");
        None
    }
}

fn check(checker: &PathBuf, doc: &Document, p: &Profile, plan: &Plan) -> bool {
    let book = FontBook::bundled().unwrap();
    let bytes = resume_proof::encode_rattle_regions(doc, p, &book, plan).unwrap();
    let dir = std::env::temp_dir().join(format!(
        "rr2-{}-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos(),
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("layout.rr2");
    std::fs::write(&file, &bytes).unwrap();
    let accepted = resume_proof::run_rattle_check(checker, &file).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    accepted
}

#[test]
fn rr2_region_record_extends_the_unchanged_rr1_record() {
    let doc = dataset("sidebar.json");
    let p = doc.profile.clone().unwrap_or_default();
    let book = FontBook::bundled().unwrap();
    let plan = layout(&doc, &p, &book).unwrap();
    let rr1 = resume_proof::encode_rattle(&doc, &p, &book, &plan).unwrap();
    let rr2 = resume_proof::encode_rattle_regions(&doc, &p, &book, &plan).unwrap();
    assert!(rr1.starts_with(b"RR1\n"));
    assert!(rr2.starts_with(b"RR2\n"));
    // RR1 is unchanged and RR2 is the same record plus the region record:
    // after the 4-byte magic the two byte streams are identical up to the
    // end of the RR1 record (`rr1[4..]`).
    assert_eq!(&rr2[4..rr1.len()], &rr1[4..]);
    // The record after the prefix is non-empty: page count, block count and
    // the flow flag at least.
    assert!(rr2.len() > rr1.len());
    // The region record after the shared RR1 prefix: 1 (page count) +
    // 8 * pages + 1 (block count) + 9 * blocks + 1 (flow) + 1 (band height)
    // newline-terminated numbers.
    let tail = &rr2[4 + (rr1.len() - 4)..];
    let number_lines = tail.iter().filter(|b| **b == b'\n').count();
    assert_eq!(
        number_lines,
        1 + 8 * plan.pages + 1 + 9 * plan.blocks.len() + 1 + 1
    );
}

#[test]
fn rr2_regions_are_accepted_by_the_unproved_region_checker() {
    let Some(checker) = unproved_checker() else {
        return;
    };
    for theme in [
        "classic",
        "moderncv",
        "sb2nov",
        "engineering",
        "deedy",
        "modern-deedy",
        "sidebar",
        "compact",
        "academic",
    ] {
        let doc = dataset(&format!("{theme}.json"));
        let p = doc.profile.clone().unwrap_or_default();
        let book = FontBook::bundled().unwrap();
        let plan = layout(&doc, &p, &book).unwrap();
        assert!(check(&checker, &doc, &p, &plan), "{theme}: RR2 rejected");
    }
}

#[test]
fn rr2_rejects_a_block_moved_out_of_its_column_frame() {
    let Some(checker) = unproved_checker() else {
        return;
    };
    let doc = dataset("sidebar.json");
    let p = doc.profile.clone().unwrap_or_default();
    let book = FontBook::bundled().unwrap();
    let plan = layout(&doc, &p, &book).unwrap();
    assert!(check(&checker, &doc, &p, &plan));
    // Move the last block's region outside its column frame: the region check
    // must reject what the single-column gate has no notion of.
    let mut bad = plan.clone();
    let last = bad.blocks.last_mut().unwrap();
    last.region.left -= p.width;
    last.region.right -= p.width;
    assert!(!check(&checker, &doc, &p, &bad));
}
