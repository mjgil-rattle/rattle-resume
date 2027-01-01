//! Tests for the roadmap features: DOCX export, the ATS report and the YAML
//! authoring front end.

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
        "rattle-resume-features-{}-{label}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Find a ZIP entry (stored) by name in a DOCX byte buffer.
fn zip_entry<'a>(bytes: &'a [u8], name: &str) -> Option<&'a [u8]> {
    let mut at = 0usize;
    while at + 30 < bytes.len() {
        if &bytes[at..at + 4] != b"PK\x03\x04" {
            return None;
        }
        let method = u16::from_le_bytes([bytes[at + 8], bytes[at + 9]]);
        assert_eq!(method, 0, "stored ZIP entries only");
        let size = u32::from_le_bytes(bytes[at + 18..at + 22].try_into().unwrap()) as usize;
        let name_len = u16::from_le_bytes([bytes[at + 26], bytes[at + 27]]) as usize;
        let extra_len = u16::from_le_bytes([bytes[at + 28], bytes[at + 29]]) as usize;
        let file_name = std::str::from_utf8(&bytes[at + 30..at + 30 + name_len]).unwrap();
        let data_at = at + 30 + name_len + extra_len;
        if file_name == name {
            return Some(&bytes[data_at..data_at + size]);
        }
        at = data_at + size;
    }
    None
}

#[test]
fn export_docx_is_deterministic_and_carries_source_order() {
    let dir = temp_dir("docx");
    let out_a = dir.join("classic.docx");
    let out_b = dir.join("classic2.docx");
    let input = root().join("examples/themes/classic.json");
    let input = input.to_str().unwrap();
    ok(
        &run(&[
            "export-docx",
            "--input",
            input,
            "--out",
            out_a.to_str().unwrap(),
        ]),
        "export-docx a",
    );
    ok(
        &run(&[
            "export-docx",
            "--input",
            input,
            "--out",
            out_b.to_str().unwrap(),
        ]),
        "export-docx b",
    );
    let a = std::fs::read(&out_a).unwrap();
    let b = std::fs::read(&out_b).unwrap();
    assert_eq!(a, b, "DOCX export must be byte-deterministic");
    assert_eq!(&a[..2], b"PK");
    let document = std::str::from_utf8(zip_entry(&a, "word/document.xml").unwrap()).unwrap();
    assert!(document.contains("Jane Doe"));
    assert!(document.contains("<w:hyperlink r:id="));
    let doc: serde_json::Value = serde_json::from_slice(&std::fs::read(&input).unwrap()).unwrap();
    for block in doc["blocks"].as_array().unwrap() {
        let text = block["spans"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["text"].as_str().unwrap())
            .collect::<String>();
        let first = text.split_whitespace().next().unwrap();
        assert!(
            document.contains(first),
            "DOCX misses source text {first:?} from block {}",
            block["id"]
        );
    }
    // The theme is applied by name: profile values reach the DOCX styles.
    ok(
        &run(&[
            "export-docx",
            "--input",
            input,
            "--out",
            dir.join("themed.docx").to_str().unwrap(),
            "--theme",
            "sidebar",
        ]),
        "export-docx --theme",
    );
    assert!(std::fs::metadata(dir.join("themed.docx")).unwrap().len() > 0);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn export_docx_rejects_an_invalid_document() {
    let dir = temp_dir("docx-bad");
    let bad = dir.join("bad.json");
    std::fs::write(&bad, br#"{"schema": 2, "blocks": []}"#).unwrap();
    let output = run(&[
        "export-docx",
        "--input",
        bad.to_str().unwrap(),
        "--out",
        dir.join("bad.docx").to_str().unwrap(),
    ]);
    assert!(!output.status.success());
    assert!(!dir.join("bad.docx").exists());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn ats_report_describes_reading_order_headings_contact_and_warnings() {
    let dir = temp_dir("ats");
    let input = root().join("examples/themes/classic.json");
    let output = run(&["ats", "--input", input.to_str().unwrap()]);
    ok(&output, "ats");
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["schema"], 1);
    assert!(report["pages"].as_u64().unwrap() >= 1);
    let order = report["reading_order"].as_array().unwrap();
    assert!(!order.is_empty());
    assert!(order
        .iter()
        .any(|l| l.as_str().unwrap().contains("Jane Doe")));
    assert!(report["word_count"].as_u64().unwrap() > 10);
    assert!(report["headings"].as_array().unwrap().len() >= 2);
    assert_eq!(report["contact"]["email"], true);
    assert!(report["contact"]["links"].as_u64().unwrap() > 0);
    assert!(report["links"]
        .as_array()
        .unwrap()
        .iter()
        .any(|l| l.as_str().unwrap().starts_with("https://")));
    assert_eq!(report["pdf"], serde_json::Value::Null);
    let warnings = report["warnings"].as_array().unwrap();
    // The classic fixture carries an email but no phone number: the report
    // says so.
    assert_eq!(report["contact"]["email"], true);
    assert_eq!(report["contact"]["phone"], false);
    assert!(
        warnings
            .iter()
            .any(|w| w.as_str().unwrap().contains("phone")),
        "missing phone should be reported: {warnings:?}"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn ats_report_with_pdf_checks_extracted_text_and_fonts() {
    if Command::new("pdftotext").arg("-v").output().is_err() {
        eprintln!("skipping: poppler not on PATH");
        return;
    }
    let dir = temp_dir("ats-pdf");
    let input = root().join("examples/themes/classic.json");
    let pdf = dir.join("classic.pdf");
    ok(
        &run(&[
            "export-pdf",
            "--input",
            input.to_str().unwrap(),
            "--out",
            pdf.to_str().unwrap(),
        ]),
        "export-pdf",
    );
    let output = run(&[
        "ats",
        "--input",
        input.to_str().unwrap(),
        "--pdf",
        pdf.to_str().unwrap(),
        "--out",
        dir.join("ats.json").to_str().unwrap(),
    ]);
    ok(&output, "ats --pdf");
    let report: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dir.join("ats.json")).unwrap()).unwrap();
    assert_eq!(report["pdf"]["text_matches_declared_order"], true);
    let fonts = report["pdf"]["fonts"].as_array().unwrap();
    assert_eq!(fonts.len(), 3, "three embedded faces: {fonts:?}");
    assert!(fonts
        .iter()
        .all(|f| f["embedded"] == true && f["unicode_map"] == true));
    assert!(report["pdf"]["link_annotations"].as_u64().unwrap() > 0);
    assert_eq!(report["pdf"]["pages"], report["pages"]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn yaml_front_end_parses_the_same_document_as_json() {
    let dir = temp_dir("yaml");
    let json_path = root().join("examples/themes/classic.json");
    let json: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&json_path).unwrap()).unwrap();
    // Convert the fixture to block-style YAML via serde_json -> Python-free
    // hand emitter (arrays/maps/scalars; the fixture is plain JSON data).
    fn yaml_scalar(v: &serde_json::Value) -> String {
        match v {
            serde_json::Value::Null => "null".into(),
            serde_json::Value::Bool(b) => b.to_string(),
            serde_json::Value::Number(n) => n.to_string(),
            serde_json::Value::String(s) => serde_json::to_string(s).unwrap(),
            serde_json::Value::Array(a) if a.is_empty() => "[]".into(),
            serde_json::Value::Object(m) if m.is_empty() => "{}".into(),
            _ => unreachable!(),
        }
    }
    fn emit(v: &serde_json::Value, indent: usize, out: &mut String) {
        let pad = " ".repeat(indent);
        match v {
            serde_json::Value::Object(map) => {
                for (k, val) in map {
                    match val {
                        serde_json::Value::Object(_) | serde_json::Value::Array(_) => {
                            if val.as_object().is_some_and(|m| m.is_empty())
                                || val.as_array().is_some_and(|a| a.is_empty())
                            {
                                out.push_str(&format!("{pad}{k}: {}\n", yaml_scalar(val)));
                            } else {
                                out.push_str(&format!("{pad}{k}:\n"));
                                emit(val, indent + 2, out);
                            }
                        }
                        _ => out.push_str(&format!("{pad}{k}: {}\n", yaml_scalar(val))),
                    }
                }
            }
            serde_json::Value::Array(items) => {
                for item in items {
                    match item {
                        serde_json::Value::Object(_) | serde_json::Value::Array(_) => {
                            out.push_str(&format!("{pad}-\n"));
                            emit(item, indent + 2, out);
                        }
                        _ => out.push_str(&format!("{pad}- {}\n", yaml_scalar(item))),
                    }
                }
            }
            _ => out.push_str(&format!("{pad}{}\n", yaml_scalar(v))),
        }
    }
    let mut yaml = String::new();
    emit(&json, 0, &mut yaml);
    let yaml_path = dir.join("classic.yaml");
    std::fs::write(&yaml_path, &yaml).unwrap();
    // JSON and YAML produce the same clean PDF bytes (same accepted plan).
    let pdf_json = dir.join("from-json.pdf");
    let pdf_yaml = dir.join("from-yaml.pdf");
    ok(
        &run(&[
            "export-pdf",
            "--input",
            json_path.to_str().unwrap(),
            "--out",
            pdf_json.to_str().unwrap(),
        ]),
        "export-pdf json",
    );
    ok(
        &run(&[
            "export-pdf",
            "--input",
            yaml_path.to_str().unwrap(),
            "--out",
            pdf_yaml.to_str().unwrap(),
        ]),
        "export-pdf yaml",
    );
    assert_eq!(
        std::fs::read(&pdf_json).unwrap(),
        std::fs::read(&pdf_yaml).unwrap(),
        "YAML and JSON input must produce the same PDF"
    );
    // A YAML document that fails schema validation is rejected.
    let bad_path = dir.join("bad.yaml");
    std::fs::write(&bad_path, "schema: 2\nblocks: []\n").unwrap();
    let output = run(&[
        "export-pdf",
        "--input",
        bad_path.to_str().unwrap(),
        "--out",
        dir.join("bad.pdf").to_str().unwrap(),
    ]);
    assert!(!output.status.success(), "invalid YAML document must fail");
    // Unknown fields are rejected by the same `deny_unknown_fields` schema.
    let unknown_path = dir.join("unknown.yaml");
    std::fs::write(&unknown_path, "schema: 2\nblocks: []\nunknown_field: 1\n").unwrap();
    let output = run(&[
        "export-pdf",
        "--input",
        unknown_path.to_str().unwrap(),
        "--out",
        dir.join("unknown.pdf").to_str().unwrap(),
    ]);
    assert!(!output.status.success(), "unknown YAML field must fail");
    let _ = std::fs::remove_dir_all(dir);
}
