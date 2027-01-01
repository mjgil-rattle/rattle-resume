//! Conservative text importer (`rattle-resume import-text`).
//!
//! Reads a Markdown, plain-text, PDF or DOCX résumé and produces a canonical
//! document model file that can then be reviewed and exported. The importer
//! preserves the source text and never invents content: constructs it cannot
//! represent are reported in the warning list (written with `--warnings`), and
//! characters outside the document character policy are replaced and reported.
//! Headings become section blocks (level 1 becomes a bold paragraph — the model
//! has no title block), list items become bullets, other text becomes
//! paragraphs. Text from a PDF or a DOCX has no reliable structure, so the
//! importer says so in a warning.

mod markdown;
mod office;

use crate::sanitize::clean_text;
use anyhow::{ensure, Context, Result};
use resume_model::*;
use std::path::Path;

/// The maximum lines a bullet may take (the document policy).
const BULLET_LINES: usize = 2;

/// One collected block before ids and the policy line limits are applied.
pub struct Built {
    pub blocks: Vec<Block>,
    pub warnings: Vec<String>,
}

impl Built {
    pub fn new() -> Self {
        Self {
            blocks: vec![],
            warnings: vec![],
        }
    }

    fn next_id(&self, prefix: &str) -> String {
        let mut n = self.blocks.len() + 1;
        loop {
            let id = format!("{prefix}-{n}");
            if !self.blocks.iter().any(|b| b.id == id) {
                return id;
            }
            n += 1;
        }
    }

    fn push(&mut self, mut block: Block, prefix: &str) -> &mut Block {
        block.id = self.next_id(prefix);
        self.blocks.push(block);
        self.blocks.last_mut().unwrap()
    }

    /// A section heading (`## Heading`). Sections keep the next block.
    pub fn section(&mut self, spans: Vec<Span>) {
        if spans.is_empty() {
            return;
        }
        let mut b = Block::bullet("", spans, 1);
        b.kind = Kind::Section;
        b.keep_next = true;
        self.push(b, "section");
    }

    /// A sub-heading (`### Heading`): a bold compact line.
    pub fn subheading(&mut self, spans: Vec<Span>) {
        if spans.is_empty() {
            return;
        }
        let mut b = Block::bullet("", spans, 2);
        b.kind = Kind::Compact;
        for s in &mut b.spans {
            if s.face == Face::Regular {
                s.face = Face::Bold;
            }
        }
        self.push(b, "heading");
    }

    /// A bold title line (`# Heading`): a paragraph.
    pub fn title(&mut self, raw: &str) {
        let text = clean_text(raw, &mut self.warnings);
        if text.is_empty() {
            return;
        }
        let mut span = Span::plain(&text);
        span.face = Face::Bold;
        let mut b = Block::bullet("", vec![span], 4);
        b.kind = Kind::Paragraph;
        self.push(b, "title");
        self.warnings.push(
            "level-1 heading imported as a bold paragraph (the model has no title block)".into(),
        );
    }

    /// A list item: a bullet when short (the policy allows at most two lines),
    /// otherwise a paragraph carrying the same text.
    pub fn bullet(&mut self, spans: Vec<Span>) {
        if spans.is_empty() {
            return;
        }
        let len: usize = spans.iter().map(|s| s.text.len()).sum();
        if len > 160 {
            let mut b = Block::bullet("", spans, 8);
            b.kind = Kind::Paragraph;
            self.push(b, "para");
            self.warnings.push(format!(
                "list item longer than {BULLET_LINES} lines imported as a paragraph"
            ));
            return;
        }
        let mut b = Block::bullet("", spans, BULLET_LINES);
        b.kind = Kind::Bullet;
        self.push(b, "bullet");
    }

    /// A body paragraph.
    pub fn paragraph(&mut self, spans: Vec<Span>) {
        if spans.is_empty() {
            return;
        }
        let mut b = Block::bullet("", spans, 8);
        b.kind = Kind::Paragraph;
        self.push(b, "para");
    }

    /// Finish the document: the last block cannot `keep_next`, so a trailing
    /// section heading is turned into a compact line.
    pub fn finish(mut self) -> Result<(Document, Vec<String>)> {
        if let Some(last) = self.blocks.last_mut() {
            if last.kind == Kind::Section {
                last.kind = Kind::Compact;
                last.keep_next = false;
                self.warnings.push(
                    "trailing section heading has no content and was imported as a plain line"
                        .into(),
                );
            }
        }
        ensure!(
            !self.blocks.is_empty(),
            "the input has no text that could be imported"
        );
        let mut warnings: Vec<String> = vec![];
        for w in self.warnings {
            if !warnings.contains(&w) {
                warnings.push(w);
            }
        }
        let doc = Document {
            schema: SCHEMA,
            source_digest: None,
            profile: Some(Profile {
                max_pages: 4,
                charset: crate::sanitize::active(),
                ..Profile::default()
            }),
            header: vec![],
            blocks: self.blocks,
            layout: None,
            decorations: vec![],
        };
        doc.validate().context("imported document is invalid")?;
        Ok((doc, warnings))
    }
}

/// Set the character policy the importer sanitizes against.
pub fn set_charset(charset: Charset) {
    crate::sanitize::set_active(charset);
}

/// Import `path` according to its extension: `.md`/`.markdown`, `.txt`,
/// `.pdf` or `.docx`.
pub fn import(path: &Path) -> Result<(Document, Vec<String>)> {
    let bytes = std::fs::read(path).with_context(|| format!("read {}", path.display()))?;
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    let mut built = Built::new();
    match ext.as_str() {
        "md" | "markdown" | "txt" | "text" => {
            let text = String::from_utf8_lossy(&bytes).into_owned();
            markdown::parse(&text, &mut built, ext == "txt" || ext == "text");
        }
        "pdf" => office::pdf(path, &mut built)?,
        "docx" => office::docx(&bytes, &mut built)?,
        other => anyhow::bail!(
            "unsupported input extension {other:?}: expected .md, .txt, .pdf or .docx"
        ),
    }
    built.finish()
}
