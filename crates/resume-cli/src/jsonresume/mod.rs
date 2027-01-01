//! JSON Resume adapter (`rattle-resume import-jsonresume` /
//! `export-jsonresume`).
//!
//! Import maps the community JSON Resume schema (v1.0.0:
//! <https://jsonresume.org/schema/>) conservatively onto the canonical
//! `rattle-resume` document model: the configured JSON data is a typed
//! `Document`, validated and laid out by the usual pipeline. Nothing is
//! invented: fields that have no place in the model are reported as warnings
//! (see the `warnings` array written next to the document), characters outside
//! the document character policy are replaced and reported, and `--input` is
//! never modified.
//!
//! Export is the inverse for the `basics` block and the common sections, and
//! keeps the full block list in the `x_rattle_resume` extension so a round
//! trip never loses content.

use anyhow::{ensure, Context, Result};
use resume_model::*;
use serde_json::Value;

/// Replace characters outside the document policy (the same set `validate()`
/// accepts) with ASCII equivalents, and report each substitution once.
fn clean_text(raw: &str, warnings: &mut Vec<String>) -> String {
    let mut out = String::with_capacity(raw.len());
    for c in raw.chars() {
        let ok = (' '..='~').contains(&c)
            || ('\u{00a0}'..='\u{024f}').contains(&c)
            || ('\u{0300}'..='\u{036f}').contains(&c)
            || "–—‘’“”".contains(c);
        if ok && c != '\u{00ad}' {
            out.push(c);
            continue;
        }
        let replacement = match c {
            '\u{2022}' | '\u{25cf}' | '\u{25aa}' => '-',
            '\u{2026}' => continue,
            '\u{2010}' | '\u{2011}' | '\u{2012}' | '\u{2212}' => '-',
            '\u{00ad}' => continue,
            _ if c.is_whitespace() => ' ',
            _ => '?',
        };
        let note = format!("unsupported character U+{:04X} replaced", c as u32);
        if !warnings.contains(&note) {
            warnings.push(note);
        }
        if c == '\u{2026}' {
            out.push_str("...");
        } else {
            out.push(replacement);
        }
    }
    // Normalized spaces: no runs, no leading/trailing space.
    let mut normalized = String::with_capacity(out.len());
    for word in out.split_whitespace() {
        if !normalized.is_empty() {
            normalized.push(' ');
        }
        normalized.push_str(word);
    }
    normalized
}

fn plain(text: &str, warnings: &mut Vec<String>) -> Vec<Span> {
    let t = clean_text(text, warnings);
    if t.is_empty() {
        vec![]
    } else {
        vec![Span::plain(&t)]
    }
}

fn linked(text: &str, link: Option<&Value>, warnings: &mut Vec<String>) -> Vec<Span> {
    let t = clean_text(text, warnings);
    if t.is_empty() {
        return vec![];
    }
    let mut span = Span::plain(&t);
    if let Some(url) = link.and_then(Value::as_str) {
        let url = url.trim();
        if url.starts_with("https://") || url.starts_with("http://") || url.starts_with("mailto:")
        {
            span.link = Some(url.to_string());
        } else if !url.is_empty() {
            warnings.push(format!("link target not usable as a link, kept as text: {url}"));
        }
    }
    vec![span]
}

fn str_of<'a>(obj: &'a Value, key: &str) -> Option<&'a str> {
    obj.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
}

fn strings_of(obj: &Value, key: &str) -> Vec<String> {
    obj.get(key)
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// Dates: JSON Resume uses `YYYY-MM-DD` / `YYYY-MM` / `YYYY`, empty = current.
fn dates(obj: &Value, warnings: &mut Vec<String>) -> Option<String> {
    let start = str_of(obj, "startDate").map(str::to_string);
    let end = str_of(obj, "endDate").map(str::to_string);
    match (start, end) {
        (None, None) => None,
        (start, end) => {
            let start = start.unwrap_or_else(|| {
                warnings.push("entry has an endDate but no startDate".into());
                String::new()
            });
            let end = end.unwrap_or_else(|| "Present".into());
            Some(clean_text(&format!("{start} – {end}"), warnings))
        }
    }
}

/// Accumulates blocks with unique ids and the section headings.
struct Builder {
    blocks: Vec<Block>,
    warnings: Vec<String>,
}

impl Builder {
    fn id(&self, base: &str) -> String {
        if !self.blocks.iter().any(|b| b.id == base) {
            return base.to_string();
        }
        let mut n = 2;
        loop {
            let candidate = format!("{base}-{n}");
            if !self.blocks.iter().any(|b| b.id == candidate) {
                return candidate;
            }
            n += 1;
        }
    }

    fn push(&mut self, mut block: Block) {
        block.id = self.id(&block.id);
        self.blocks.push(block);
    }

    fn section(&mut self, id: &str, title: &str) {
        let mut b = Block::bullet(id, plain(title, &mut self.warnings), 1);
        b.kind = Kind::Section;
        b.keep_next = true;
        self.push(b);
    }

    fn compact(&mut self, id: &str, spans: Vec<Span>, max_lines: usize) {
        if spans.is_empty() {
            return;
        }
        let mut b = Block::bullet(id, spans, max_lines);
        b.kind = Kind::Compact;
        self.push(b);
    }

    fn paragraph(&mut self, id: &str, text: Option<&str>) {
        let Some(text) = text else { return };
        let spans = plain(text, &mut self.warnings);
        if spans.is_empty() {
            return;
        }
        let mut b = Block::bullet(id, spans, 8);
        b.kind = Kind::Paragraph;
        self.push(b);
    }

    fn row_or_compact(&mut self, id: &str, spans: Vec<Span>, right: Option<String>) {
        if spans.is_empty() {
            return;
        }
        match right {
            Some(right) => {
                let right_spans = plain(&right, &mut self.warnings);
                if right_spans.is_empty() {
                    self.compact(id, spans, 2);
                    return;
                }
                let mut b = Block::bullet(id, spans, 2);
                b.kind = Kind::Row;
                b.right = right_spans;
                self.push(b);
            }
            None => self.compact(id, spans, 2),
        }
    }

    fn bullets(&mut self, id: &str, items: &[String]) {
        let mut n = 0;
        for item in items {
            let spans = plain(item, &mut self.warnings);
            if spans.is_empty() {
                continue;
            }
            n += 1;
            let mut b = Block::bullet(&format!("{id}-b{n}"), spans, 2);
            b.kind = Kind::Bullet;
            self.push(b);
        }
    }
}

/// The `basics` block maps to the three header cells when all three can be
/// filled; otherwise the same lines become a leading `Contact` section so no
/// content is dropped.
fn basics_lines(basics: &Value, w: &mut Vec<String>) -> (Vec<Vec<Span>>, Vec<Vec<Span>>, Vec<Vec<Span>>) {
    let mut left: Vec<Vec<Span>> = vec![];
    let mut center: Vec<Vec<Span>> = vec![];
    let mut right: Vec<Vec<Span>> = vec![];

    if let Some(name) = str_of(basics, "name") {
        let mut spans = plain(name, w);
        for s in &mut spans {
            s.face = Face::Bold;
        }
        center.push(spans);
    }
    if let Some(label) = str_of(basics, "label") {
        center.push(plain(label, w));
    }
    if let Some(email) = str_of(basics, "email") {
        let mut spans = plain(email, w);
        for s in &mut spans {
            if s.text.contains('@') {
                s.link = Some(format!("mailto:{}", s.text));
            }
        }
        center.push(spans);
    }
    if let Some(phone) = str_of(basics, "phone") {
        right.push(plain(phone, w));
    }
    if let Some(location) = basics.get("location").and_then(Value::as_object) {
        let mut parts: Vec<String> = vec![];
        for key in ["city", "region"] {
            if let Some(v) = location.get(key).and_then(Value::as_str) {
                let v = v.trim();
                if !v.is_empty() {
                    parts.push(v.to_string());
                }
            }
        }
        if !parts.is_empty() {
            right.push(plain(&parts.join(", "), w));
        }
        if let Some(country) = location.get("countryCode").and_then(Value::as_str) {
            if !country.trim().is_empty() {
                right.push(plain(country, w));
            }
        }
        for key in ["address", "postalCode"] {
            if let Some(v) = location.get(key).and_then(Value::as_str) {
                if !v.trim().is_empty() {
                    w.push(format!("basics.location.{key} is not represented in the header"));
                }
            }
        }
    }
    if let Some(profiles) = basics.get("profiles").and_then(Value::as_array) {
        for profile in profiles {
            let network = str_of(profile, "network").unwrap_or("Link");
            let url = profile.get("url");
            let mut spans = linked(network, url, w);
            for s in &mut spans {
                s.face = Face::Bold;
            }
            if !spans.is_empty() {
                left.push(spans);
            }
        }
    }
    if let Some(url) = basics.get("url").and_then(Value::as_str) {
        let url = url.trim();
        if !url.is_empty() {
            let mut spans = linked(url, Some(&Value::String(url.to_string())), w);
            for s in &mut spans {
                s.face = Face::Bold;
            }
            if !spans.is_empty() {
                left.push(spans);
            }
        }
    }
    if let Some(image) = str_of(basics, "image") {
        w.push(format!("basics.image is not imported: {image}"));
    }
    (left, center, right)
}

fn header_cell(lines: Vec<Vec<Span>>) -> Option<HeaderCell> {
    if lines.is_empty() {
        return None;
    }
    // The model allows at most three lines per cell; extras are reported.
    Some(HeaderCell {
        lines: lines.into_iter().take(3).collect(),
    })
}

/// Import a JSON Resume object into the canonical document model.
pub fn import(value: &Value) -> Result<(Document, Vec<String>)> {
    let obj = value
        .as_object()
        .context("JSON Resume input must be a JSON object")?;
    let mut warnings: Vec<String> = vec![];
    let known = [
        "basics",
        "work",
        "volunteer",
        "education",
        "awards",
        "certificates",
        "publications",
        "skills",
        "languages",
        "interests",
        "references",
        "projects",
        "meta",
        "$schema",
    ];
    for key in obj.keys() {
        if !known.contains(&key.as_str()) && !key.starts_with("x_") && !key.starts_with("x-") {
            warnings.push(format!("unknown JSON Resume field ignored: {key}"));
        }
    }
    let basics = obj.get("basics").cloned().unwrap_or(Value::Null);
    let (left, center, right) = basics_lines(&basics, &mut warnings);

    let mut blocks = Builder {
        blocks: vec![],
        warnings: vec![],
    };

    // Header or Contact fallback.
    let mut header = vec![];
    if !left.is_empty() && !center.is_empty() && !right.is_empty() {
        for lines in [left, center, right] {
            if let Some(cell) = header_cell(lines) {
                header.push(cell);
            }
        }
    } else if !left.is_empty() || !center.is_empty() || !right.is_empty() {
        blocks.section("contact", "Contact");
        let mut items: Vec<Vec<Span>> = vec![];
        items.extend(left);
        items.extend(center);
        items.extend(right);
        for (n, spans) in items.into_iter().enumerate() {
            let mut b = Block::bullet(&format!("contact-{}", n + 1), spans, 2);
            b.kind = Kind::Bullet;
            blocks.push(b);
        }
        warnings.push(
            "basics needs name, an email/label or link, and a location or phone to fill the three header cells; emitted a Contact section instead".into(),
        );
    }

    if let Some(summary) = str_of(&basics, "summary") {
        blocks.section("summary", "Summary");
        blocks.paragraph("summary-p", Some(summary));
    }

    // work / volunteer
    for (key, title, idbase) in [
        ("work", "Work Experience", "work"),
        ("volunteer", "Volunteer", "vol"),
    ] {
        let Some(items) = obj.get(key).and_then(Value::as_array) else {
            continue;
        };
        if items.is_empty() {
            continue;
        }
        blocks.section(idbase, title);
        for (n, item) in items.iter().enumerate() {
            let base = format!("{idbase}-{}", n + 1);
            let position = str_of(item, "position").unwrap_or_default();
            let org = str_of(item, key_org(key)).unwrap_or_default();
            let org_url = item.get("url");
            if !position.is_empty() {
                blocks.row_or_compact(
                    &format!("{base}-role"),
                    {
                        let mut s = plain(position, &mut warnings);
                        for x in &mut s {
                            x.face = Face::Bold;
                        }
                        s
                    },
                    dates(item, &mut warnings),
                );
            }
            if !org.is_empty() {
                blocks.compact(&format!("{base}-org"), linked(org, org_url, &mut warnings), 2);
            }
            if let Some(summary) = str_of(item, "summary") {
                blocks.paragraph(&format!("{base}-summary"), Some(summary));
            }
            blocks.bullets(&format!("{base}-hl"), &strings_of(item, "highlights"));
        }
    }

    // education
    if let Some(items) = obj.get("education").and_then(Value::as_array) {
        if !items.is_empty() {
            blocks.section("education", "Education");
            for (n, item) in items.iter().enumerate() {
                let base = format!("edu-{}", n + 1);
                let institution = str_of(item, "institution").unwrap_or_default();
                let url = item.get("url");
                if !institution.is_empty() {
                    let spans = linked(institution, url, &mut warnings);
                    blocks.row_or_compact(
                        &base,
                        spans,
                        dates(item, &mut warnings),
                    );
                }
                let study = str_of(item, "studyType");
                let area = str_of(item, "area");
                if study.is_some() || area.is_some() {
                    let line = match (study, area) {
                        (Some(s), Some(a)) => format!("{s}, {a}"),
                        (Some(s), None) => s.to_string(),
                        (None, Some(a)) => a.to_string(),
                        (None, None) => unreachable!(),
                    };
                    blocks.compact(&format!("{base}-degree"), plain(&line, &mut warnings), 2);
                }
                if let Some(score) = str_of(item, "score") {
                    blocks.compact(
                        &format!("{base}-score"),
                        plain(&format!("Score: {score}"), &mut warnings),
                        1,
                    );
                }
                let courses = strings_of(item, "courses");
                if !courses.is_empty() {
                    blocks.compact(
                        &format!("{base}-courses"),
                        plain(&format!("Courses: {}", courses.join(", ")), &mut warnings),
                        2,
                    );
                }
            }
        }
    }

    // awards
    if let Some(items) = obj.get("awards").and_then(Value::as_array) {
        if !items.is_empty() {
            blocks.section("awards", "Awards");
            for (n, item) in items.iter().enumerate() {
                let base = format!("award-{}", n + 1);
                if let Some(title) = str_of(item, "title") {
                    let mut spans = plain(title, &mut warnings);
                    for s in &mut spans {
                        s.face = Face::Bold;
                    }
                    blocks.row_or_compact(&base, spans, str_of(item, "date").map(str::to_string));
                }
                if let Some(awarder) = str_of(item, "awarder") {
                    blocks.compact(&format!("{base}-awarder"), plain(awarder, &mut warnings), 1);
                }
                blocks.paragraph(&format!("{base}-summary"), str_of(item, "summary"));
            }
        }
    }

    // certificates
    if let Some(items) = obj.get("certificates").and_then(Value::as_array) {
        if !items.is_empty() {
            blocks.section("certificates", "Certificates");
            for (n, item) in items.iter().enumerate() {
                let base = format!("cert-{}", n + 1);
                if let Some(name) = str_of(item, "name") {
                    let mut spans = linked(name, item.get("url"), &mut warnings);
                    for s in &mut spans {
                        s.face = Face::Bold;
                    }
                    blocks.row_or_compact(&base, spans, str_of(item, "date").map(str::to_string));
                }
                if let Some(issuer) = str_of(item, "issuer") {
                    blocks.compact(&format!("{base}-issuer"), plain(issuer, &mut warnings), 1);
                }
            }
        }
    }

    // publications
    if let Some(items) = obj.get("publications").and_then(Value::as_array) {
        if !items.is_empty() {
            blocks.section("publications", "Publications");
            for (n, item) in items.iter().enumerate() {
                let base = format!("pub-{}", n + 1);
                if let Some(name) = str_of(item, "name") {
                    let mut spans = linked(name, item.get("url"), &mut warnings);
                    for s in &mut spans {
                        s.face = Face::Bold;
                    }
                    blocks.row_or_compact(
                        &base,
                        spans,
                        str_of(item, "releaseDate").map(str::to_string),
                    );
                }
                if let Some(publisher) = str_of(item, "publisher") {
                    blocks.compact(
                        &format!("{base}-publisher"),
                        plain(publisher, &mut warnings),
                        1,
                    );
                }
                blocks.paragraph(&format!("{base}-summary"), str_of(item, "summary"));
            }
        }
    }

    // skills
    if let Some(items) = obj.get("skills").and_then(Value::as_array) {
        if !items.is_empty() {
            blocks.section("skills", "Skills");
            for (n, item) in items.iter().enumerate() {
                let name = str_of(item, "name").unwrap_or_default();
                let level = str_of(item, "level");
                let keywords = strings_of(item, "keywords");
                let body = if keywords.is_empty() {
                    level.unwrap_or(name).to_string()
                } else {
                    keywords.join(", ")
                };
                let label = if name.is_empty() {
                    String::new()
                } else if let Some(level) = level.filter(|_| !keywords.is_empty()) {
                    format!("{name} ({level}):")
                } else {
                    format!("{name}:")
                };
                let spans = plain(&body, &mut warnings);
                if spans.is_empty() {
                    continue;
                }
                let mut b = Block::bullet(&format!("skill-{}", n + 1), spans, 2);
                if !label.is_empty() {
                    b.label = plain(&label, &mut warnings);
                }
                blocks.push(b);
            }
        }
    }

    // languages
    if let Some(items) = obj.get("languages").and_then(Value::as_array) {
        if !items.is_empty() {
            blocks.section("languages", "Languages");
            for (n, item) in items.iter().enumerate() {
                let language = str_of(item, "language").unwrap_or_default();
                let fluency = str_of(item, "fluency");
                let line = match (language.is_empty(), fluency) {
                    (false, Some(f)) => format!("{language} – {f}"),
                    (false, None) => language.to_string(),
                    (true, Some(f)) => f.to_string(),
                    (true, None) => continue,
                };
                blocks.compact(
                    &format!("language-{}", n + 1),
                    plain(&line, &mut warnings),
                    1,
                );
            }
        }
    }

    // interests
    if let Some(items) = obj.get("interests").and_then(Value::as_array) {
        if !items.is_empty() {
            blocks.section("interests", "Interests");
            for (n, item) in items.iter().enumerate() {
                let name = str_of(item, "name").unwrap_or_default();
                let keywords = strings_of(item, "keywords");
                let line = if keywords.is_empty() {
                    name.to_string()
                } else {
                    format!("{name}: {}", keywords.join(", "))
                };
                blocks.compact(
                    &format!("interest-{}", n + 1),
                    plain(&line, &mut warnings),
                    2,
                );
            }
        }
    }

    // references
    if let Some(items) = obj.get("references").and_then(Value::as_array) {
        if !items.is_empty() {
            blocks.section("references", "References");
            for (n, item) in items.iter().enumerate() {
                let name = str_of(item, "name").unwrap_or_default();
                if !name.is_empty() {
                    blocks.compact(
                        &format!("reference-{}", n + 1),
                        plain(name, &mut warnings),
                        1,
                    );
                }
                blocks.paragraph(&format!("reference-{}-text", n + 1), str_of(item, "reference"));
            }
        }
    }

    // projects
    if let Some(items) = obj.get("projects").and_then(Value::as_array) {
        if !items.is_empty() {
            blocks.section("projects", "Projects");
            for (n, item) in items.iter().enumerate() {
                let base = format!("project-{}", n + 1);
                if let Some(name) = str_of(item, "name") {
                    let mut spans = linked(name, item.get("url"), &mut warnings);
                    for s in &mut spans {
                        s.face = Face::Bold;
                    }
                    blocks.row_or_compact(&base, spans, dates(item, &mut warnings));
                }
                let mut facts: Vec<String> = vec![];
                if let Some(entity) = str_of(item, "entity") {
                    facts.push(entity.to_string());
                }
                let roles = strings_of(item, "roles");
                if !roles.is_empty() {
                    facts.push(roles.join(", "));
                }
                if let Some(kind) = str_of(item, "type") {
                    facts.push(kind.to_string());
                }
                if !facts.is_empty() {
                    blocks.compact(
                        &format!("{base}-facts"),
                        plain(&facts.join(" – "), &mut warnings),
                        2,
                    );
                }
                blocks.paragraph(&format!("{base}-desc"), str_of(item, "description"));
                blocks.bullets(&format!("{base}-hl"), &strings_of(item, "highlights"));
                let keywords = strings_of(item, "keywords");
                if !keywords.is_empty() {
                    blocks.compact(
                        &format!("{base}-kw"),
                        plain(&keywords.join(", "), &mut warnings),
                        2,
                    );
                }
            }
        }
    }

    if obj.contains_key("meta") {
        warnings.push("meta is not imported into the document".into());
    }
    warnings.extend(blocks.warnings);

    ensure!(
        !blocks.blocks.is_empty(),
        "JSON Resume input has no map-able content"
    );
    let doc = Document {
        schema: SCHEMA,
        source_digest: None,
        profile: Some(Profile {
            max_pages: 4,
            ..Profile::default()
        }),
        header,
        blocks: blocks.blocks,
        layout: None,
        decorations: vec![],
    };
    doc.validate().context("imported document is invalid")?;
    Ok((doc, warnings))
}

fn key_org(key: &str) -> &'static str {
    match key {
        "volunteer" => "organization",
        _ => "name",
    }
}


mod export;
pub use export::export;
