//! ATS readability report (`rattle-resume ats`).
//!
//! A structured, deterministic report over the accepted plan and (optionally)
//! the exported PDF: the declared reading order, extracted text, link
//! targets, embedded fonts, heading structure, contact detection and parsing
//! warnings. The report is a diagnostic: it never changes the proof gate and
//! never rewrites content.

use anyhow::{ensure, Context, Result};
use resume_model::*;
use std::path::Path;

fn normalize(out: &mut String, value: &str) {
    for word in value.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
}

/// Lines of the semantic reading order, in declared order: per page, the
/// header lines (page 0 or `repeat_header`), then each block's label, body and
/// right column.
pub fn reading_lines(doc: &Document, p: &Profile, plan: &Plan) -> Vec<String> {
    let mut out = vec![];
    for page in 0..plan.pages {
        if page == 0 || p.repeat_header {
            for cell in &doc.header {
                for line in &cell.lines {
                    out.push(text(line));
                }
            }
        }
        for (spec, b) in doc
            .blocks
            .iter()
            .zip(&plan.blocks)
            .filter(|(_, b)| b.page == page || b.repeat_pages.contains(&page))
        {
            if !spec.label.is_empty() {
                out.push(text(&spec.label));
            }
            out.push(text(&spec.spans));
            if !spec.right.is_empty() {
                out.push(text(&spec.right));
            }
        }
    }
    out
}

/// All link targets in document order (header spans first, then blocks:
/// label, body, right).
pub fn links(doc: &Document) -> Vec<String> {
    let mut out = vec![];
    for cell in &doc.header {
        for line in &cell.lines {
            for span in line {
                if let Some(link) = &span.link {
                    out.push(link.clone());
                }
            }
        }
    }
    for b in &doc.blocks {
        for span in b.label.iter().chain(&b.spans).chain(&b.right) {
            if let Some(link) = &span.link {
                out.push(link.clone());
            }
        }
    }
    out
}

/// `true` when the text looks like an email address.
pub fn looks_like_email(text: &str) -> bool {
    let Some(at) = text.find('@') else {
        return false;
    };
    let local = &text[..at];
    let domain = &text[at + 1..];
    !local.is_empty()
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && !domain.contains(char::is_whitespace)
        && !local.contains(char::is_whitespace)
}

/// `true` when the text looks like a phone number (7+ digits, optional
/// punctuation).
pub fn looks_like_phone(text: &str) -> bool {
    let digits = text.chars().filter(|c| c.is_ascii_digit()).count();
    digits >= 7
        && text
            .chars()
            .all(|c| c.is_ascii_digit() || " -()+.ext".contains(c))
}

/// `true` when the text contains a web link.
pub fn looks_like_url(text: &str) -> bool {
    let t = text.trim();
    t.starts_with("http://")
        || t.starts_with("https://")
        || t.starts_with("www.")
        || t.contains(".com")
        || t.contains(".dev")
        || t.contains(".io")
        || t.contains(".org")
        || t.contains(".net")
        || t.starts_with("github.com/")
        || t.starts_with("linkedin.com/")
}

/// Headings of the plan: every `Section` block, in reading order.
pub fn headings(doc: &Document) -> Vec<String> {
    doc.blocks
        .iter()
        .filter(|b| b.kind == Kind::Section)
        .map(|b| text(&b.spans).trim().to_string())
        .collect()
}

/// A JSON ATS report over the document, profile and plan, plus the optional
/// PDF (its extracted text must match the declared order and its fonts/links
/// are counted).
pub fn report(
    doc: &Document,
    p: &Profile,
    plan: &Plan,
    pdf: Option<&Path>,
) -> Result<serde_json::Value> {
    let lines = reading_lines(doc, p, plan);
    let mut semantic = String::new();
    for line in &lines {
        normalize(&mut semantic, line);
    }
    let mut warnings: Vec<String> = vec![];
    if lines.is_empty() {
        warnings.push("document has no text".into());
    }
    let has_email = lines.iter().any(|l| looks_like_email(l));
    let has_phone = lines.iter().any(|l| looks_like_phone(l));
    if !has_email {
        warnings.push("no email address found in the extracted text".into());
    }
    if !has_phone {
        warnings.push("no phone number found in the extracted text".into());
    }
    let doc_links = links(doc);
    let heading_list = headings(doc);
    if heading_list.is_empty() {
        warnings.push("no section headings".into());
    }
    let mut pdf_info = serde_json::Value::Null;
    if let Some(path) = pdf {
        let bytes = std::fs::read(path).with_context(|| format!("read {}", path.display()))?;
        let (cluster_count, link_count) =
            resume_pdf::audit_pdf_bytes(&bytes, plan).context("PDF structure audit")?;
        let out = std::process::Command::new("pdftotext")
            .arg("-raw")
            .arg(path)
            .arg("-")
            .output()
            .context("pdftotext is required (install poppler-utils)")?;
        ensure!(
            out.status.success(),
            "pdftotext: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let extracted = String::from_utf8(out.stdout)?;
        let mut actual = String::new();
        normalize(&mut actual, &extracted);
        let text_matches = actual == semantic;
        if !text_matches {
            warnings.push("PDF extracted text differs from the declared reading order".into());
        }
        let fonts = resume_pdf::audit_embedded_fonts(&bytes)?;
        let info = pdf_info_from(path)?;
        pdf_info = serde_json::json!({
            "path": path.display().to_string(),
            "pages": info.pages,
            "text_matches_declared_order": text_matches,
            "extracted_word_count": extracted.split_whitespace().count(),
            "fonts": fonts,
            "link_annotations": link_count,
            "cluster_origins_checked": cluster_count,
        });
    }
    Ok(serde_json::json!({
        "schema": 1,
        "pages": plan.pages,
        "reading_order": lines,
        "word_count": semantic.split_whitespace().count(),
        "headings": heading_list,
        "contact": {
            "email": has_email,
            "phone": has_phone,
            "links": doc_links.len(),
        },
        "links": doc_links,
        "pdf": pdf_info,
        "warnings": warnings,
    }))
}

struct PdfInfo {
    pages: usize,
}

fn pdf_info_from(path: &Path) -> Result<PdfInfo> {
    let out = std::process::Command::new("pdfinfo")
        .arg(path)
        .output()
        .context("pdfinfo is required (install poppler-utils)")?;
    ensure!(
        out.status.success(),
        "pdfinfo: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = String::from_utf8(out.stdout)?;
    let pages = text
        .lines()
        .find_map(|l| l.strip_prefix("Pages:"))
        .and_then(|v| v.trim().parse().ok())
        .context("pdfinfo output has no Pages")?;
    Ok(PdfInfo { pages })
}
