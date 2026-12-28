use anyhow::{bail, ensure, Context, Result};
use resume_model::*;
use std::{
    path::Path,
    process::{Command, Stdio},
};

fn normalized(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}
pub fn expected_text(doc: &Document, p: &Profile, plan: &Plan) -> String {
    let mut expected = vec![];
    for page in 0..plan.pages {
        if page == 0 || p.repeat_header {
            for c in &doc.header {
                for line in &c.lines {
                    expected.push(text(line));
                }
            }
        }
        for (spec, _) in doc
            .blocks
            .iter()
            .zip(&plan.blocks)
            .filter(|(_, b)| b.page == page)
        {
            let mut content = text(&spec.label) + &text(&spec.spans);
            if !spec.right.is_empty() {
                content.push(' ');
                content.push_str(&text(&spec.right));
            }
            expected.push(content);
        }
    }
    normalized(&expected.join("\n"))
}
pub fn audit_pdf(path: &Path, doc: &Document, p: &Profile, plan: &Plan) -> Result<String> {
    // Start the only external Poppler process first and do the in-process
    // structure/font/geometry audit while it extracts text.
    let child = Command::new("pdftotext")
        .arg("-raw")
        .arg(path)
        .arg("-")
        .stdout(Stdio::piped())
        .spawn()
        .context("pdftotext is required (install poppler-utils)")?;
    let checked = (|| -> Result<(usize, usize)> {
        let bytes = std::fs::read(path)?;
        resume_pdf::audit_pdf_bytes(&bytes, plan)
    })();
    let out = child.wait_with_output().context("wait for pdftotext")?;
    let (cluster_count, links) = checked?;
    ensure!(
        out.status.success(),
        "pdftotext: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let actual = normalized(&String::from_utf8(out.stdout)?);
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
