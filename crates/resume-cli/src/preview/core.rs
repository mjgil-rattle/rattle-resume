//! Static HTML/SVG preview of an accepted plan (`rattle-resume preview`).
//!
//! The preview is an SVG per page drawn from the *accepted plan* (the same
//! line boxes, run origins, font sizes, markers, rules and region
//! decorations the PDF uses, in PDF points). Typography in the browser uses a
//! generic serif face, so glyph advances are approximate; the geometry
//! (page size, margins, line origins, bullet markers, rules, fills) is the
//! accepted layout. Images in decorations are shown as placeholders.

use resume_model::*;

/// Escape text for XML text content and attribute values.
pub fn xml_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c if (c as u32) < 0x20 && c != '\t' => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

fn pt(grid: i64) -> String {
    let v = grid as f64 / GRID as f64;
    format!("{v:.3}")
}

fn decoration_svg(d: &Decoration, out: &mut String) {
    let x = pt(d.rect.left);
    let y = pt(d.rect.top);
    let w = pt(d.rect.right - d.rect.left);
    let h = pt(d.rect.bottom - d.rect.top);
    if let Some(image) = &d.image {
        // The image asset is not inlined in the preview.
        out.push_str(&format!(
            "<rect x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" fill=\"#e8e8e8\" stroke=\"#999\" stroke-dasharray=\"2 2\"/><text x=\"{x}\" y=\"{y}\" font-size=\"6\" fill=\"#666\">{}</text>",
            xml_escape(&image.asset)
        ));
        return;
    }
    let color = d.fill.as_ref().map(|f| f.color.as_str()).unwrap_or("#000000");
    if d.circle {
        out.push_str(&format!(
            "<ellipse cx=\"{}\" cy=\"{}\" rx=\"{}\" ry=\"{}\" fill=\"{color}\"/>",
            pt((d.rect.left + d.rect.right) / 2),
            pt((d.rect.top + d.rect.bottom) / 2),
            pt((d.rect.right - d.rect.left) / 2),
            pt((d.rect.bottom - d.rect.top) / 2),
        ));
    } else {
        out.push_str(&format!(
            "<rect x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" fill=\"{color}\"/>"
        ));
    }
}

fn run_svg(r: &Run, out: &mut String) {
    let s = &r.shape;
    let x = pt(r.x + s.glyphs.first().map(|g| g.x).unwrap_or(0));
    let y = pt(r.y + s.glyphs.first().map(|g| g.y).unwrap_or(0));
    let size = pt(s.size);
    let mut attrs = format!(
        "x=\"{x}\" y=\"{y}\" font-size=\"{size}\" font-family=\"Liberation Serif, Times New Roman, serif\""
    );
    match s.face {
        Face::Bold => attrs.push_str(" font-weight=\"bold\""),
        Face::Italic => attrs.push_str(" font-style=\"italic\""),
        Face::Regular => {}
    }
    if s.small_caps {
        attrs.push_str(" font-variant=\"small-caps\"");
    }
    if s.link.is_some() {
        attrs.push_str(" fill=\"#0645ad\" text-decoration=\"underline\"");
    }
    let text = xml_escape(&s.text);
    match &s.link {
        Some(url) => out.push_str(&format!(
            "<a href=\"{}\" target=\"_blank\"><text {attrs}>{text}</text></a>",
            xml_escape(url)
        )),
        None => out.push_str(&format!("<text {attrs}>{text}</text>")),
    }
}

fn runs_svg(runs: &[Run], out: &mut String) {
    for r in runs {
        run_svg(r, out);
    }
}

/// One SVG page for `plan.pages` at `page` (0-based), in PDF points.
pub fn page_svg(doc: &Document, p: &Profile, plan: &Plan, page: usize) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" class=\"page\" width=\"{w}\" height=\"{h}\" viewBox=\"0 0 {w} {h}\" data-page=\"{page}\" role=\"img\" aria-label=\"page {n}\">",
        w = pt(p.width),
        h = pt(p.height),
        n = page + 1
    ));
    out.push_str(&format!(
        "<rect x=\"0\" y=\"0\" width=\"{}\" height=\"{}\" fill=\"#ffffff\"/>",
        pt(p.width),
        pt(p.height)
    ));
    for d in &plan.decorations {
        if d.pages.contains(&page) {
            decoration_svg(&d.decoration, &mut out);
        }
    }
    for h in plan.header.iter().filter(|h| h.page == page) {
        runs_svg(&h.runs, &mut out);
        for d in &h.rules {
            decoration_svg(d, &mut out);
        }
    }
    for (index, b) in plan.blocks.iter().enumerate() {
        if !(b.page == page || b.repeat_pages.contains(&page)) {
            continue;
        }
        let spec = doc.blocks.get(index);
        out.push_str(&format!(
            "<g class=\"block\" data-block=\"{}\" data-kind=\"{}\">",
            xml_escape(&b.id),
            spec.map(|s| format!("{:?}", s.kind).to_lowercase())
                .unwrap_or_default()
        ));
        runs_svg(&b.prefix, &mut out);
        for line in &b.lines {
            runs_svg(&line.runs, &mut out);
        }
        runs_svg(&b.right, &mut out);
        for d in &b.markers {
            decoration_svg(d, &mut out);
        }
        for d in &b.rules {
            decoration_svg(d, &mut out);
        }
        out.push_str("</g>");
    }
    out.push_str("</svg>");
    out
}

/// Every SVG page of `plan`, in order.
pub fn pages_svg(doc: &Document, p: &Profile, plan: &Plan) -> Vec<String> {
    (0..plan.pages)
        .map(|page| page_svg(doc, p, plan, page))
        .collect()
}

/// A self-contained HTML preview document: the SVG pages stacked in a column,
/// plus the document title. No scripts and no external resources.
pub fn preview_html(title: &str, pages: &[String]) -> String {
    let mut out = String::new();
    out.push_str("<!DOCTYPE html>\n<html lang=\"en\"><head><meta charset=\"utf-8\">");
    out.push_str(&format!("<title>{}</title>", xml_escape(title)));
    out.push_str(
        "<style>body{margin:0;background:#e9e9ee;font-family:system-ui,sans-serif}main{display:flex;flex-direction:column;align-items:center;gap:16px;padding:16px}.page{background:#fff;box-shadow:0 1px 6px rgba(0,0,0,.25);max-width:100%;height:auto}header{padding:8px 16px;color:#444;font-size:13px}</style>",
    );
    out.push_str("</head><body><header>rattle-resume preview — geometry from the accepted plan; browser serif typography is approximate.</header><main>");
    for svg in pages {
        out.push_str(svg);
    }
    out.push_str("</main></body></html>\n");
    out
}
