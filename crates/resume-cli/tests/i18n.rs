//! Tests for the charset policy, user-supplied fonts and the font-coverage
//! diagnostic (ROADMAP item 9).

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
        "rattle-resume-i18n-{}-{label}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A document with CJK text and the `any` charset.
const CJK: &str = r#"{
  "schema": 2,
  "profile": { "charset": "any", "max_pages": 2 },
  "header": [
    { "lines": [ [{ "text": "GitHub", "face": "bold", "link": "https://github.com/example" }] ] },
    { "lines": [ [{ "text": "田中 太郎", "face": "bold" }], [{ "text": "ソフトウェアエンジニア" }], [{ "text": "taro@example.invalid", "link": "mailto:taro@example.invalid" }] ] },
    { "lines": [ [{ "text": "東京, 日本" }] ] }
  ],
  "blocks": [
    { "id": "s", "kind": "section", "spans": [ { "text": "職歴" } ], "max_lines": 1, "keep_next": true },
    { "id": "b1", "kind": "bullet", "spans": [ { "text": "日本語のテキストが自動的に折り返されることを確認するための長い文章です。これは二行目に続きます。" } ], "max_lines": 2 }
  ]
}"#;

#[test]
fn charset_any_accepts_cjk_text_and_the_latin_default_rejects_it() {
    let dir = temp_dir("charset");
    let input = dir.join("cjk.json");
    std::fs::write(&input, CJK).unwrap();
    // The Latin policy rejects the CJK characters ...
    let output = run(&[
        "export-rattle",
        "--input",
        input.to_str().unwrap(),
        "--out",
        dir.join("cjk.rr1").to_str().unwrap(),
    ]);
    assert!(!output.status.success());
    // The Latin policy rejects the CJK characters at validation ...
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("unsupported character")
            || String::from_utf8_lossy(&output.stderr).contains("missing glyph"),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    // ... and the layout runs with the `any` policy until the bundled font
    // (which has no CJK glyphs) reports the missing glyph.
    let output = run(&[
        "export-rattle",
        "--input",
        input.to_str().unwrap(),
        "--out",
        dir.join("cjk.rr1").to_str().unwrap(),
        "--charset",
        "any",
    ]);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("missing glyph U+"), "{stderr}");
    // A Latin document with `--charset any` still exports.
    let output = run(&[
        "export-pdf",
        "--input",
        root().join("examples/resume.json").to_str().unwrap(),
        "--out",
        dir.join("any.pdf").to_str().unwrap(),
        "--charset",
        "any",
    ]);
    ok(&output, "export-pdf --charset any");
    // `--charset` is validated.
    let output = run(&[
        "export-pdf",
        "--input",
        root().join("examples/resume.json").to_str().unwrap(),
        "--out",
        dir.join("x.pdf").to_str().unwrap(),
        "--charset",
        "klingon",
    ]);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("unknown charset"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn user_font_directory_is_used_and_its_hashes_are_reported() {
    let dir = temp_dir("fonts");
    let fonts = dir.join("fonts");
    std::fs::create_dir_all(&fonts).unwrap();
    // The bundled faces under a user directory, with .ttf/.otf/.otf names.
    std::fs::copy(root().join("assets/fonts/regular.otf"), fonts.join("regular.ttf")).unwrap();
    std::fs::copy(root().join("assets/fonts/bold.otf"), fonts.join("bold.otf")).unwrap();
    std::fs::copy(root().join("assets/fonts/italic.otf"), fonts.join("italic.otf")).unwrap();
    let output = run(&["fonts", "--fonts", fonts.to_str().unwrap()]);
    ok(&output, "fonts --fonts");
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["source"], "user");
    assert_eq!(report["family"], "Linux Libertine O");
    let hashes: Vec<&str> = report["faces"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["sha256"].as_str().unwrap())
        .collect();
    assert_eq!(hashes[0], hashes[0].to_lowercase());
    // The same bytes as the bundled faces: the PDF is byte-identical to the
    // bundled export.
    let a = dir.join("user.pdf");
    let b = dir.join("bundled.pdf");
    ok(
        &run(&[
            "export-pdf",
            "--input",
            root().join("examples/resume.json").to_str().unwrap(),
            "--out",
            a.to_str().unwrap(),
            "--fonts",
            fonts.to_str().unwrap(),
        ]),
        "export-pdf --fonts",
    );
    ok(
        &run(&[
            "export-pdf",
            "--input",
            root().join("examples/resume.json").to_str().unwrap(),
            "--out",
            b.to_str().unwrap(),
        ]),
        "export-pdf bundled",
    );
    assert_eq!(std::fs::read(&a).unwrap(), std::fs::read(&b).unwrap());
    // The bundled report says source=bundled.
    let output = run(&["fonts"]);
    ok(&output, "fonts");
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["source"], "bundled");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn user_font_directory_contract_errors_are_clear() {
    let dir = temp_dir("fonts-bad");
    let output = run(&["fonts", "--fonts", dir.join("missing").to_str().unwrap()]);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("needs regular.otf|.ttf|.ttc"));
    // A 2048-UPEM face is outside the static 1000-UPEM contract.
    let fonts = dir.join("dejavu");
    std::fs::create_dir_all(&fonts).unwrap();
    let dejavu = Path::new("/usr/share/fonts/truetype/dejavu/DejaVuSerif.ttf");
    if dejavu.is_file() {
        std::fs::copy(
            root().join("assets/fonts/bold.otf"),
            fonts.join("bold.otf"),
        )
        .unwrap();
        std::fs::copy(
            root().join("assets/fonts/italic.otf"),
            fonts.join("italic.otf"),
        )
        .unwrap();
        std::fs::copy(dejavu, fonts.join("regular.ttf")).unwrap();
        let output = run(&["fonts", "--fonts", fonts.to_str().unwrap()]);
        assert!(!output.status.success());
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("static 1000-UPEM"),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn fonts_diagnostic_lists_missing_glyphs_per_face() {
    let dir = temp_dir("coverage");
    let input = dir.join("cjk.json");
    std::fs::write(&input, CJK).unwrap();
    let output = run(&[
        "fonts",
        "--input",
        input.to_str().unwrap(),
    ]);
    ok(&output, "fonts --input");
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["charset"], "any");
    let missing = report["missing_glyphs"].as_array().unwrap();
    assert_eq!(missing.len(), 3, "all three faces lack the CJK glyphs");
    for face in missing {
        let list = face["missing"].as_array().unwrap();
        assert!(list.iter().any(|c| c == "U+7530"), "田: {face}");
        assert!(list.iter().any(|c| c == "U+8077"), "職: {face}");
    }
    // A Latin document: no missing glyphs.
    let output = run(&[
        "fonts",
        "--input",
        root().join("examples/resume.json").to_str().unwrap(),
    ]);
    ok(&output, "fonts --input latin");
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["missing_glyphs"].as_array().unwrap().len(), 0);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn import_text_keeps_cjk_text_with_charset_any() {
    let dir = temp_dir("import-cjk");
    let input = dir.join("resume.md");
    std::fs::write(&input, "# 田中 太郎\n\n## 職歴\n\n- エンジニア\n").unwrap();
    let out = dir.join("doc.json");
    // Latin default: the CJK characters are replaced and reported.
    ok(
        &run(&[
            "import-text",
            "--input",
            input.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ]),
        "import-text latin",
    );
    let doc: serde_json::Value = serde_json::from_slice(&std::fs::read(&out).unwrap()).unwrap();
    let text: String = doc["blocks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["spans"][0]["text"].as_str().unwrap())
        .collect::<Vec<_>>()
        .join("|");
    assert!(!text.contains('田'), "latin replaced the CJK text: {text}");
    // `--charset any`: the CJK text is kept and the profile carries the policy.
    ok(
        &run(&[
            "import-text",
            "--input",
            input.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
            "--charset",
            "any",
        ]),
        "import-text any",
    );
    let doc: serde_json::Value = serde_json::from_slice(&std::fs::read(&out).unwrap()).unwrap();
    let text: String = doc["blocks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["spans"][0]["text"].as_str().unwrap())
        .collect::<Vec<_>>()
        .join("|");
    assert!(text.contains("田中 太郎"), "text: {text}");
    assert!(text.contains("職歴"), "text: {text}");
    assert_eq!(doc["profile"]["charset"], "any");
    // The imported CJK document validates, and the font diagnostic lists the
    // glyphs the bundled faces lack.
    let output = run(&["fonts", "--input", out.to_str().unwrap()]);
    ok(&output, "fonts --input imported");
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(!report["missing_glyphs"].as_array().unwrap().is_empty());
    let _ = std::fs::remove_dir_all(dir);
}
