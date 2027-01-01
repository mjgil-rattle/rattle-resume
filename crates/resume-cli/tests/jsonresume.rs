//! Tests for the JSON Resume adapter (`import-jsonresume`, `export-jsonresume`).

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
        "rattle-resume-jsonresume-{}-{label}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

const SAMPLE: &str = r#"{
  "$schema": "https://raw.githubusercontent.com/jsonresume/resume-schema/v1.0.0/schema.json",
  "basics": {
    "name": "Jane Doe",
    "label": "Senior Software Engineer",
    "email": "jane.doe@example.invalid",
    "phone": "(555) 010-0100",
    "url": "https://example.dev",
    "summary": "Engineer focused on deterministic document tooling.",
    "location": { "city": "Example City", "region": "NJ", "countryCode": "US" },
    "profiles": [
      { "network": "GitHub", "username": "example", "url": "https://github.com/example" },
      { "network": "LinkedIn", "username": "janedoe-example", "url": "https://linkedin.com/in/janedoe-example" }
    ]
  },
  "work": [
    {
      "name": "Acme Analytics",
      "position": "Senior Software Engineer",
      "url": "https://acme.example",
      "startDate": "2024-01",
      "endDate": "",
      "summary": "Lead the document platform.",
      "highlights": ["Built a deterministic PDF pipeline.", "Cut export time by 80%."]
    }
  ],
  "education": [
    {
      "institution": "Example Institute of Technology",
      "url": "https://example.edu",
      "area": "Computer Science",
      "studyType": "B.S.",
      "startDate": "2018",
      "endDate": "2022",
      "score": "3.9",
      "courses": ["Algorithms", "Compilers"]
    }
  ],
  "skills": [
    { "name": "Languages", "level": "Expert", "keywords": ["Rust", "TypeScript", "SQL"] }
  ],
  "languages": [ { "language": "English", "fluency": "Native" } ],
  "projects": [ { "name": "rattle-resume", "description": "A proof-checked résumé layout checker.", "keywords": ["pdf", "layout"], "startDate": "2024", "endDate": "2025", "url": "https://example.dev/rattle" } ],
  "meta": { "version": "v1.0.0" }
}"#;

#[test]
fn import_jsonresume_maps_basics_and_sections_into_the_document_model() {
    let dir = temp_dir("import");
    let input = dir.join("resume.json");
    std::fs::write(&input, SAMPLE).unwrap();
    let out = dir.join("doc.json");
    let warnings = dir.join("warnings.json");
    ok(
        &run(&[
            "import-jsonresume",
            "--input",
            input.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
            "--warnings",
            warnings.to_str().unwrap(),
        ]),
        "import-jsonresume",
    );
    let doc: serde_json::Value = serde_json::from_slice(&std::fs::read(&out).unwrap()).unwrap();
    assert_eq!(doc["schema"], 2);
    let header = doc["header"].as_array().unwrap();
    assert_eq!(header.len(), 3, "three header cells");
    let cell = |i: usize| -> String {
        header[i]["lines"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| l[0]["text"].as_str().unwrap())
            .collect::<Vec<_>>()
            .join("|")
    };
    assert!(cell(0).contains("GitHub"), "left cell: {}", cell(0));
    assert!(cell(1).contains("Jane Doe"), "center cell: {}", cell(1));
    assert!(cell(1).contains("jane.doe@example.invalid"));
    assert!(cell(2).contains("(555) 010-0100"), "right cell: {}", cell(2));
    let blocks = doc["blocks"].as_array().unwrap();
    let all: Vec<String> = blocks
        .iter()
        .map(|b| {
            b["spans"]
                .as_array()
                .unwrap()
                .iter()
                .map(|s| s["text"].as_str().unwrap())
                .collect::<String>()
        })
        .collect();
    for expected in [
        "Work Experience",
        "Senior Software Engineer",
        "Acme Analytics",
        "Built a deterministic PDF pipeline.",
        "Education",
        "Example Institute of Technology",
        "B.S., Computer Science",
        "Rust, TypeScript, SQL",
        "English – Native",
        "rattle-resume",
    ] {
        assert!(
            all.iter().any(|t| t.contains(expected)),
            "imported document misses {expected:?}: {all:?}"
        );
    }
    // Sections keep_next; bullets carry their skill label.
    let skill = blocks
        .iter()
        .find(|b| b["spans"][0]["text"] == "Rust, TypeScript, SQL")
        .unwrap();
    assert_eq!(skill["kind"], "bullet");
    assert_eq!(skill["label"][0]["text"], "Languages (Expert):");
    // The date row is a row with the en-dash range and "Present" for "".
    let role = blocks
        .iter()
        .find(|b| b["spans"][0]["text"] == "Senior Software Engineer")
        .unwrap();
    assert_eq!(role["kind"], "row");
    assert_eq!(role["right"][0]["text"], "2024-01 – Present");
    // The meta block is reported, not imported.
    let report: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&warnings).unwrap()).unwrap();
    let list = report["warnings"].as_array().unwrap();
    assert!(list.iter().any(|w| w.as_str().unwrap().contains("meta")));
    // The imported document is a valid document and exports a PDF.
    ok(
        &run(&[
            "export-pdf",
            "--input",
            out.to_str().unwrap(),
            "--out",
            dir.join("doc.pdf").to_str().unwrap(),
        ]),
        "export-pdf from imported document",
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn import_jsonresume_replaces_characters_outside_the_policy_and_warns() {
    let dir = temp_dir("chars");
    let input = dir.join("resume.json");
    std::fs::write(
        &input,
        r#"{
          "basics": { "name": "Jos\u00e9 Example", "email": "jose@example.invalid" },
          "work": [ { "name": "Acme", "position": "Engineer", "startDate": "2024", "highlights": ["Shipped \u4e2d\u6587 docs \u2022 fast"] } ]
        }"#,
    )
    .unwrap();
    let out = dir.join("doc.json");
    let warnings = dir.join("warnings.json");
    ok(
        &run(&[
            "import-jsonresume",
            "--input",
            input.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
            "--warnings",
            warnings.to_str().unwrap(),
        ]),
        "import-jsonresume chars",
    );
    let doc: serde_json::Value = serde_json::from_slice(&std::fs::read(&out).unwrap()).unwrap();
    let text: String = doc["blocks"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|b| b["spans"][0]["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(text.contains("Shipped ?? docs - fast"), "text: {text}");
    let report: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&warnings).unwrap()).unwrap();
    let list: Vec<&str> = report["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w.as_str().unwrap())
        .collect();
    assert!(
        list.iter().any(|w| w.contains("U+4E2D")),
        "unsupported CJK char reported: {list:?}"
    );
    // José is inside the Latin-1 policy range: preserved.
    assert!(text.contains("José"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn import_jsonresume_uses_a_contact_section_when_the_header_cannot_be_filled() {
    let dir = temp_dir("contact");
    let input = dir.join("resume.json");
    std::fs::write(
        &input,
        r#"{
          "basics": { "name": "Jane Doe" },
          "work": [ { "name": "Acme", "position": "Engineer", "highlights": ["Did things."] } ]
        }"#,
    )
    .unwrap();
    let out = dir.join("doc.json");
    ok(
        &run(&[
            "import-jsonresume",
            "--input",
            input.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ]),
        "import-jsonresume contact",
    );
    let doc: serde_json::Value = serde_json::from_slice(&std::fs::read(&out).unwrap()).unwrap();
    assert!(doc["header"].as_array().unwrap().is_empty());
    let texts: Vec<&str> = doc["blocks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["spans"][0]["text"].as_str().unwrap())
        .collect();
    assert!(texts.contains(&"Contact"), "texts: {texts:?}");
    assert!(texts.contains(&"Jane Doe"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn export_jsonresume_carries_basics_sections_and_the_lossless_extension() {
    let dir = temp_dir("export");
    let input = dir.join("resume.json");
    std::fs::write(&input, SAMPLE).unwrap();
    let doc_path = dir.join("doc.json");
    ok(
        &run(&[
            "import-jsonresume",
            "--input",
            input.to_str().unwrap(),
            "--out",
            doc_path.to_str().unwrap(),
        ]),
        "import-jsonresume",
    );
    let out = dir.join("out.json");
    ok(
        &run(&[
            "export-jsonresume",
            "--input",
            doc_path.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ]),
        "export-jsonresume",
    );
    let value: serde_json::Value = serde_json::from_slice(&std::fs::read(&out).unwrap()).unwrap();
    assert_eq!(value["basics"]["name"], "Jane Doe");
    assert_eq!(value["basics"]["label"], "Senior Software Engineer");
    assert_eq!(value["basics"]["email"], "jane.doe@example.invalid");
    assert_eq!(value["basics"]["phone"], "(555) 010-0100");
    assert_eq!(value["basics"]["location"]["city"], "Example City");
    assert_eq!(value["basics"]["location"]["region"], "NJ");
    assert_eq!(value["basics"]["location"]["countryCode"], "US");
    assert_eq!(value["basics"]["summary"], "Engineer focused on deterministic document tooling.");
    let work = value["work"].as_array().unwrap();
    assert_eq!(work.len(), 1);
    assert_eq!(work[0]["name"], "Acme Analytics");
    assert_eq!(work[0]["position"], "Senior Software Engineer");
    assert_eq!(work[0]["startDate"], "2024-01");
    assert_eq!(work[0]["highlights"].as_array().unwrap().len(), 2);
    let edu = &value["education"][0];
    assert_eq!(edu["institution"], "Example Institute of Technology");
    assert!(edu["area"].as_str().unwrap().contains("Computer Science"));
    let skills = value["skills"].as_array().unwrap();
    assert_eq!(skills[0]["keywords"][0], "Rust");
    assert_eq!(value["languages"][0]["language"], "English");
    assert_eq!(value["projects"][0]["name"], "rattle-resume");
    // The extension keeps the whole document so nothing is lost.
    assert!(value["x_rattle_resume"]["blocks"].as_array().unwrap().len() > 10);
    // Exporting the same document twice is byte-identical.
    let out2 = dir.join("out2.json");
    ok(
        &run(&[
            "export-jsonresume",
            "--input",
            doc_path.to_str().unwrap(),
            "--out",
            out2.to_str().unwrap(),
        ]),
        "export-jsonresume 2",
    );
    assert_eq!(std::fs::read(&out).unwrap(), std::fs::read(&out2).unwrap());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn import_jsonresume_rejects_input_without_content() {
    let dir = temp_dir("empty");
    let input = dir.join("resume.json");
    std::fs::write(&input, r#"{ "meta": { "version": "v1.0.0" } }"#).unwrap();
    let output = run(&[
        "import-jsonresume",
        "--input",
        input.to_str().unwrap(),
        "--out",
        dir.join("doc.json").to_str().unwrap(),
    ]);
    assert!(!output.status.success(), "empty JSON Resume must fail");
    assert!(!dir.join("doc.json").exists());
    let _ = std::fs::remove_dir_all(dir);
}
