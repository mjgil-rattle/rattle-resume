use anyhow::{bail, ensure, Context, Result};
use resume_model::*;
use std::{
    path::Path,
    process::{Child, Command, Stdio},
};

fn push_normalized(out: &mut String, value: &str) {
    for word in value.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
}

pub fn expected_text(doc: &Document, p: &Profile, plan: &Plan) -> String {
    let mut expected = String::new();
    for page in 0..plan.pages {
        if page == 0 || p.repeat_header {
            for c in &doc.header {
                for line in &c.lines {
                    push_normalized(&mut expected, &text(line));
                }
            }
        }
        for (spec, _) in doc
            .blocks
            .iter()
            .zip(&plan.blocks)
            .filter(|(_, b)| b.page == page || b.repeat_pages.contains(&page))
        {
            if spec.label.is_empty() {
                push_normalized(&mut expected, &text(&spec.spans));
            } else {
                let mut content = text(&spec.label);
                content.push_str(&text(&spec.spans));
                push_normalized(&mut expected, &content);
            }
            if !spec.right.is_empty() {
                push_normalized(&mut expected, &text(&spec.right));
            }
        }
    }
    expected
}

/// A Poppler `pdftotext` process started in parallel with in-process audit work.
pub struct PendingPdfText {
    child: Child,
}

/// Start the only external Poppler process so the caller can overlap other work
/// with its extraction.
pub fn start_pdftotext(path: &Path) -> Result<PendingPdfText> {
    let child = Command::new("pdftotext")
        .arg("-raw")
        .arg(path)
        .arg("-")
        .stdout(Stdio::piped())
        .spawn()
        .context("pdftotext is required (install poppler-utils)")?;
    Ok(PendingPdfText { child })
}

/// Finish the in-process structure/font/geometry audit and compare the
/// independent Poppler extraction against the expected reading order.
pub fn finish_pdf_text(
    pending: PendingPdfText,
    bytes: &[u8],
    doc: &Document,
    p: &Profile,
    plan: &Plan,
) -> Result<String> {
    let checked = resume_pdf::audit_pdf_bytes(bytes, plan);
    let out = pending
        .child
        .wait_with_output()
        .context("wait for pdftotext")?;
    let (cluster_count, links) = checked?;
    ensure!(
        out.status.success(),
        "pdftotext: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let extracted = String::from_utf8(out.stdout)?;
    let mut actual = String::new();
    push_normalized(&mut actual, &extracted);
    let expected = expected_text(doc, p, plan);
    if actual != expected {
        let at = actual
            .chars()
            .zip(expected.chars())
            .position(|(a, b)| a != b)
            .unwrap_or(actual.chars().count().min(expected.chars().count()));
        bail!("PDF extraction differs from semantic reading order at character {at}; expected {:?}, got {:?}",expected.chars().skip(at.saturating_sub(20)).take(80).collect::<String>(),actual.chars().skip(at.saturating_sub(20)).take(80).collect::<String>());
    }
    Ok(format!("pages={}; searchable text and reading order matched; fonts embedded with Unicode maps; links={links}; absolute cluster origins checked={cluster_count}\n", plan.pages))
}

pub fn audit_pdf(
    path: &Path,
    bytes: &[u8],
    doc: &Document,
    p: &Profile,
    plan: &Plan,
) -> Result<String> {
    let pending = start_pdftotext(path)?;
    finish_pdf_text(pending, bytes, doc, p, plan)
}
