//! Tests for the local preview (`preview`) and editor server (`serve`).

use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Child, Command, Output, Stdio},
    time::{Duration, Instant},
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
        "rattle-resume-preview-{}-{label}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn preview_writes_html_with_one_svg_per_page_and_source_text() {
    let dir = temp_dir("html");
    let out = dir.join("classic.html");
    ok(
        &run(&[
            "preview",
            "--input",
            root().join("examples/themes/classic.json").to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
            "--theme",
            "classic",
        ]),
        "preview",
    );
    let html = std::fs::read_to_string(&out).unwrap();
    assert!(html.starts_with("<!DOCTYPE html>"));
    assert_eq!(html.matches("<svg ").count(), 1, "one page → one SVG");
    assert_eq!(html.matches("</svg>").count(), 1);
    // The classic fixture's text and links are in the preview.
    for expected in ["Jane Doe", "Skills", "Work Experience", "Example Institute of Technology"] {
        assert!(html.contains(expected), "preview misses {expected:?}");
    }
    assert!(html.contains("<a href=\"https://"), "links in the preview");
    assert!(html.contains("viewBox=\"0 0 612.000 792.000\""), "letter page");
    // A multi-page document gets one SVG per page.
    let out = dir.join("cv.html");
    ok(
        &run(&[
            "preview",
            "--input",
            root().join("examples/cv.json").to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ]),
        "preview cv",
    );
    let html = std::fs::read_to_string(&out).unwrap();
    assert!(html.matches("<svg ").count() >= 2, "multi-page preview");
    // A document header renders into the SVG as text runs.
    let html = std::fs::read_to_string(&out).unwrap();
    assert!(html.contains("Jane Doe") || html.contains("Experience"), "cv text");
    // The preview needs no checker and no Poppler.
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn preview_rejects_an_invalid_document() {
    let dir = temp_dir("bad");
    let input = dir.join("bad.json");
    std::fs::write(&input, r#"{"schema": 2, "blocks": []}"#).unwrap();
    let output = run(&[
        "preview",
        "--input",
        input.to_str().unwrap(),
        "--out",
        dir.join("bad.html").to_str().unwrap(),
    ]);
    assert!(!output.status.success());
    assert!(!dir.join("bad.html").exists());
    let _ = std::fs::remove_dir_all(dir);
}

/// A free localhost port (bind :0, read the port, drop the listener).
fn free_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.local_addr().unwrap().port()
}

fn http(port: u16, method: &str, path: &str, body: Option<&str>) -> (u16, Vec<u8>) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(30)))
        .unwrap();
    let body = body.unwrap_or("");
    let request = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(request.as_bytes()).unwrap();
    let mut response = Vec::new();
    stream.read_to_end(&mut response).unwrap();
    let text = String::from_utf8_lossy(&response);
    let status: u16 = text
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let body_at = response
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .map(|i| i + 4)
        .unwrap_or(response.len());
    (status, response[body_at..].to_vec())
}

struct Server {
    child: Child,
    port: u16,
}

impl Server {
    fn start(input: &str, extra: &[&str]) -> Self {
        let port = free_port();
        let port_text = port.to_string();
        let mut args: Vec<&str> = vec![
            "serve",
            "--input",
            input,
            "--host",
            "127.0.0.1",
            "--port",
            &port_text,
        ];
        args.extend_from_slice(extra);
        let child = Command::new(bin())
            .current_dir(root())
            .env_remove("RATTLE_CHECKER")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .args(&args)
            .spawn()
            .unwrap();
        let server = Self { child, port };
        let started = Instant::now();
        loop {
            if TcpStream::connect(("127.0.0.1", port)).is_ok() {
                return server;
            }
            assert!(
                started.elapsed() < Duration::from_secs(20),
                "server did not start"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn serve_editor_renders_validates_saves_and_exports_pdf() {
    let dir = temp_dir("serve");
    let input = dir.join("doc.json");
    let out = dir.join("saved.json");
    let source = root().join("examples/resume.json");
    std::fs::copy(&source, &input).unwrap();
    let server = Server::start(
        input.to_str().unwrap(),
        &["--out", out.to_str().unwrap()],
    );
    // The editor page and the state endpoint.
    let (status, html) = http(server.port, "GET", "/", None);
    assert_eq!(status, 200);
    let html = String::from_utf8_lossy(&html).to_string();
    assert!(html.contains("rattle-resume editor"));
    assert!(html.contains("draggable"));
    assert!(html.contains("/api/render"));
    let (status, state) = http(server.port, "GET", "/api/state", None);
    assert_eq!(status, 200);
    let state: serde_json::Value = serde_json::from_slice(&state).unwrap();
    assert!(state["doc"]["blocks"].as_array().unwrap().len() > 3);
    assert!(state["themes"]
        .as_array()
        .unwrap()
        .iter()
        .any(|t| t == "classic"));
    assert_eq!(state["input"].as_str().unwrap(), input.to_str().unwrap());

    // Render: the edited document is laid out and returns SVG pages.
    let doc = state["doc"].clone();
    let body = serde_json::json!({"doc": doc, "theme": null}).to_string();
    let (status, reply) = http(server.port, "POST", "/api/render", Some(&body));
    assert_eq!(status, 200);
    let reply: serde_json::Value = serde_json::from_slice(&reply).unwrap();
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(reply["pages"].as_array().unwrap().len(), 1);
    assert!(reply["pages"][0].as_str().unwrap().contains("Jane Doe"));

    // A form edit (new text) is reflected in the next render.
    let mut edited = doc.clone();
    edited["blocks"][1]["spans"][0]["text"] = serde_json::json!("Edited by the form");
    let body = serde_json::json!({"doc": edited, "theme": null}).to_string();
    let (status, reply) = http(server.port, "POST", "/api/render", Some(&body));
    assert_eq!(status, 200);
    let reply: serde_json::Value = serde_json::from_slice(&reply).unwrap();
    assert_eq!(reply["ok"], true, "{reply}");
    assert!(reply["pages"][0]
        .as_str()
        .unwrap()
        .contains("Edited by the form"));

    // Drag ordering: reverse the blocks (keeping a section heading first so
    // keep_next stays valid) and re-render.
    let mut reordered = doc.clone();
    let blocks = reordered["blocks"].as_array_mut().unwrap();
    blocks.swap(1, 2);
    let body = serde_json::json!({"doc": reordered, "theme": null}).to_string();
    let (status, reply) = http(server.port, "POST", "/api/render", Some(&body));
    assert_eq!(status, 200);
    let reply: serde_json::Value = serde_json::from_slice(&reply).unwrap();
    assert_eq!(reply["ok"], true, "{reply}");

    // An invalid document is rejected with a message, not a crash.
    let mut bad = doc.clone();
    bad["blocks"] = serde_json::json!([]);
    let body = serde_json::json!({"doc": bad, "theme": null}).to_string();
    let (status, reply) = http(server.port, "POST", "/api/render", Some(&body));
    assert_eq!(status, 200);
    let reply: serde_json::Value = serde_json::from_slice(&reply).unwrap();
    assert_eq!(reply["ok"], false);
    assert!(reply["error"].as_str().unwrap().contains("blocks"));

    // Theme selection: a theme supplies the profile and layout.
    let themed = serde_json::json!({"doc": doc, "theme": "classic"}).to_string();
    let (status, reply) = http(server.port, "POST", "/api/render", Some(&themed));
    assert_eq!(status, 200);
    let reply: serde_json::Value = serde_json::from_slice(&reply).unwrap();
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(reply["theme"], "classic");

    // PDF export returns a PDF.
    let (status, _) = http(server.port, "POST", "/api/pdf", Some(&body));
    assert_eq!(status, 400, "invalid doc → 400");
    let (status, pdf) = http(server.port, "POST", "/api/pdf", Some(&themed));
    assert_eq!(status, 200);
    assert!(pdf.starts_with(b"%PDF-"), "PDF export from the editor");

    // Save writes the document JSON to --out, keeping the input untouched.
    let saved_body = serde_json::json!({"doc": edited}).to_string();
    let (status, reply) = http(server.port, "POST", "/api/save", Some(&saved_body));
    assert_eq!(status, 200);
    let reply: serde_json::Value = serde_json::from_slice(&reply).unwrap();
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(reply["path"].as_str().unwrap(), out.to_str().unwrap());
    let saved: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&out).unwrap()).unwrap();
    assert_eq!(saved["blocks"][1]["spans"][0]["text"], "Edited by the form");
    let original: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&input).unwrap()).unwrap();
    assert_ne!(original["blocks"][1]["spans"][0]["text"], "Edited by the form");

    // Unknown paths are 404s.
    let (status, _) = http(server.port, "GET", "/nope", None);
    assert_eq!(status, 404);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn serve_reorders_theme_blocks_without_breaking_the_layout_tree() {
    let dir = temp_dir("serve-theme");
    let input = dir.join("doc.json");
    std::fs::copy(root().join("examples/themes/classic.json"), &input).unwrap();
    let server = Server::start(input.to_str().unwrap(), &["--theme", "classic"]);
    let (_, state) = http(server.port, "GET", "/api/state", None);
    let state: serde_json::Value = serde_json::from_slice(&state).unwrap();
    assert_eq!(state["theme"], "classic");
    let mut doc = state["doc"].clone();
    // Swap two blocks inside the first section (skills and skill-1): the
    // theme layout lists ids in document order, so the server must move the
    // ids to the new order rather than reject the document.
    let blocks = doc["blocks"].as_array_mut().unwrap();
    blocks.swap(1, 2);
    let body = serde_json::json!({"doc": doc, "theme": "classic"}).to_string();
    let (status, reply) = http(server.port, "POST", "/api/render", Some(&body));
    assert_eq!(status, 200);
    let reply: serde_json::Value = serde_json::from_slice(&reply).unwrap();
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(reply["page_count"], 1);
    let _ = std::fs::remove_dir_all(dir);
}
