//! `fonts`, `preview` and `serve` command entry points.

use crate::{apply_charset, bundle, flags, load_book, preview, themes};
use anyhow::{ensure, Context, Result};
use resume_model::*;
use std::path::{Path, PathBuf};

pub fn fonts_cmd(args: &[String]) -> Result<()> {
    let mut options = flags(args)?;
    let fonts = options.remove("--fonts").map(PathBuf::from);
    let input = options.remove("--input").map(PathBuf::from);
    ensure!(options.is_empty(), "unknown fonts options");
    let book = load_book(fonts)?;
    let mut report = serde_json::json!({
        "schema": 1,
        "source": book.source(),
        "family": book.family(),
        "faces": [
            {"face": "regular", "sha256": book.hash(Face::Regular)},
            {"face": "bold", "sha256": book.hash(Face::Bold)},
            {"face": "italic", "sha256": book.hash(Face::Italic)},
        ],
    });
    if let Some(input) = input {
        let doc: Document = bundle::read_json(&input)?;
        // Every character of the document's text, header and right/label
        // fields: the font-coverage diagnostic lists what the faces lack.
        let mut text = String::new();
        for cell in &doc.header {
            for line in &cell.lines {
                text.push_str(&resume_model::text(line));
            }
        }
        for b in &doc.blocks {
            text.push_str(&resume_model::text(&b.spans));
            text.push_str(&resume_model::text(&b.right));
            text.push_str(&resume_model::text(&b.label));
        }
        let mut missing = vec![];
        for (name, face) in [
            ("regular", Face::Regular),
            ("bold", Face::Bold),
            ("italic", Face::Italic),
        ] {
            let chars = book.missing_chars(face, &text);
            if !chars.is_empty() {
                missing.push(serde_json::json!({
                    "face": name,
                    "missing": chars.iter().map(|c| format!("U+{:04X}", *c as u32)).collect::<Vec<_>>(),
                }));
            }
        }
        report["missing_glyphs"] = serde_json::Value::Array(missing);
        report["charset"] = serde_json::json!(doc
            .profile
            .as_ref()
            .map(|p| p.charset)
            .unwrap_or_default());
    }
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(())
}

pub fn preview_cmd(args: &[String]) -> Result<()> {
    let mut options = flags(args)?;
    let input = PathBuf::from(options.remove("--input").context("--input is required")?);
    let out = PathBuf::from(options.remove("--out").context("--out is required")?);
    let theme = options.remove("--theme");
    let theme_dir = themes::theme_dir(options.remove("--themes-dir").map(PathBuf::from));
    let mut doc: Document = bundle::read_json(&input)?;
    if let Some(name) = &theme {
        doc = themes::apply_to(&doc, &theme_dir, name)?;
    }
    let mut p = match options.remove("--profile") {
        Some(path) => bundle::read_json(Path::new(&path))?,
        None => doc.profile.clone().unwrap_or_default(),
    };
    if let Some(max) = options.remove("--max-pages") {
        p.max_pages = max.parse()?;
    }
    let charset = options.remove("--charset");
    apply_charset(&mut p, &mut doc, charset)?;
    let fonts = options.remove("--fonts").map(PathBuf::from);
    ensure!(options.is_empty(), "unknown preview options");
    let book = load_book(fonts)?;
    doc.validate()?;
    p.validate()?;
    let plan = resume_layout::layout(&doc, &p, &book)?;
    let title = input
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("preview");
    preview::server::write_preview(&doc, &p, &plan, &out, title)?;
    println!(
        "Preview ({} page(s)): {}",
        plan.pages,
        out.display()
    );
    Ok(())
}

pub fn serve_cmd(args: &[String]) -> Result<()> {
    let mut options = flags(args)?;
    let input = PathBuf::from(options.remove("--input").context("--input is required")?);
    let out = options.remove("--out").map(PathBuf::from);
    let theme = options.remove("--theme");
    let theme_dir = themes::theme_dir(options.remove("--themes-dir").map(PathBuf::from));
    let fonts = options.remove("--fonts").map(PathBuf::from);
    let max_pages = match options.remove("--max-pages") {
        Some(max) => Some(max.parse()?),
        None => None,
    };
    let host = options.remove("--host").unwrap_or_else(|| "127.0.0.1".into());
    let port: u16 = match options.remove("--port") {
        Some(p) => p.parse().context("invalid --port")?,
        None => 8787,
    };
    ensure!(options.is_empty(), "unknown serve options");
    preview::server::serve(preview::server::Config {
        input,
        out,
        theme,
        theme_dir,
        fonts,
        max_pages,
        host,
        port,
    })
}

