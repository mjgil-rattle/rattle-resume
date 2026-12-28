use anyhow::{bail, ensure, Context, Result};
use resume_model::*;
use std::{path::Path, process::Command};

fn tool(name: &str, path: &Path, args: &[&str]) -> Result<String> {
    let output = Command::new(name)
        .args(args)
        .arg(path)
        .output()
        .with_context(|| format!("{name} is required for the PDF audit (install poppler-utils)"))?;
    ensure!(
        output.status.success(),
        "{name}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(String::from_utf8(output.stdout)?)
}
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
    let info = tool("pdfinfo", path, &[])?;
    let pages = info
        .lines()
        .find_map(|l| l.strip_prefix("Pages:"))
        .context("missing PDF page count")?
        .trim()
        .parse::<usize>()?;
    ensure!(
        pages == plan.pages,
        "PDF page count differs from checked plan"
    );
    ensure!(
        info.lines()
            .any(|l| l.starts_with("Tagged:") && l.ends_with("yes")),
        "missing PDF structure tags"
    );
    let out = Command::new("pdftotext")
        .arg("-raw")
        .arg(path)
        .arg("-")
        .output()
        .context("pdftotext is required (install poppler-utils)")?;
    ensure!(out.status.success(), "PDF text extraction failed");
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
    let fonts = tool("pdffonts", path, &[])?;
    for line in fonts.lines().skip(2).filter(|l| !l.trim().is_empty()) {
        let cols: Vec<_> = line.split_whitespace().collect();
        ensure!(
            cols.len() >= 5 && cols[cols.len() - 5] == "yes" && cols[cols.len() - 3] == "yes",
            "PDF font is not embedded or lacks Unicode mapping"
        );
    }
    let bytes = std::fs::read(path)?;
    let (cluster_count, links) = resume_pdf::audit_geometry(&bytes, plan)?;
    Ok(format!("pages={pages}; searchable text and reading order matched; fonts embedded with Unicode maps; links={links}; absolute cluster origins checked={cluster_count}\n"))
}
