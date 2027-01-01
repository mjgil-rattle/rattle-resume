//! Export half of the JSON Resume adapter.

use super::*;
use serde_json::{json, Map, Value};

/// `true` when a row's right field looks like a date range or a date (a
/// four-digit year), which starts a new JSON Resume item in export grouping.
fn has_year(text: &str) -> bool {
    text.split(|c: char| !c.is_ascii_digit())
        .any(|part| part.len() == 4 && part.parse::<u32>().is_ok_and(|y| (1900..2100).contains(&y)))
}

/// Split `"start – end"` into `(startDate, endDate)` when the right field is a
/// date range written with the en dash the model uses. Values are passed
/// through unchanged (JSON Resume dates are free-form strings in practice).
fn split_dates(text: &str) -> (Option<String>, Option<String>) {
    if let Some((start, end)) = text.split_once(" – ") {
        return (
            Some(start.trim().to_string()).filter(|s| !s.is_empty()),
            Some(end.trim().to_string()).filter(|s| !s.is_empty()),
        );
    }
    (Some(text.trim().to_string()).filter(|s| !s.is_empty()), None)
}

fn is_header_right(b: &Block) -> bool {
    b.kind == Kind::Row && !b.right.is_empty()
}

/// Group section blocks into JSON Resume items: an item starts at a row whose
/// right field carries a year (the title/date row); a leading row without a
/// date (`organization | location`) belongs to the entry after it.
fn group_entries<'a>(list: &[&'a Block]) -> Vec<Vec<&'a Block>> {
    let mut out: Vec<Vec<&'a Block>> = vec![];
    let mut pending: Vec<&'a Block> = vec![];
    let mut current: Vec<&'a Block> = vec![];
    for b in list {
        let starts = is_header_right(b) && has_year(&text(&b.right));
        if starts {
            if !current.is_empty() {
                out.push(std::mem::take(&mut current));
            }
            current.extend(pending.drain(..));
            current.push(b);
        } else if current.is_empty() && is_header_right(b) && !has_year(&text(&b.right)) {
            // The `organization | location` row directly before a title row.
            pending.push(b);
        } else if current.is_empty() && pending.is_empty() {
            out.push(vec![b]);
        } else if current.is_empty() {
            pending.push(b);
        } else {
            current.push(b);
        }
    }
    if !pending.is_empty() {
        out.push(pending);
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

fn spans_link(spans: &[Span]) -> Option<String> {
    spans.iter().find_map(|s| s.link.clone())
}

/// One JSON Resume item for one grouped entry. `target` selects the schema's
/// field names; blocks are mapped by kind (row = title/dates, compact =
/// organization/affiliation, bullet = highlight, paragraph = summary).
fn entry_item(target: &str, entry: &[&Block]) -> Value {
    let mut item = Map::new();
    let mut title: Option<String> = None;
    let mut dates: Option<(Option<String>, Option<String>)> = None;
    let mut org: Option<String> = None;
    let mut lines: Vec<String> = vec![];
    let mut bullets: Vec<String> = vec![];
    let mut paragraphs: Vec<String> = vec![];
    for b in entry {
        match b.kind {
            Kind::Row if is_header_right(b) && has_year(&text(&b.right)) => {
                title = Some(text(&b.spans));
                let (start, end) = split_dates(&text(&b.right));
                dates = Some((start, end));
            }
            Kind::Row | Kind::Compact => {
                let t = text(&b.spans);
                if org.is_none() {
                    org = Some(t);
                } else if let Some(l) = spans_link(&b.spans) {
                    item.insert("url".into(), Value::String(l));
                    lines.push(t);
                } else {
                    lines.push(t);
                }
            }
            Kind::Bullet => bullets.push(text(&b.spans)),
            Kind::Paragraph => paragraphs.push(text(&b.spans)),
            Kind::Section => {}
        }
    }
    let title = title.or_else(|| org.take());
    let (name_key, title_key) = match target {
        // Education entries are grouped at the dated row (the institution):
        // the following compact line is the degree (`area`).
        "education" => ("area", "institution"),
        "certificates" => ("name", "name"),
        "projects" => ("name", "name"),
        "awards" => ("title", "title"),
        "publications" => ("name", "name"),
        _ => ("name", "position"),
    };
    if let Some(t) = title {
        item.insert(title_key.into(), Value::String(t));
    }
    if let Some(o) = org {
        item.entry(name_key.to_string()).or_insert(Value::String(o));
    }
    if let Some((start, end)) = dates {
        let date_key = match target {
            "awards" | "certificates" | "publications" => "date",
            _ => "",
        };
        if date_key == "date" {
            let single = match (start, end) {
                (Some(s), Some(e)) => format!("{s} – {e}"),
                (Some(s), None) => s,
                (None, Some(e)) => e,
                (None, None) => String::new(),
            };
            if !single.is_empty() {
                item.insert("date".into(), Value::String(single));
            }
        } else {
            if let Some(s) = start {
                item.insert("startDate".into(), Value::String(s));
            }
            if let Some(e) = end {
                item.insert("endDate".into(), Value::String(e));
            }
        }
    }
    if let Some(l) = entry
        .iter()
        .find_map(|b| spans_link(&b.spans))
        .filter(|_| target != "awards")
    {
        item.entry("url".to_string()).or_insert(Value::String(l));
    }
    if !paragraphs.is_empty() {
        let key = if target == "projects" { "description" } else { "summary" };
        item.insert(key.into(), Value::String(paragraphs.join(" ")));
    }
    if !bullets.is_empty() {
        item.insert(
            "highlights".into(),
            Value::Array(bullets.into_iter().map(Value::String).collect()),
        );
    }
    if !lines.is_empty() && !item.contains_key("summary") {
        item.insert("summary".into(), Value::String(lines.join("; ")));
    }
    Value::Object(item)
}

fn target_array(title: &str) -> Option<&'static str> {
    let lower = title.to_ascii_lowercase();
    if lower.contains("experience") || lower.contains("work") {
        Some("work")
    } else if lower.contains("volunteer") {
        Some("volunteer")
    } else if lower.contains("education") {
        Some("education")
    } else if lower.contains("skill") {
        Some("skills")
    } else if lower.contains("project") || lower.contains("open source") {
        Some("projects")
    } else if lower.contains("award") {
        Some("awards")
    } else if lower.contains("publication") {
        Some("publications")
    } else if lower.contains("certificate") {
        Some("certificates")
    } else if lower.contains("language") {
        Some("languages")
    } else if lower.contains("interest") {
        Some("interests")
    } else if lower.contains("reference") {
        Some("references")
    } else {
        None
    }
}

/// Export a document as a JSON Resume object. `basics` is taken from the
/// three header cells; sections whose heading names a JSON Resume array
/// (`Work Experience`, `Education`, `Skills`, …) are mapped back with a
/// best-effort grouping (a row with a year in its right field starts an
/// item); everything is also kept verbatim in `x_rattle_resume` so a round
/// trip through import/export never loses content.
pub fn export(doc: &Document) -> Value {
    let mut out = Map::new();
    out.insert(
        "$schema".into(),
        Value::String(
            "https://raw.githubusercontent.com/jsonresume/resume-schema/v1.0.0/schema.json"
                .into(),
        ),
    );
    let mut basics = Map::new();
    if doc.header.len() == 3 {
        if let Some(line) = doc.header[1].lines.first() {
            basics.insert("name".into(), Value::String(text(line)));
        }
        if let Some(line) = doc.header[1].lines.get(1) {
            basics.insert("label".into(), Value::String(text(line)));
        }
        if let Some(line) = doc.header[1].lines.get(2) {
            let email = line
                .iter()
                .find_map(|s| {
                    s.link
                        .as_deref()
                        .and_then(|l| l.strip_prefix("mailto:"))
                        .map(str::to_string)
                })
                .unwrap_or_else(|| text(line));
            basics.insert("email".into(), Value::String(email));
        }
        let mut profiles = vec![];
        for line in &doc.header[0].lines {
            let mut p = Map::new();
            p.insert("network".into(), Value::String(text(line)));
            if let Some(url) = line.iter().find_map(|s| s.link.clone()) {
                if let Some(email) = url.strip_prefix("mailto:") {
                    basics
                        .entry("email".to_string())
                        .or_insert_with(|| Value::String(email.to_string()));
                } else {
                    p.insert("url".into(), Value::String(url));
                }
            }
            profiles.push(Value::Object(p));
        }
        if !profiles.is_empty() {
            basics.insert("profiles".into(), Value::Array(profiles));
        }
        let right = &doc.header[2].lines;
        let mut location = Map::new();
        let mut place_lines: Vec<String> = vec![];
        for (i, line) in right.iter().enumerate() {
            let t = text(line);
            if i == 0 && t.chars().filter(|c| c.is_ascii_digit()).count() >= 7 {
                basics.insert("phone".into(), Value::String(t));
            } else {
                place_lines.push(t);
            }
        }
        if let Some(place) = place_lines.first() {
            match place.split_once(", ") {
                Some((city, region)) => {
                    location.insert("city".into(), Value::String(city.trim().into()));
                    location.insert("region".into(), Value::String(region.trim().into()));
                }
                None => {
                    location.insert("city".into(), Value::String(place.clone()));
                }
            }
        }
        if let Some(country) = place_lines.get(1) {
            location.insert("countryCode".into(), Value::String(country.clone()));
        }
        if !location.is_empty() {
            basics.insert("location".into(), Value::Object(location));
        }
    }
    out.insert("basics".into(), Value::Object(basics));

    // Group blocks under their section heading.
    let mut sections: Vec<(String, Vec<&Block>)> = vec![];
    for b in &doc.blocks {
        if b.kind == Kind::Section {
            sections.push((text(&b.spans).trim().to_string(), vec![]));
        } else if let Some((_, list)) = sections.last_mut() {
            list.push(b);
        }
    }
    for (title, list) in &sections {
        let lower = title.to_ascii_lowercase();
        if lower.contains("summary") || lower.contains("profile") {
            let text: Vec<String> = list
                .iter()
                .filter(|b| b.kind == Kind::Paragraph)
                .map(|b| text(&b.spans))
                .collect();
            if !text.is_empty() {
                out.entry("basics".to_string())
                    .or_insert(Value::Object(Map::new()));
                if let Some(Value::Object(b)) = out.get_mut("basics") {
                    b.entry("summary".to_string())
                        .or_insert(Value::String(text.join(" ")));
                }
            }
            continue;
        }
        let Some(target) = target_array(title) else {
            continue;
        };
        let items: Vec<Value> = match target {
            "skills" => list
                .iter()
                .map(|b| {
                    let label = text(&b.label);
                    let name = label.trim_end_matches(':').trim();
                    let mut m = Map::new();
                    if name.is_empty() {
                        m.insert("name".into(), Value::String(text(&b.spans)));
                    } else {
                        m.insert("name".into(), Value::String(name.to_string()));
                        let keywords: Vec<Value> = text(&b.spans)
                            .split(',')
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(|s| Value::String(s.to_string()))
                            .collect();
                        m.insert("keywords".into(), Value::Array(keywords));
                    }
                    Value::Object(m)
                })
                .collect(),
            "languages" => list
                .iter()
                .map(|b| {
                    let t = text(&b.spans);
                    let (language, fluency) = match t.split_once(" – ") {
                        Some((l, f)) => (l.trim().to_string(), Some(f.trim().to_string())),
                        None => (t, None),
                    };
                    let mut m = Map::new();
                    m.insert("language".into(), Value::String(language));
                    if let Some(f) = fluency {
                        m.insert("fluency".into(), Value::String(f));
                    }
                    Value::Object(m)
                })
                .collect(),
            "interests" => list
                .iter()
                .map(|b| {
                    let t = text(&b.spans);
                    let (name, kws) = match t.split_once(':') {
                        Some((n, k)) => (n.trim().to_string(), Some(k.trim().to_string())),
                        None => (t, None),
                    };
                    let mut m = Map::new();
                    m.insert("name".into(), Value::String(name));
                    if let Some(k) = kws {
                        m.insert(
                            "keywords".into(),
                            Value::Array(
                                k.split(',')
                                    .map(str::trim)
                                    .filter(|s| !s.is_empty())
                                    .map(|s| Value::String(s.to_string()))
                                    .collect(),
                            ),
                        );
                    }
                    Value::Object(m)
                })
                .collect(),
            "references" => list
                .iter()
                .filter(|b| b.kind == Kind::Compact || b.kind == Kind::Row)
                .map(|b| {
                    let mut m = Map::new();
                    m.insert("name".into(), Value::String(text(&b.spans)));
                    let quote: Vec<String> = list
                        .iter()
                        .filter(|x| x.kind == Kind::Paragraph)
                        .map(|x| text(&x.spans))
                        .collect();
                    if !quote.is_empty() {
                        m.insert("reference".into(), Value::String(quote.join(" ")));
                    }
                    Value::Object(m)
                })
                .collect(),
            _ => group_entries(list)
                .iter()
                .map(|entry| entry_item(target, entry))
                .collect(),
        };
        if !items.is_empty() {
            let key = target.to_string();
            match out.get_mut(&key) {
                Some(Value::Array(existing)) => existing.extend(items),
                _ => {
                    out.insert(key, Value::Array(items));
                }
            }
        }
    }
    out.insert(
        "x_rattle_resume".into(),
        json!({
            "schema": doc.schema,
            "blocks": doc.blocks,
            "layout": doc.layout,
            "decorations": doc.decorations,
            "profile": doc.profile,
        }),
    );
    Value::Object(out)
}
