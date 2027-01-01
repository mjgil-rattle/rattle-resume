//! Text sanitizing shared by the importers.
//!
//! The document model accepts a fixed character policy (see
//! `resume_model::validate_spans`); the importers map characters outside it to
//! ASCII equivalents and report each substitution once.

/// The charset the importers sanitize against; `import-jsonresume` and
/// `import-text --charset any` switch it to `Any` (single process, no threads).
static ACTIVE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// Set the active charset for the importers.
pub fn set_active(charset: resume_model::Charset) {
    ACTIVE.store(
        match charset {
            resume_model::Charset::Latin => 0,
            resume_model::Charset::Any => 1,
        },
        std::sync::atomic::Ordering::Relaxed,
    );
}

/// The active charset.
pub fn active() -> resume_model::Charset {
    match ACTIVE.load(std::sync::atomic::Ordering::Relaxed) {
        0 => resume_model::Charset::Latin,
        _ => resume_model::Charset::Any,
    }
}

/// Replace characters outside the active character policy with ASCII
/// equivalents, and report each substitution once.
pub fn clean_text(raw: &str, warnings: &mut Vec<String>) -> String {
    clean_text_charset(raw, warnings, active())
}

/// As `clean_text`, for the given character policy: with `Charset::Any` the
/// text is only whitespace-normalized (characters are not replaced).
pub fn clean_text_charset(
    raw: &str,
    warnings: &mut Vec<String>,
    charset: resume_model::Charset,
) -> String {
    let mut out = String::with_capacity(raw.len());
    for c in raw.chars() {
        let ok = resume_model::allowed_character(c, charset);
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
