//! Local preview/editor server (`rattle-resume serve`).
//!
//! A single-threaded HTTP/1.1 server bound to localhost by default. It serves
//! the embedded editor page and a small JSON API:
//!
//! - `GET  /`            the editor page (form-based block editing, drag
//!                       ordering, theme picker, live SVG preview, PDF export)
//! - `GET  /api/state`   `{doc, theme, themes, input, fonts}`
//! - `POST /api/render`  body `{doc, theme}` → `{ok, pages: [svg…]}` or
//!                       `{ok:false, error}` — validate, lay out and render
//! - `POST /api/pdf`     body `{doc, theme}` → the PDF bytes
//! - `POST /api/save`    body `{doc}` → writes the document JSON to the
//!                       `--out` path (or the `--input` path)
//!
//! The server computes nothing new: every request runs the same validation,
//! layout and PDF emission as the CLI. It never writes anything except the
//! document file on `/api/save`, and only listens on the given host.

use super::pages_svg;
use crate::bundle;
use crate::themes;
use anyhow::{Context, Result};
use resume_fonts::FontBook;
use resume_model::*;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};

pub struct Config {
    pub input: PathBuf,
    pub out: Option<PathBuf>,
    pub theme: Option<String>,
    pub theme_dir: PathBuf,
    pub fonts: Option<PathBuf>,
    pub max_pages: Option<usize>,
    pub host: String,
    pub port: u16,
}

struct State {
    config: Config,
    book: FontBook,
    initial: Document,
}

const EDITOR_HTML: &str = include_str!("editor.html");

/// Apply a theme (when named) to `doc`, fixing up the theme's layout leaf
/// order when the editor reordered the blocks.
fn prepare(doc: &mut Document, theme: Option<&str>, state: &State) -> Result<()> {
    if let Some(name) = theme {
        let preset = themes::load(&state.config.theme_dir, name)?;
        let mut applied = preset.apply(doc);
        // The editor may reorder blocks: the layout leaves keep their slots
        // but take the new document order.
        if let Some(layout) = applied.layout.as_mut() {
            let ids: Vec<String> = applied.blocks.iter().map(|b| b.id.clone()).collect();
            reassign_leaf_ids(layout, &ids);
        }
        *doc = applied;
    }
    Ok(())
}

/// Rewrite the `ids` of the layout's blocks leaves with `ids` in traversal
/// order, keeping each leaf's capacity (a leaf keeps its slot count).
fn reassign_leaf_ids(node: &mut LayoutNode, ids: &[String]) {
    let mut next = 0usize;
    fn visit(node: &mut LayoutNode, ids: &[String], next: &mut usize) {
        if node.kind == NodeKind::Blocks {
            let take = node.ids.len();
            let end = (*next + take).min(ids.len());
            node.ids = ids[*next..end].to_vec();
            *next = end;
        }
        for child in node.children.iter_mut() {
            visit(child, ids, next);
        }
    }
    visit(node, ids, &mut next);
}

/// The theme for a request: the posted `theme` (an empty string means none)
/// or the server's `--theme` when the field is absent.
fn request_theme(value: &serde_json::Value, state: &State) -> Option<String> {
    match value.get("theme").and_then(serde_json::Value::as_str) {
        Some("") => None,
        Some(name) => Some(name.to_string()),
        None => state.config.theme.clone(),
    }
}

fn layout_doc(doc: &Document, state: &State) -> Result<(Document, Profile, Plan)> {
    let mut p = doc.profile.clone().unwrap_or_default();
    if let Some(max) = state.config.max_pages {
        p.max_pages = max;
    }
    doc.validate()?;
    p.validate()?;
    let plan = resume_layout::layout(doc, &p, &state.book)?;
    Ok((doc.clone(), p, plan))
}

fn render_json(state: &State, body: &[u8]) -> Vec<u8> {
    let reply = (|| -> Result<serde_json::Value> {
        let value: serde_json::Value = serde_json::from_slice(body).context("parse request JSON")?;
        let mut doc: Document =
            serde_json::from_value(value.get("doc").cloned().context("body needs doc")?)
                .context("document does not match the model")?;
        let theme = request_theme(&value, state);
        prepare(&mut doc, theme.as_deref(), state)?;
        let (doc, p, plan) = layout_doc(&doc, state)?;
        let pages = pages_svg(&doc, &p, &plan);
        Ok(serde_json::json!({
            "ok": true,
            "pages": pages,
            "page_count": plan.pages,
            "theme": theme,
        }))
    })();
    match reply {
        Ok(value) => serde_json::to_vec(&value).unwrap_or_default(),
        Err(error) => serde_json::to_vec(&serde_json::json!({
            "ok": false,
            "error": format!("{error:#}"),
        }))
        .unwrap_or_default(),
    }
}

fn pdf_bytes(state: &State, body: &[u8]) -> Result<Vec<u8>> {
    let value: serde_json::Value = serde_json::from_slice(body).context("parse request JSON")?;
    let mut doc: Document =
        serde_json::from_value(value.get("doc").cloned().context("body needs doc")?)
            .context("document does not match the model")?;
    let theme = request_theme(&value, state);
    prepare(&mut doc, theme.as_deref(), state)?;
    let (doc, p, plan) = layout_doc(&doc, state)?;
    let accepted = resume_proof::accepted_from_layout_owned(doc, p, plan, String::new());
    resume_pdf::emit(&accepted, &state.book)
}

fn save_doc(state: &State, body: &[u8]) -> Result<PathBuf> {
    let value: serde_json::Value = serde_json::from_slice(body).context("parse request JSON")?;
    let doc: Document = serde_json::from_value(value.get("doc").cloned().context("body needs doc")?)
        .context("document does not match the model")?;
    doc.validate()?;
    let path = state
        .config
        .out
        .clone()
        .unwrap_or_else(|| state.config.input.clone());
    let mut text = serde_json::to_string_pretty(&doc)?;
    text.push('\n');
    let temporary = path.with_extension("json.tmp");
    std::fs::write(&temporary, &text)?;
    std::fs::rename(&temporary, &path)?;
    Ok(path)
}

fn state_json(state: &State) -> Vec<u8> {
    let themes: Vec<String> = themes::list(&state.config.theme_dir)
        .map(|list| list.into_iter().map(|(name, _)| name).collect())
        .unwrap_or_default();
    let value = serde_json::json!({
        "doc": state.initial,
        "theme": state.config.theme,
        "themes": themes,
        "input": state.config.input.display().to_string(),
        "fonts": state.book.source(),
        "family": state.book.family(),
    });
    serde_json::to_vec(&value).unwrap_or_default()
}

fn write_response(
    stream: &mut TcpStream,
    status: u16,
    content_type: &str,
    body: &[u8],
) -> Result<()> {
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        404 => "Not Found",
        405 => "Method Not Allowed",
        413 => "Payload Too Large",
        _ => "Error",
    };
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes())?;
    stream.write_all(body)?;
    stream.flush()?;
    Ok(())
}

fn handle(mut stream: TcpStream, state: &State) -> Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut request_line = String::new();
    if reader.read_line(&mut request_line)? == 0 {
        return Ok(());
    }
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("").to_string();
    let path = parts.next().unwrap_or("/").to_string();
    let mut content_length = 0usize;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        if let Some(rest) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            content_length = rest.trim().parse().unwrap_or(0);
        }
    }
    if content_length > 8 * 1024 * 1024 {
        return write_response(&mut stream, 413, "application/json", b"{\"ok\":false,\"error\":\"request too large\"}");
    }
    let mut body = vec![0u8; content_length];
    if content_length > 0 {
        reader.read_exact(&mut body)?;
    }
    let path = path.split('?').next().unwrap_or("/").to_string();
    match (method.as_str(), path.as_str()) {
        ("GET", "/") | ("GET", "/index.html") => {
            write_response(&mut stream, 200, "text/html; charset=utf-8", EDITOR_HTML.as_bytes())
        }
        ("GET", "/api/state") => write_response(&mut stream, 200, "application/json", &state_json(state)),
        ("POST", "/api/render") => {
            let reply = render_json(state, &body);
            write_response(&mut stream, 200, "application/json", &reply)
        }
        ("POST", "/api/pdf") => match pdf_bytes(state, &body) {
            Ok(bytes) => write_response(&mut stream, 200, "application/pdf", &bytes),
            Err(error) => {
                let reply = serde_json::json!({"ok": false, "error": format!("{error:#}")});
                write_response(&mut stream, 400, "application/json", &serde_json::to_vec(&reply)?)
            }
        },
        ("POST", "/api/save") => match save_doc(state, &body) {
            Ok(path) => {
                let reply = serde_json::json!({"ok": true, "path": path.display().to_string()});
                write_response(&mut stream, 200, "application/json", &serde_json::to_vec(&reply)?)
            }
            Err(error) => {
                let reply = serde_json::json!({"ok": false, "error": format!("{error:#}")});
                write_response(&mut stream, 400, "application/json", &serde_json::to_vec(&reply)?)
            }
        },
        ("GET", _) => write_response(&mut stream, 404, "application/json", b"{\"ok\":false,\"error\":\"not found\"}"),
        _ => write_response(&mut stream, 405, "application/json", b"{\"ok\":false,\"error\":\"method not allowed\"}"),
    }
}

/// Run the server until the process is stopped (Ctrl-C).
pub fn serve(config: Config) -> Result<()> {
    let input: Document = bundle::read_json(&config.input)?;
    input.validate()?;
    let book = match &config.fonts {
        Some(dir) => FontBook::from_dir(dir)?,
        None => FontBook::bundled()?,
    };
    let address = format!("{}:{}", config.host, config.port);
    let listener = TcpListener::bind(&address).with_context(|| format!("bind {address}"))?;
    let bound = listener.local_addr()?;
    println!("rattle-resume editor: http://{bound}/");
    let state = State {
        config,
        book,
        initial: input,
    };
    for stream in listener.incoming() {
        let Ok(stream) = stream else { continue };
        let _ = handle(stream, &state);
    }
    Ok(())
}

/// Write a static preview HTML file (`rattle-resume preview --out FILE.html`).
pub fn write_preview(
    doc: &Document,
    p: &Profile,
    plan: &Plan,
    path: &Path,
    title: &str,
) -> Result<()> {
    let pages = pages_svg(doc, p, plan);
    let html = crate::preview::preview_html(title, &pages);
    std::fs::write(path, html).with_context(|| format!("write {}", path.display()))?;
    Ok(())
}
