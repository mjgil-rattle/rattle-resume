//! Deterministic DOCX serializer (`rattle-resume export-docx`).
//!
//! DOCX has no fixed layout and no proof gate: this serializer keeps the
//! *source* order and policy values (body/heading size from the profile, page
//! margins) and writes a minimal WordprocessingML package. It is a plain
//! `PK` ZIP with stored (uncompressed) entries, fixed timestamps, and no
//! generator metadata, so the same `(Document, Profile)` always produces the
//! same bytes.
//!
//! Reduced guarantees (documented in `docs/ROADMAP.md`):
//! - no line/page geometry, no line-breaking or page counting (Word paginates);
//! - no proof gate: the PDF bundle's proof covers `resume.pdf`, not the DOCX;
//! - no fonts embedded (Word substitutes a face of the same style);
//! - hyperlinks are `w:hyperlink` relations with the raw target URL.

use anyhow::{ensure, Result};
use resume_model::*;

/// Twips per PDF point (1/20 pt); grid units are 1/4096 pt.
fn twips(grid: i64) -> i64 {
    (grid * 20 + 2048) / 4096
}

fn xml_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c if (c as u32) < 0x20 && c != '\t' && c != '\n' => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

/// CRC-32 (IEEE 802.3), the ZIP entry checksum.
fn crc32(data: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for (i, slot) in table.iter_mut().enumerate() {
        let mut c = i as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
        }
        *slot = c;
    }
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc = table[((crc ^ u32::from(b)) & 0xFF) as usize] ^ (crc >> 8);
    }
    !crc
}

/// Write a stored-entry ZIP (no compression, fixed DOS date/time 1980-01-01
/// 00:00, no extra fields and no data descriptor): deterministic.
pub fn zip_stored(entries: &[(&str, Vec<u8>)]) -> Result<Vec<u8>> {
    ensure!(entries.len() < 65_536, "too many ZIP entries");
    let mut out: Vec<u8> = Vec::new();
    let mut central = Vec::new();
    let mut offsets = Vec::with_capacity(entries.len());
    for (name, data) in entries {
        let name_bytes = name.as_bytes();
        ensure!(
            name_bytes.len() < 0xFFFF && data.len() < u32::MAX as usize,
            "entry too large"
        );
        offsets.push(out.len() as u32);
        let crc = crc32(data);
        let size = data.len() as u32;
        // local file header
        out.extend_from_slice(b"PK\x03\x04");
        out.extend_from_slice(&20u16.to_le_bytes()); // version needed
        out.extend_from_slice(&0u16.to_le_bytes()); // flags
        out.extend_from_slice(&0u16.to_le_bytes()); // stored
        out.extend_from_slice(&0u16.to_le_bytes()); // time 00:00
        out.extend_from_slice(&0x21u16.to_le_bytes()); // date 1980-01-01
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes()); // compressed
        out.extend_from_slice(&size.to_le_bytes()); // uncompressed
        out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // extra length
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(data);
        // central directory record
        central.extend_from_slice(b"PK\x01\x02");
        central.extend_from_slice(&20u16.to_le_bytes()); // version made by
        central.extend_from_slice(&20u16.to_le_bytes()); // version needed
        central.extend_from_slice(&0u16.to_le_bytes()); // flags
        central.extend_from_slice(&0u16.to_le_bytes()); // stored
        central.extend_from_slice(&0u16.to_le_bytes()); // time
        central.extend_from_slice(&0x21u16.to_le_bytes()); // date
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes()); // extra length
        central.extend_from_slice(&0u16.to_le_bytes()); // comment length
        central.extend_from_slice(&0u16.to_le_bytes()); // disk start
        central.extend_from_slice(&0u16.to_le_bytes()); // internal attributes
        central.extend_from_slice(&0u32.to_le_bytes()); // external attributes
        central.extend_from_slice(&(offsets[offsets.len() - 1]).to_le_bytes());
        central.extend_from_slice(name_bytes);
    }
    let central_offset = out.len() as u32;
    let central_size = central.len() as u32;
    out.extend_from_slice(&central);
    // end of central directory
    out.extend_from_slice(b"PK\x05\x06");
    out.extend_from_slice(&0u16.to_le_bytes()); // disk
    out.extend_from_slice(&0u16.to_le_bytes()); // central disk
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&central_size.to_le_bytes());
    out.extend_from_slice(&central_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // comment length
    Ok(out)
}

fn run_xml(spans: &[Span]) -> String {
    let mut out = String::new();
    for span in spans {
        let mut props = String::new();
        match span.face {
            Face::Bold => props.push_str("<w:b/>"),
            Face::Italic => props.push_str("<w:i/>"),
            Face::Regular => {}
        }
        if span.small || span.small_caps {
            props.push_str("<w:smallCaps/>");
        }
        if let Some(link) = &span.link {
            out.push_str(&format!(
                "<w:hyperlink r:id=\"rId{}\"><w:r><w:rPr>{props}</w:rPr><w:t xml:space=\"preserve\">{}</w:t></w:r></w:hyperlink>",
                link_id(link),
                xml_escape(&span.text)
            ));
        } else {
            if props.is_empty() {
                out.push_str(&format!(
                    "<w:r><w:t xml:space=\"preserve\">{}</w:t></w:r>",
                    xml_escape(&span.text)
                ));
            } else {
                out.push_str(&format!(
                    "<w:r><w:rPr>{props}</w:rPr><w:t xml:space=\"preserve\">{}</w:t></w:r>",
                    xml_escape(&span.text)
                ));
            }
        }
    }
    out
}

/// Stable hyperlink relation id for a target URL (FNV-1a, 31 bits).
fn link_id(url: &str) -> u32 {
    let mut h: u32 = 2_166_136_261;
    for b in url.as_bytes() {
        h ^= u32::from(*b);
        h = h.wrapping_mul(16_777_619);
    }
    (h & 0x7FFF_FFFF) + 1
}

fn paragraph(style: Option<&str>, spans: &[Span], right_tab_twips: Option<i64>) -> String {
    let mut ppr = String::new();
    if let Some(s) = style {
        ppr.push_str(&format!("<w:pStyle w:val=\"{s}\"/>"));
    }
    if let Some(tab) = right_tab_twips {
        ppr.push_str(&format!(
            "<w:tabs><w:tab w:val=\"right\" w:pos=\"{tab}\"/></w:tabs>"
        ));
    }
    let ppr = if ppr.is_empty() {
        String::new()
    } else {
        format!("<w:pPr>{ppr}</w:pPr>")
    };
    format!("<w:p>{ppr}{}</w:p>", run_xml(spans))
}

/// A `row`/`compact` block with a right-aligned field: body, a tab, then the
/// right spans with the right tab stop at the text width.
fn row_paragraph(spans: &[Span], right: &[Span], label: &[Span], tab: i64) -> String {
    let mut runs = String::new();
    if !label.is_empty() {
        runs.push_str(&run_xml(label));
    }
    runs.push_str(&run_xml(spans));
    if !right.is_empty() {
        runs.push_str("<w:r><w:tab/></w:r>");
        runs.push_str(&run_xml(right));
    }
    format!(
        "<w:p><w:pPr><w:tabs><w:tab w:val=\"right\" w:pos=\"{tab}\"/></w:tabs></w:pPr>{runs}</w:p>"
    )
}

fn document_xml(doc: &Document, p: &Profile) -> String {
    let text_width_twips = twips(p.width - 2 * p.margin);
    let mut body = String::new();
    // Header cells: the three header regions become centred paragraphs.
    for cell in &doc.header {
        for line in &cell.lines {
            body.push_str(&paragraph(Some("Header"), line, None));
        }
    }
    for block in &doc.blocks {
        match block.kind {
            Kind::Section => {
                body.push_str(&paragraph(Some("Heading1"), &block.spans, None));
            }
            Kind::Bullet => {
                let mut spans = vec![Span::plain("• ")];
                spans.extend(block.spans.iter().cloned());
                body.push_str(&paragraph(Some("ListBullet"), &spans, None));
            }
            Kind::Row | Kind::Compact => {
                body.push_str(&row_paragraph(
                    &block.spans,
                    &block.right,
                    &block.label,
                    text_width_twips,
                ));
            }
            Kind::Paragraph => {
                body.push_str(&row_paragraph(
                    &block.spans,
                    &block.right,
                    &block.label,
                    text_width_twips,
                ));
            }
        }
    }
    let sect = format!(
        "<w:sectPr><w:pgSz w:w=\"{}\" w:h=\"{}\"/><w:pgMar w:top=\"{}\" w:right=\"{}\" w:bottom=\"{}\" w:left=\"{}\" w:header=\"720\" w:footer=\"720\" w:gutter=\"0\"/></w:sectPr>",
        twips(p.width),
        twips(p.height),
        twips(p.vmargin()),
        twips(p.margin),
        twips(p.vmargin()),
        twips(p.margin),
    );
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><w:body>{body}{sect}</w:body></w:document>\n"
    )
}

fn styles_xml(p: &Profile) -> String {
    let body = twips(p.body_size) / 2; // half-points
    let heading = twips(p.heading_size) / 2;
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<w:styles xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\">\
<w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii=\"Times New Roman\" w:hAnsi=\"Times New Roman\" w:cs=\"Times New Roman\"/><w:sz w:val=\"{body}\"/><w:szCs w:val=\"{body}\"/></w:rPr></w:rPrDefault>\
<w:pPrDefault><w:pPr><w:spacing w:after=\"60\"/></w:pPr></w:pPrDefault></w:docDefaults>\
<w:style w:type=\"paragraph\" w:default=\"1\" w:styleId=\"Normal\"><w:name w:val=\"Normal\"/></w:style>\
<w:style w:type=\"paragraph\" w:styleId=\"Header\"><w:name w:val=\"Header\"/><w:basedOn w:val=\"Normal\"/><w:pPr><w:jc w:val=\"center\"/></w:pPr></w:style>\
<w:style w:type=\"paragraph\" w:styleId=\"Heading1\"><w:name w:val=\"heading 1\"/><w:basedOn w:val=\"Normal\"/><w:next w:val=\"Normal\"/><w:pPr><w:keepNext/><w:spacing w:before=\"120\" w:after=\"40\"/><w:outlineLvl w:val=\"0\"/></w:pPr><w:rPr><w:b/><w:sz w:val=\"{heading}\"/><w:szCs w:val=\"{heading}\"/></w:rPr></w:style>\
<w:style w:type=\"paragraph\" w:styleId=\"ListBullet\"><w:name w:val=\"List Bullet\"/><w:basedOn w:val=\"Normal\"/><w:pPr><w:ind w:left=\"360\" w:hanging=\"240\"/></w:pPr></w:style>\
</w:styles>\n"
    )
}

fn content_types_xml() -> String {
    "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Override PartName=\"/word/document.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml\"/><Override PartName=\"/word/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml\"/></Types>\n".to_string()
}

fn root_rels_xml() -> String {
    "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"word/document.xml\"/></Relationships>\n".to_string()
}

fn document_rels_xml(doc: &Document) -> String {
    let mut rels = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId0\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/>",
    );
    let mut seen = std::collections::BTreeSet::new();
    let mut all: Vec<&Span> = vec![];
    for cell in &doc.header {
        for line in &cell.lines {
            all.extend(line.iter());
        }
    }
    for b in &doc.blocks {
        all.extend(b.label.iter());
        all.extend(b.spans.iter());
        all.extend(b.right.iter());
    }
    for span in all {
        if let Some(link) = &span.link {
            if seen.insert(link.clone()) {
                rels.push_str(&format!(
                    "<Relationship Id=\"rId{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink\" Target=\"{}\" TargetMode=\"External\"/>",
                    link_id(link),
                    xml_escape(link)
                ));
            }
        }
    }
    rels.push_str("</Relationships>\n");
    rels
}

/// Serialize `doc` with `p` into a deterministic DOCX package.
pub fn emit(doc: &Document, p: &Profile) -> Result<Vec<u8>> {
    doc.validate()?;
    p.validate()?;
    let entries: Vec<(&str, Vec<u8>)> = vec![
        ("[Content_Types].xml", content_types_xml().into_bytes()),
        ("_rels/.rels", root_rels_xml().into_bytes()),
        ("word/document.xml", document_xml(doc, p).into_bytes()),
        ("word/styles.xml", styles_xml(p).into_bytes()),
        (
            "word/_rels/document.xml.rels",
            document_rels_xml(doc).into_bytes(),
        ),
    ];
    zip_stored(&entries)
}
