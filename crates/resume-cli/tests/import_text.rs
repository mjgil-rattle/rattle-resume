//! Tests for the text importer (`import-text`): Markdown, plain text, DOCX and
//! PDF input.

use std::{
    path::{Path, PathBuf},
    process::{Command, Output},
};

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
}

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_rattle-resume")
}

fn run(args: &[&str]) -> Output {
    Command::new(bin())
        .current_dir(root())
        .env_remove("RATTLE_CHECKER")
        .args(args)
        .output()
        .unwrap()
}

fn ok(output: &Output, context: &str) {
    assert!(
        output.status.success(),
        "{context}: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

fn temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "rattle-resume-import-text-{}-{label}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn block_text(b: &serde_json::Value) -> String {
    b["spans"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["text"].as_str().unwrap())
        .collect()
}

const MARKDOWN: &str = "# Jane Doe

Senior Software Engineer — jane.doe@example.invalid

## Summary

Engineer focused on **deterministic** document tooling and *verifiable* layouts.

## Work Experience

- Acme Analytics — Senior Software Engineer (2024 – Present): built a [deterministic PDF pipeline](https://example.dev/pipeline).
- Beta Systems — Software Engineer (2020 – 2023): implemented a typed layout engine.

## Skills

- Languages: `Rust`, TypeScript, SQL

### Education

- Example Institute of Technology — B.S. in Computer Science (2018 – 2022)

| Year | Role |
| 2024 | Engineer |
";

#[test]
fn import_markdown_maps_headings_lists_inline_style_and_links() {
    let dir = temp_dir("md");
    let input = dir.join("resume.md");
    std::fs::write(&input, MARKDOWN).unwrap();
    let out = dir.join("doc.json");
    let warnings = dir.join("warnings.json");
    ok(
        &run(&[
            "import-text",
            "--input",
            input.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
            "--warnings",
            warnings.to_str().unwrap(),
        ]),
        "import-text markdown",
    );
    let doc: serde_json::Value = serde_json::from_slice(&std::fs::read(&out).unwrap()).unwrap();
    let blocks = doc["blocks"].as_array().unwrap();
    let kinds: Vec<&str> = blocks
        .iter()
        .map(|b| b["kind"].as_str().unwrap())
        .collect();
    assert!(kinds.contains(&"section"));
    assert!(kinds.contains(&"bullet"));
    assert!(kinds.contains(&"compact"));
    // `# Jane Doe` → bold paragraph title.
    assert_eq!(block_text(&blocks[0]), "Jane Doe");
    assert_eq!(blocks[0]["kind"], "paragraph");
    assert_eq!(blocks[0]["spans"][0]["face"], "bold");
    // `## Summary` → section, with content following.
    let summary = blocks
        .iter()
        .find(|b| block_text(b) == "Summary")
        .unwrap();
    assert_eq!(summary["kind"], "section");
    assert_eq!(summary["keep_next"], true);
    // Inline bold/italic keep their faces and the words separated.
    let para = blocks
        .iter()
        .find(|b| block_text(b).contains("deterministic document tooling"))
        .unwrap();
    let spans = para["spans"].as_array().unwrap();
    assert!(spans
        .iter()
        .any(|s| s["text"] == "deterministic" && s["face"] == "bold"));
    assert!(spans
        .iter()
        .any(|s| s["text"] == "verifiable" && s["face"] == "italic"));
    assert_eq!(
        block_text(para),
        "Engineer focused on deterministic document tooling and verifiable layouts."
    );
    // A markdown link becomes a linked span with its text.
    let bullet = blocks
        .iter()
        .find(|b| block_text(b).contains("deterministic PDF pipeline"))
        .unwrap();
    assert_eq!(bullet["kind"], "bullet");
    let link = bullet["spans"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["link"] == "https://example.dev/pipeline")
        .unwrap();
    assert_eq!(link["text"], "deterministic PDF pipeline");
    // `### Education` → bold compact line; backticks are dropped.
    let heading = blocks
        .iter()
        .find(|b| block_text(b) == "Education")
        .unwrap();
    assert_eq!(heading["kind"], "compact");
    assert_eq!(heading["spans"][0]["face"], "bold");
    assert!(blocks
        .iter()
        .any(|b| block_text(b) == "Languages: Rust, TypeScript, SQL"));
    // Structure warnings are reported.
    let report: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&warnings).unwrap()).unwrap();
    let list: Vec<&str> = report["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w.as_str().unwrap())
        .collect();
    assert!(
        list.iter().any(|w| w.contains("level-1 heading")),
        "title warning: {list:?}"
    );
    assert!(
        list.iter().any(|w| w.contains("table")),
        "table warning: {list:?}"
    );
    // The document is a valid model document and exports a PDF.
    ok(
        &run(&[
            "export-pdf",
            "--input",
            out.to_str().unwrap(),
            "--out",
            dir.join("doc.pdf").to_str().unwrap(),
        ]),
        "export-pdf from imported markdown",
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn import_plain_text_keeps_lines_as_paragraphs_and_dash_lines_as_bullets() {
    let dir = temp_dir("txt");
    let input = dir.join("resume.txt");
    std::fs::write(
        &input,
        "Jane Doe\nSenior Software Engineer\n\n- Did a thing.\n- Did another thing.\n\nEnd note.\n",
    )
    .unwrap();
    let out = dir.join("doc.json");
    ok(
        &run(&[
            "import-text",
            "--input",
            input.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ]),
        "import-text txt",
    );
    let doc: serde_json::Value = serde_json::from_slice(&std::fs::read(&out).unwrap()).unwrap();
    let blocks = doc["blocks"].as_array().unwrap();
    assert_eq!(block_text(&blocks[0]), "Jane Doe Senior Software Engineer");
    assert_eq!(blocks[1]["kind"], "bullet");
    assert_eq!(block_text(&blocks[1]), "Did a thing.");
    assert_eq!(block_text(&blocks[2]), "Did another thing.");
    assert_eq!(blocks[3]["kind"], "paragraph");
    assert_eq!(block_text(&blocks[3]), "End note.");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn import_docx_reads_back_the_exported_sections_bullets_and_text() {
    let dir = temp_dir("docx");
    let source = root().join("examples/themes/classic.json");
    let docx = dir.join("classic.docx");
    ok(
        &run(&[
            "export-docx",
            "--input",
            source.to_str().unwrap(),
            "--out",
            docx.to_str().unwrap(),
        ]),
        "export-docx",
    );
    let out = dir.join("doc.json");
    let warnings = dir.join("warnings.json");
    ok(
        &run(&[
            "import-text",
            "--input",
            docx.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
            "--warnings",
            warnings.to_str().unwrap(),
        ]),
        "import-text docx",
    );
    let doc: serde_json::Value = serde_json::from_slice(&std::fs::read(&out).unwrap()).unwrap();
    let blocks = doc["blocks"].as_array().unwrap();
    let texts: Vec<String> = blocks.iter().map(block_text).collect();
    assert!(texts.iter().any(|t| t == "Skills" && {
        blocks
            .iter()
            .zip(&texts)
            .any(|(b, _)| b["kind"] == "section" && block_text(b) == "Skills")
    }));
    assert!(texts.iter().any(|t| t.starts_with("Rust, TypeScript")));
    assert!(texts
        .iter()
        .any(|t| t.contains("Example Institute of Technology")));
    // The row's right field is separated by the tab marker as an en dash.
    assert!(texts
        .iter()
        .any(|t| t.contains("B.S. in Computer Science – August 2018 – May 2022")));
    // Kinds: Heading1 → section, ListBullet → bullet.
    assert!(blocks
        .iter()
        .any(|b| b["kind"] == "section" && block_text(b) == "Education"));
    assert!(blocks
        .iter()
        .any(|b| b["kind"] == "bullet" && block_text(b).starts_with("Rust,")));
    assert!(blocks
        .iter()
        .any(|b| b["kind"] == "paragraph" && block_text(b) == "Jane Doe"));
    let report: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&warnings).unwrap()).unwrap();
    let list: Vec<&str> = report["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w.as_str().unwrap())
        .collect();
    assert!(list.iter().any(|w| w.contains("DOCX")));
    assert!(list.iter().any(|w| w.contains("hyperlinks")));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn import_pdf_uses_pdftotext_when_available() {
    if Command::new("pdftotext").arg("-v").output().is_err() {
        eprintln!("skipping: poppler not on PATH");
        return;
    }
    let dir = temp_dir("pdf");
    let source = root().join("examples/themes/classic.json");
    let pdf = dir.join("classic.pdf");
    ok(
        &run(&[
            "export-pdf",
            "--input",
            source.to_str().unwrap(),
            "--out",
            pdf.to_str().unwrap(),
        ]),
        "export-pdf",
    );
    let out = dir.join("doc.json");
    ok(
        &run(&[
            "import-text",
            "--input",
            pdf.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ]),
        "import-text pdf",
    );
    let doc: serde_json::Value = serde_json::from_slice(&std::fs::read(&out).unwrap()).unwrap();
    let all: String = doc["blocks"]
        .as_array()
        .unwrap()
        .iter()
        .map(block_text)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(all.contains("Jane Doe"), "pdf text: {all}");
    assert!(all.contains("Skills"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn import_text_rejects_unknown_extensions_and_empty_input() {
    let dir = temp_dir("bad");
    let input = dir.join("resume.rtf");
    std::fs::write(&input, "{\\rtf1 Jane Doe}").unwrap();
    let output = run(&[
        "import-text",
        "--input",
        input.to_str().unwrap(),
        "--out",
        dir.join("doc.json").to_str().unwrap(),
    ]);
    assert!(!output.status.success());
    let assert_reason = String::from_utf8_lossy(&output.stderr);
    assert!(assert_reason.contains("unsupported input extension"), "{assert_reason}");
    let empty = dir.join("empty.md");
    std::fs::write(&empty, "   \n\n").unwrap();
    let output = run(&[
        "import-text",
        "--input",
        empty.to_str().unwrap(),
        "--out",
        dir.join("doc.json").to_str().unwrap(),
    ]);
    assert!(!output.status.success(), "empty input must fail");
    assert!(!dir.join("doc.json").exists());
    let _ = std::fs::remove_dir_all(dir);
}
