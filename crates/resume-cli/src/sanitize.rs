//! Text sanitizing shared by the importers.
//!
//! The document model accepts a fixed character policy (see
//! `resume_model::validate_spans`); the importers map characters outside it to
//! ASCII equivalents and report each substitution once.

/// Replace characters outside the document policy (the same set `validate()`
/// accepts) with ASCII equivalents, and report each substitution once.
pub fn clean_text(raw: &str, warnings: &mut Vec<String>) -> String {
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
