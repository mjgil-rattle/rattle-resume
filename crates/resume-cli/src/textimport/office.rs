//! PDF (through Poppler `pdftotext`) and DOCX (the `word/document.xml` part of
//! the WordprocessingML ZIP) parsing for the text importer.
//!
//! Both formats only give text without a reliable block structure, so the
//! importer keeps the text and reports that the structure needs review.

use super::Built;
use crate::sanitize::clean_text;
use anyhow::{Context, Result};
use resume_model::*;
use std::path::Path;

/// PDF: `pdftotext -layout` → plain text → paragraphs and bullets.
pub fn pdf(path: &Path, built: &mut Built) -> Result<()> {
    let out = std::process::Command::new("pdftotext")
        .arg("-layout")
        .arg(path)
        .arg("-")
        .output()
        .context("pdftotext is required (install poppler-utils)")?;
    anyhow::ensure!(
        out.status.success(),
        "pdftotext: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    built.warnings.push(
        "PDF text has no block structure: each paragraph/bullet is a best-effort guess, review it"
            .into(),
    );
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let mut paragraph: Vec<String> = vec![];
    let flush = |paragraph: &mut Vec<String>, built: &mut Built| {
        if paragraph.is_empty() {
            return;
        }
        let joined = paragraph.join(" ");
        paragraph.clear();
        let t = clean_text(&joined, &mut built.warnings);
        if t.is_empty() {
            return;
        }
        built.paragraph(vec![Span::plain(&t)]);
    };
    for line in text.lines() {
        let t = line.trim();
        if t.is_empty() {
            flush(&mut paragraph, built);
            continue;
        }
        let bullet = t
            .strip_prefix("- ")
            .or_else(|| t.strip_prefix("• "))
            .or_else(|| t.strip_prefix("* "))
            .or_else(|| t.strip_prefix("+ "));
        if let Some(rest) = bullet {
            flush(&mut paragraph, built);
            let clean = clean_text(rest, &mut built.warnings);
            if !clean.is_empty() {
                built.bullet(vec![Span::plain(&clean)]);
            }
        } else {
            paragraph.push(t.to_string());
        }
    }
    flush(&mut paragraph, built);
    Ok(())
}

/// DOCX: read `word/document.xml` from the ZIP and turn its paragraphs into
/// blocks — `Heading1` → section, `ListBullet` → bullet (the leading `• ` of
/// the exporter is stripped), other styled paragraphs → paragraphs.
pub fn docx(bytes: &[u8], built: &mut Built) -> Result<()> {
    let xml = read_zip_entry(bytes, "word/document.xml")
        .context("read word/document.xml from the DOCX")?;
    let xml = String::from_utf8_lossy(&xml).into_owned();
    built.warnings.push(
        "DOCX text has no line/page geometry and its structure is a best-effort guess; review it"
            .into(),
    );
    let mut links_lost = false;
    for para in paragraphs(&xml) {
        let text: String = para
            .spans
            .iter()
            .map(|s| s.text.as_str())
            .collect::<Vec<_>>()
            .join("");
        if text.trim().is_empty() {
            continue;
        }
        let mut spans: Vec<Span> = vec![];
        let mut buffer = String::new();
        let mut current: Option<Face> = None;
        for s in &para.spans {
            if s.link {
                links_lost = true;
            }
            if s.text == " – " {
                // The row's tab separator, with its spaces kept.
                if let Some(face) = current.take() {
                    if let Some(span) = span_of(&buffer, face, &mut built.warnings) {
                        spans.push(span);
                    }
                }
                buffer.clear();
                spans.push(Span::plain(" – "));
                continue;
            }
            if current == Some(s.face) {
                buffer.push_str(&s.text);
                continue;
            }
            if let Some(face) = current {
                if let Some(span) = span_of(&buffer, face, &mut built.warnings) {
                    spans.push(span);
                }
            }
            buffer.clear();
            buffer.push_str(&s.text);
            current = Some(s.face);
        }
        if let Some(face) = current {
            if let Some(span) = span_of(&buffer, face, &mut built.warnings) {
                spans.push(span);
            }
        }
        if spans.is_empty() {
            continue;
        }
        match para.style.as_deref() {
            Some("Heading1") => built.section(spans),
            Some("Header") => {
                built.paragraph(spans);
                let note = "DOCX header lines flattened into paragraphs".to_string();
                if !built.warnings.contains(&note) {
                    built.warnings.push(note);
                }
            }
            Some("ListBullet") => {
                let text = text.trim_start_matches("• ").trim();
                let clean = clean_text(text, &mut built.warnings);
                if !clean.is_empty() {
                    built.bullet(vec![Span::plain(&clean)]);
                }
            }
            _ => built.paragraph(spans),
        }
    }
    if links_lost {
        built
            .warnings
            .push("DOCX hyperlinks imported as plain text (link targets are not read)".into());
    }
    Ok(())
}

fn span_of(text: &str, face: Face, warnings: &mut Vec<String>) -> Option<Span> {
    let t = clean_text(text, warnings);
    if t.is_empty() {
        return None;
    }
    let mut span = Span::plain(&t);
    span.face = face;
    Some(span)
}

struct DocxPara {
    style: Option<String>,
    spans: Vec<DocxSpan>,
}

struct DocxSpan {
    text: String,
    face: Face,
    link: bool,
}

/// Scan `<w:p>…</w:p>` paragraphs out of `word/document.xml`. Text runs are
/// `<w:t>…</w:t>`; `<w:b/>` makes the enclosing run bold, `<w:i/>` italic;
/// `<w:tab/>` (the row's right-aligned field separator) becomes an en dash.
fn paragraphs(xml: &str) -> Vec<DocxPara> {
    let mut out = vec![];
    let mut at = 0usize;
    while let Some(start) = xml[at..].find("<w:p>").or_else(|| xml[at..].find("<w:p ")) {
        let start = at + start;
        let body_start = xml[start..].find('>').map(|i| start + i + 1).unwrap_or(xml.len());
        let Some(end_rel) = xml[body_start..].find("</w:p>") else {
            break;
        };
        let end = body_start + end_rel;
        let body = &xml[body_start..end];
        let style = body.find("<w:pStyle").and_then(|i| {
            let rest = &body[i..];
            let val = rest.find("w:val=\"")? + 7;
            let close = rest[val..].find('"')?;
            Some(rest[val..val + close].to_string())
        });
        // Skip the paragraph properties: their <w:tab> is a tab stop, not text.
        let content_start = body.find("</w:pPr>").map(|i| i + 9).unwrap_or(0);
        let content = &body[content_start..];
        let mut spans = vec![];
        let mut pos = 0usize;
        while pos < content.len() {
            let t_at = content[pos..].find("<w:t").map(|i| pos + i);
            let tab_at = content[pos..].find("<w:tab/>").map(|i| pos + i);
            let next = match (t_at, tab_at) {
                (Some(t), None) => Some((t, false)),
                (None, Some(tab)) => Some((tab, true)),
                (Some(t), Some(tab)) => Some(if t < tab { (t, false) } else { (tab, true) }),
                (None, None) => None,
            };
            let Some((at, is_tab)) = next else {
                break;
            };
            if is_tab {
                spans.push(DocxSpan {
                    text: " – ".into(),
                    face: Face::Regular,
                    link: false,
                });
                pos = at + "<w:tab/>".len();
                continue;
            }
            // `<w:t` must be a text element, not `<w:tab`, `<w:tabs`, ...
            let after = content.as_bytes().get(at + 4).copied().unwrap_or(b' ');
            if after != b'>' && after != b' ' {
                pos = at + 4;
                continue;
            }
            let Some(gt) = content[at..].find('>') else {
                break;
            };
            let content_at = at + gt + 1;
            let Some(t_end) = content[content_at..].find("</w:t>") else {
                break;
            };
            let text = xml_unescape(&content[content_at..content_at + t_end]);
            let before = &content[..at];
            let run_at = before
                .rfind("<w:r>")
                .or_else(|| before.rfind("<w:r "))
                .unwrap_or(0);
            let props = &before[run_at..];
            let face = if props.contains("<w:b/>") {
                Face::Bold
            } else if props.contains("<w:i/>") {
                Face::Italic
            } else {
                Face::Regular
            };
            let link_open = before
                .rfind("<w:hyperlink")
                .is_some_and(|i| i > before.rfind("</w:hyperlink>").unwrap_or(0));
            spans.push(DocxSpan {
                text,
                face,
                link: link_open || props.contains("<w:hyperlink"),
            });
            pos = content_at + t_end + 6;
        }
        out.push(DocxPara { style, spans });
        at = end + 6;
    }
    out
}

fn xml_unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let tail = &rest[amp..];
        let (entity, len) = match tail.find(';') {
            Some(semi) => (&tail[..=semi], semi + 1),
            None => ("&", 1),
        };
        match entity {
            "&amp;" => out.push('&'),
            "&lt;" => out.push('<'),
            "&gt;" => out.push('>'),
            "&quot;" => out.push('"'),
            "&apos;" => out.push('\''),
            _ => out.push_str(entity),
        }
        rest = &tail[len..];
    }
    out.push_str(rest);
    out
}

/// Read one entry from a ZIP archive (stored or deflated), scanning the local
/// file headers.
fn read_zip_entry(bytes: &[u8], name: &str) -> Result<Vec<u8>> {
    let mut at = 0usize;
    while at + 30 <= bytes.len() {
        if &bytes[at..at + 4] != b"PK\x03\x04" {
            break;
        }
        let method = u16::from_le_bytes([bytes[at + 8], bytes[at + 9]]);
        let compressed = u32::from_le_bytes(bytes[at + 18..at + 22].try_into().unwrap()) as usize;
        let uncompressed = u32::from_le_bytes(bytes[at + 22..at + 26].try_into().unwrap()) as usize;
        let name_len = u16::from_le_bytes([bytes[at + 26], bytes[at + 27]]) as usize;
        let extra_len = u16::from_le_bytes([bytes[at + 28], bytes[at + 29]]) as usize;
        let data_at = at + 30 + name_len + extra_len;
        anyhow::ensure!(data_at + compressed <= bytes.len(), "truncated ZIP entry");
        let entry_name = &bytes[at + 30..at + 30 + name_len];
        if entry_name == name.as_bytes() {
            let data = &bytes[data_at..data_at + compressed];
            let out = match method {
                0 => data.to_vec(),
                8 => {
                    use std::io::Read;
                    let mut out = Vec::with_capacity(uncompressed);
                    flate2::read::DeflateDecoder::new(data)
                        .read_to_end(&mut out)
                        .context("inflate DOCX entry")?;
                    out
                }
                other => anyhow::bail!("unsupported ZIP compression method {other}"),
            };
            return Ok(out);
        }
        at = data_at + compressed;
    }
    anyhow::bail!("ZIP entry {name} not found")
}
