use anyhow::{bail, Result};
use resume_model::*;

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
            .filter(|(_, b)| b.page == page)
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

/// Audit the PDF bytes in-process: structure/font/geometry checks plus
/// Poppler-`-raw`-compatible searchable-text extraction and comparison against
/// the semantic reading order.
pub fn audit_pdf(
    bytes: &[u8],
    doc: &Document,
    p: &Profile,
    plan: &Plan,
) -> Result<String> {
    let (extracted, cluster_count, links) =
        resume_pdf::audit_pdf_bytes_with_text(bytes, plan)?;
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
