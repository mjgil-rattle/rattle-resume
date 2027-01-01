//! Markdown / plain-text parsing for the text importer.
//!
//! The supported subset: ATX headings (`#`, `##`, `###`), list items
//! (`-`, `*`, `+`, `•`), paragraphs, inline `**bold**`, `*italic*`/`_italic_`,
//! `` `code` `` (the backticks are dropped) and `[text](url)` links. Code
//! fences, tables and images are kept as text and reported.

use super::Built;
use crate::sanitize::clean_text;
use resume_model::*;

/// Parse `text` into blocks. `plain` is set for `.txt` input: lines are kept
/// as paragraphs (a line starting with a list marker is still a bullet) and
/// no Markdown syntax is interpreted.
pub fn parse(text: &str, built: &mut Built, plain: bool) {
    let mut paragraph: Vec<String> = vec![];
    let mut in_code = false;
    let mut warned = false;
    let warn_once = |built: &mut Built, message: &str| {
        if !built.warnings.iter().any(|w| w == message) {
            built.warnings.push(message.to_string());
        }
    };
    let flush = |paragraph: &mut Vec<String>, built: &mut Built| {
        flush_paragraph(paragraph, built, plain);
    };
    for line in text.lines() {
        let t = line.trim_end();
        let trimmed = t.trim();
        if trimmed.is_empty() {
            flush(&mut paragraph, built);
            continue;
        }
        if !plain && (trimmed.starts_with("```") || trimmed.starts_with("~~~")) {
            in_code = !in_code;
            warn_once(built, "code fence markers dropped; the code text is kept");
            continue;
        }
        if in_code {
            paragraph.push(trimmed.to_string());
            continue;
        }
        if plain {
            let bullet = trimmed
                .strip_prefix("- ")
                .or_else(|| trimmed.strip_prefix("* "))
                .or_else(|| trimmed.strip_prefix("• "))
                .or_else(|| trimmed.strip_prefix("+ "));
            if let Some(rest) = bullet {
                flush(&mut paragraph, built);
                let spans = spans_of(rest, built, false);
                built.bullet(spans);
            } else {
                paragraph.push(trimmed.to_string());
            }
            continue;
        }
        // Markdown headings.
        if let Some(hashes) = heading_marker(trimmed) {
            let (level, rest) = hashes;
            flush(&mut paragraph, built);
            if rest.is_empty() {
                continue;
            }
            match level {
                1 => built.title(rest),
                2 => {
                    let spans = parse_inline(rest, &mut built.warnings);
                    built.section(spans);
                }
                _ => {
                    let spans = parse_inline(rest, &mut built.warnings);
                    built.subheading(spans);
                }
            }
            continue;
        }
        // Lists.
        if let Some(rest) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
            .or_else(|| trimmed.strip_prefix("+ "))
            .or_else(|| trimmed.strip_prefix("• "))
            .or_else(|| ordered_item(trimmed))
        {
            flush(&mut paragraph, built);
            let spans = parse_inline(rest, &mut built.warnings);
            built.bullet(spans);
            continue;
        }
        // Tables and images have no model: keep the text, say so.
        if trimmed.starts_with('|') || trimmed.matches('|').count() >= 2 {
            warn_once(
                built,
                "table rows imported as paragraphs (no table block in the model)",
            );
            paragraph.push(trimmed.to_string());
            continue;
        }
        if let Some(_at) = trimmed.find("![") {
            warn_once(built, "image syntax imported as text (no image block in the model)");
        }
        if trimmed.starts_with('>') {
            warn_once(built, "blockquote marker kept as text");
        }
        paragraph.push(trimmed.trim_start_matches('>').trim().to_string());
        let _ = warned;
        warned = true;
    }
    flush(&mut paragraph, built);
    if in_code {
        warn_once(built, "unclosed code fence");
    }
}

/// `## Title` → `Some((2, "Title"))`.
fn heading_marker(line: &str) -> Option<(usize, &str)> {
    let hashes = line.chars().take_while(|c| *c == '#').count();
    if hashes == 0 || hashes > 6 {
        return None;
    }
    let rest = line[hashes..].trim_start();
    if rest.len() == line[hashes..].len() && !rest.is_empty() {
        // `#tag` is not a heading: an ATX heading needs whitespace after the
        // hashes.
        return None;
    }
    Some((hashes, rest.trim_end_matches('#').trim()))
}

/// `1. item` → `Some("item")`.
fn ordered_item(line: &str) -> Option<&str> {
    let digits = line.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits == 0 {
        return None;
    }
    let rest = line[digits..].strip_prefix(". ").or_else(|| line[digits..].strip_prefix(&". "))?;
    Some(rest)
}

fn spans_of(text: &str, built: &mut Built, bold: bool) -> Vec<Span> {
    let t = clean_text(text, &mut built.warnings);
    if t.is_empty() {
        return vec![];
    }
    let mut span = Span::plain(&t);
    if bold {
        span.face = Face::Bold;
    }
    vec![span]
}

/// Inline markdown → spans: `**bold**`, `*italic*` / `_italic_`, `` `code` ``
/// (markers dropped) and `[text](url)` links.
pub fn parse_inline(line: &str, warnings: &mut Vec<String>) -> Vec<Span> {
    let mut out: Vec<Span> = vec![];
    let mut text = String::new();
    let bytes = line.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let c = bytes[i] as char;
        if (c == '*' || c == '_') && line[i..].starts_with(&format!("{c}{c}")) {
            // **bold**
            if let Some(rel) = line[i + 2..].find(&format!("{c}{c}")) {
                push_plain(&mut text, &mut out, warnings);
                let inner = &line[i + 2..i + 2 + rel];
                for mut span in parse_inline(inner, warnings) {
                    span.face = Face::Bold;
                    out.push(span);
                }
                i = i + 2 + rel + 2;
                continue;
            }
        } else if c == '*' || c == '_' {
            // *italic*
            if let Some(rel) = line[i + 1..].find(c) {
                push_plain(&mut text, &mut out, warnings);
                let inner = &line[i + 1..i + 1 + rel];
                for mut span in parse_inline(inner, warnings) {
                    span.face = Face::Italic;
                    out.push(span);
                }
                i = i + 1 + rel + 1;
                continue;
            }
        } else if c == '`' {
            if let Some(rel) = line[i + 1..].find('`') {
                text.push_str(&line[i + 1..i + 1 + rel]);
                i = i + 1 + rel + 1;
                continue;
            }
        } else if c == '[' {
            if let (Some(close), Some(end)) = (
                line[i + 1..].find("](").map(|rel| i + 1 + rel),
                line[i + 1..].find(')').map(|rel| i + 1 + rel),
            ) {
                if end > close + 1 {
                    push_plain(&mut text, &mut out, warnings);
                    let label = &line[i + 1..close];
                    let url = line[close + 2..end].trim();
                    let clean = clean_text(label, warnings);
                    if clean.is_empty() {
                        // nothing to show
                    } else if url.starts_with("https://")
                        || url.starts_with("http://")
                        || url.starts_with("mailto:")
                    {
                        let mut span = Span::plain(&clean);
                        span.link = Some(url.to_string());
                        out.push(span);
                    } else {
                        warnings.push(format!(
                            "link target not usable as a link, kept as text: {url}"
                        ));
                        out.push(Span::plain(&clean));
                    }
                    i = end + 1;
                    continue;
                }
            }
        }
        // Advance one character (multi-byte safe): push the char.
        let ch = line[i..].chars().next().unwrap();
        text.push(ch);
        i += ch.len_utf8();
    }
    push_plain(&mut text, &mut out, warnings);
    trim_spans(&mut out);
    out
}

fn push_plain(text: &mut String, out: &mut Vec<Span>, warnings: &mut Vec<String>) {
    let raw = std::mem::take(text);
    if raw.is_empty() {
        return;
    }
    let lead_ws = raw.chars().next().is_some_and(char::is_whitespace);
    let trail_ws = raw.chars().last().is_some_and(char::is_whitespace);
    let mut cleaned = clean_text(&raw, warnings);
    if cleaned.is_empty() {
        return;
    }
    // The markers between spans are not text: keep one separating space when
    // the source had whitespace there.
    if lead_ws && !out.is_empty() && !out.last().unwrap().text.ends_with(' ') {
        cleaned.insert(0, ' ');
    }
    if trail_ws {
        cleaned.push(' ');
    }
    out.push(Span::plain(&cleaned));
}

/// Trim the leading/trailing spaces of the first/last span: a block body must
/// start and end with a non-space character.
fn trim_spans(spans: &mut Vec<Span>) {
    if let Some(first) = spans.first_mut() {
        first.text = first.text.trim_start().to_string();
    }
    if let Some(last) = spans.last_mut() {
        last.text = last.text.trim_end().to_string();
    }
    spans.retain(|s| !s.text.is_empty());
}

fn flush_paragraph(paragraph: &mut Vec<String>, built: &mut Built, plain: bool) {
    if paragraph.is_empty() {
        return;
    }
    let joined = paragraph.join(" ");
    paragraph.clear();
    let spans = if plain {
        spans_of(&joined, built, false)
    } else {
        let mut warnings = std::mem::take(&mut built.warnings);
        let spans = parse_inline(&joined, &mut warnings);
        built.warnings = warnings;
        spans
    };
    built.paragraph(spans);
}
