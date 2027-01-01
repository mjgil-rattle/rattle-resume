use anyhow::{bail, ensure, Context, Result};
use lopdf::content::{Content, Operation};
use lopdf::{Document, Object, ObjectId, SaveOptions, StringFormat};
use resume_model::{Plan, Run, GRID};
use std::collections::BTreeMap;

const GRID_POINT: f64 = 1.0 / GRID as f64;
const FONT_UNITS: f64 = 1000.0;
const SINGLE_GLYPH: [&str; 10] = ["q", "cm", "g", "BT", "Tr", "Tf", "Tm", "Tj", "ET", "Q"];

struct Widths {
    default: f64,
    by_cid: BTreeMap<u16, f64>,
}

impl Widths {
    fn get(&self, cid: u16) -> f64 {
        self.by_cid.get(&cid).copied().unwrap_or(self.default)
    }
}

type PageFonts = BTreeMap<Vec<u8>, Widths>;

fn page_fonts(pdf: &Document, page: ObjectId) -> Result<PageFonts> {
    let resources = pdf
        .get_dictionary(page)?
        .get_deref(b"Resources", pdf)?
        .as_dict()?;
    let Ok(fonts) = resources.get_deref(b"Font", pdf) else {
        return Ok(BTreeMap::new());
    };
    fonts
        .as_dict()?
        .iter()
        .map(|(name, font)| {
            let font = pdf.dereference(font)?.1.as_dict()?;
            ensure!(
                font.get(b"Encoding")?.as_name()? == b"Identity-H",
                "unsupported PDF font encoding"
            );
            let [descendant] = font.get(b"DescendantFonts")?.as_array()?.as_slice() else {
                bail!("expected one PDF descendant font");
            };
            let descendant = pdf.dereference(descendant)?.1.as_dict()?;
            let mut widths = Widths {
                default: descendant
                    .get(b"DW")
                    .map_or(Ok(FONT_UNITS), Object::as_float_f64)?,
                by_cid: BTreeMap::new(),
            };
            if let Ok(entries) = descendant.get_deref(b"W", pdf) {
                let mut entries = entries.as_array()?.iter();
                while let Some(first) = entries.next() {
                    let first = u16::try_from(first.as_i64()?)?;
                    match entries.next().context("truncated PDF width table")? {
                        Object::Array(individual) => {
                            for (offset, width) in individual.iter().enumerate() {
                                let cid = u16::try_from(usize::from(first) + offset)?;
                                widths.by_cid.insert(cid, width.as_float_f64()?);
                            }
                        }
                        last => {
                            let last = u16::try_from(last.as_i64()?)?;
                            let width = entries
                                .next()
                                .context("missing PDF range width")?
                                .as_float_f64()?;
                            widths.by_cid.extend((first..=last).map(|cid| (cid, width)));
                        }
                    }
                }
            }
            Ok((name.clone(), widths))
        })
        .collect()
}

fn page_content(pdf: &Document, page: ObjectId) -> Result<(ObjectId, Content)> {
    let contents = pdf.get_page_contents(page);
    let [id] = contents.as_slice() else {
        bail!("expected one PDF content stream per page");
    };
    let stream = pdf.get_object(*id)?.as_stream()?;
    Ok((*id, Content::decode(&stream.get_plain_content()?)?))
}

fn point(matrix: &[Object]) -> Result<(f64, f64)> {
    let [a, b, c, d, x, y] = matrix else {
        bail!("invalid PDF text matrix");
    };
    ensure!(
        a.as_float_f64()? == 1.0
            && b.as_float_f64()? == 0.0
            && c.as_float_f64()? == 0.0
            && d.as_float_f64()? == -1.0,
        "unsupported PDF text matrix"
    );
    Ok((x.as_float_f64()?, y.as_float_f64()?))
}

fn simple_glyph(ops: &[Operation]) -> Option<(&[Operation], (f64, f64), [u8; 2])> {
    let group = ops.get(..SINGLE_GLYPH.len())?;
    if !group.iter().map(|op| op.operator.as_str()).eq(SINGLE_GLYPH) {
        return None;
    }
    let [encoded] = group[7].operands.as_slice() else {
        return None;
    };
    Some((
        group,
        point(&group[6].operands).ok()?,
        encoded.as_str().ok()?.try_into().ok()?,
    ))
}

fn font_selection(operands: &[Object]) -> Result<(&[u8], f64)> {
    let [name, size] = operands else {
        bail!("invalid PDF font selection")
    };
    let size = size.as_float_f64()?;
    ensure!(size > 0.0 && size.is_finite(), "invalid PDF font size");
    Ok((name.as_name()?, size))
}

fn show_bytes(items: &mut Vec<Object>, bytes: &mut Vec<u8>) {
    if !bytes.is_empty() {
        items.push(Object::String(
            std::mem::take(bytes),
            StringFormat::Hexadecimal,
        ));
    }
}

fn compact_glyphs(mut remaining: &[Operation], fonts: &PageFonts) -> Result<Vec<Operation>> {
    let mut result = Vec::new();
    while !remaining.is_empty() {
        let Some((first, (origin, y), cid)) = simple_glyph(remaining) else {
            result.push(remaining[0].clone());
            remaining = &remaining[1..];
            continue;
        };
        let (font, size) = font_selection(&first[5].operands)?;
        let widths = fonts.get(font).context("unknown PDF font")?;
        let mut encoded = cid.to_vec();
        let mut items = Vec::new();
        let mut pen = widths.get(u16::from_be_bytes(cid));
        let mut count = first.len();
        while let Some((next, (x, next_y), cid)) = simple_glyph(&remaining[count..]) {
            if next_y != y
                || !first[..6]
                    .iter()
                    .zip(next)
                    .all(|(a, b)| a.operands == b.operands)
            {
                break;
            }
            // HarfRust positions are in integer font units before rounding to the page grid.
            // Re-anchor at the first glyph and use integral TJ adjustments where the
            // reconstructed position stays within the original grid tolerance.
            let offset = ((x - origin) * FONT_UNITS / size).round();
            let grid_x = (x * GRID as f64).round() / GRID as f64;
            if (origin + offset * size / FONT_UNITS - grid_x).abs() >= GRID_POINT {
                break;
            }
            let adjustment = pen - offset;
            if adjustment != 0.0 {
                show_bytes(&mut items, &mut encoded);
                items.push(if adjustment.fract() == 0.0 {
                    Object::Integer(adjustment as i64)
                } else {
                    Object::Real(adjustment)
                });
            }
            encoded.extend_from_slice(&cid);
            pen = offset + widths.get(u16::from_be_bytes(cid));
            count += next.len();
        }
        if count == first.len() {
            result.extend_from_slice(first);
        } else {
            show_bytes(&mut items, &mut encoded);
            result.extend_from_slice(&first[..7]);
            result.push(Operation::new("TJ", vec![Object::Array(items)]));
            result.extend_from_slice(&first[8..]);
        }
        remaining = &remaining[count..];
    }
    Ok(result)
}

fn compress_stream(stream: &mut lopdf::Stream, level: u32) -> Result<()> {
    use flate2::{write::ZlibEncoder, Compression};
    use std::io::Write;
    if stream.dict.get(b"Filter").is_err() {
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::new(level));
        encoder.write_all(&stream.content)?;
        let compressed = encoder.finish()?;
        if compressed.len() + 19 < stream.content.len() {
            stream.dict.set("Filter", "FlateDecode");
            stream.set_content(compressed);
        }
    }
    Ok(())
}

pub(crate) fn compact(bytes: &[u8]) -> Result<Vec<u8>> {
    let mut pdf = Document::load_mem(bytes)?;
    for page in pdf.get_pages().into_values() {
        let (id, content) = page_content(&pdf, page)?;
        let operations = compact_glyphs(&content.operations, &page_fonts(&pdf, page)?)?;
        pdf.get_object_mut(id)?
            .as_stream_mut()?
            .set_plain_content(Content { operations }.encode()?);
    }
    for object in pdf.objects.values_mut() {
        if let Object::Stream(stream) = object {
            if !matches!(
                stream.dict.get(b"Type").and_then(Object::as_name),
                Ok(b"Metadata")
            ) {
                compress_stream(stream, 6)?;
            }
        }
    }
    let options = SaveOptions::builder()
        .use_object_streams(true)
        .use_xref_streams(true)
        .compression_level(6)
        .build();
    let mut output = Vec::new();
    pdf.save_with_options(&mut output, options)?;
    Ok(output)
}

fn glyph_origins(operations: &[Operation], fonts: &PageFonts) -> Result<Vec<(f64, f64)>> {
    let mut origins = Vec::new();
    let mut selected_font = None;
    let mut position = None;
    for operation in operations {
        let operands = operation.operands.as_slice();
        let items = match (operation.operator.as_str(), operands) {
            ("BT" | "ET", []) => {
                selected_font = None;
                position = None;
                continue;
            }
            ("Tf", _) => {
                let (font, size) = font_selection(operands)?;
                selected_font = Some((
                    fonts.get(font).context("unknown PDF font")?,
                    size / FONT_UNITS,
                ));
                continue;
            }
            ("Tm", _) => {
                position = Some(point(operands)?);
                continue;
            }
            ("Tj", [item]) => std::slice::from_ref(item),
            ("TJ", [items]) => items.as_array()?.as_slice(),
            ("Tj" | "TJ" | "Td" | "TD" | "T*" | "'" | "\"" | "Tc" | "Tw" | "Tz" | "Ts", _) => {
                bail!("unsupported PDF text operation {}", operation.operator);
            }
            _ => continue,
        };
        let (widths, scale) = selected_font.context("PDF text without a selected font")?;
        let (x, y) = position.as_mut().context("PDF text without a position")?;
        for item in items {
            match item {
                Object::String(encoded, _) => {
                    let (cids, trailing) = encoded.as_chunks::<2>();
                    ensure!(trailing.is_empty(), "truncated PDF glyph code");
                    for &cid in cids {
                        origins.push((*x, *y));
                        *x += widths.get(u16::from_be_bytes(cid)) * scale;
                    }
                }
                adjustment => *x -= adjustment.as_float_f64()? * scale,
            }
        }
    }
    Ok(origins)
}

fn page_runs(plan: &Plan, page: usize) -> impl Iterator<Item = &Run> {
    let header = plan
        .header
        .iter()
        .filter(move |h| h.page == page)
        .flat_map(|h| &h.runs);
    let body = plan
        .blocks
        .iter()
        .filter(move |b| b.page == page || b.repeat_pages.contains(&page))
        .flat_map(|b| {
            b.prefix
                .iter()
                .chain(b.lines.iter().flat_map(|l| &l.runs))
                .chain(&b.right)
        });
    header.chain(body)
}

fn audit_structure(pdf: &Document, plan: &Plan) -> Result<()> {
    let pages = pdf.get_pages();
    ensure!(
        pages.len() == plan.pages,
        "PDF page count differs from checked plan"
    );
    let catalog = pdf.catalog()?;
    ensure!(
        catalog.get(b"StructTreeRoot").is_ok(),
        "missing PDF structure tags"
    );
    if let Ok(mark_info) = catalog.get_deref(b"MarkInfo", pdf) {
        let marked = mark_info
            .as_dict()?
            .get(b"Marked")
            .ok()
            .and_then(|object| object.as_bool().ok())
            .unwrap_or(false);
        ensure!(marked, "missing PDF structure tags");
    }
    for page in pages.values() {
        let page_dict = pdf.get_dictionary(*page)?;
        let Ok(resources) = page_dict.get_deref(b"Resources", pdf) else {
            continue;
        };
        let resources = resources.as_dict()?;
        let Ok(fonts) = resources.get_deref(b"Font", pdf) else {
            continue;
        };
        for (_name, font) in fonts.as_dict()? {
            let font_dict = pdf.dereference(font)?.1.as_dict()?;
            ensure!(
                font_dict.get(b"ToUnicode").is_ok(),
                "PDF font lacks Unicode mapping"
            );
            let descriptor = if let Ok(descriptor) = font_dict.get_deref(b"FontDescriptor", pdf) {
                descriptor.as_dict()?
            } else if let Ok(descendants) = font_dict.get_deref(b"DescendantFonts", pdf) {
                let [descendant] = descendants.as_array()?.as_slice() else {
                    bail!("expected one PDF descendant font");
                };
                pdf.dereference(descendant)?
                    .1
                    .as_dict()?
                    .get_deref(b"FontDescriptor", pdf)?
                    .as_dict()?
            } else {
                bail!("PDF font lacks a descriptor")
            };
            let embedded = [b"FontFile".as_slice(), b"FontFile2", b"FontFile3"]
                .iter()
                .any(|key| descriptor.get(key).is_ok());
            ensure!(embedded, "PDF font is not embedded");
        }
    }
    Ok(())
}

/// Embedded font summary for the ATS report: one entry per font resource in
/// the PDF (deduplicated), with its PostScript name, embedding flag and
/// Unicode-map flag.
pub fn audit_embedded_fonts(bytes: &[u8]) -> Result<Vec<serde_json::Value>> {
    let pdf = Document::load_mem(bytes)?;
    let mut seen = std::collections::BTreeSet::new();
    let mut out = vec![];
    for (_page, page_id) in pdf.get_pages() {
        let page_dict = pdf.get_dictionary(page_id)?;
        let Ok(resources) = page_dict.get_deref(b"Resources", &pdf) else {
            continue;
        };
        let resources = resources.as_dict()?;
        let Ok(fonts) = resources.get_deref(b"Font", &pdf) else {
            continue;
        };
        for (_name, font) in fonts.as_dict()? {
            let font_dict = pdf.dereference(font)?.1.as_dict()?;
            let base = font_dict
                .get(b"BaseFont")
                .ok()
                .and_then(|v| v.as_name().ok())
                .map(|name| String::from_utf8_lossy(name).to_string())
                .unwrap_or_default();
            if !seen.insert(base.clone()) {
                continue;
            }
            let descriptor = if let Ok(descriptor) = font_dict.get_deref(b"FontDescriptor", &pdf) {
                descriptor.as_dict()?
            } else if let Ok(descendants) = font_dict.get_deref(b"DescendantFonts", &pdf) {
                let [descendant] = descendants.as_array()?.as_slice() else {
                    bail!("expected one PDF descendant font");
                };
                pdf.dereference(descendant)?
                    .1
                    .as_dict()?
                    .get_deref(b"FontDescriptor", &pdf)?
                    .as_dict()?
            } else {
                bail!("PDF font lacks a descriptor")
            };
            let embedded = [b"FontFile".as_slice(), b"FontFile2", b"FontFile3"]
                .iter()
                .any(|key| descriptor.get(key).is_ok());
            out.push(serde_json::json!({
                "base_font": base,
                "embedded": embedded,
                "unicode_map": font_dict.get(b"ToUnicode").is_ok(),
            }));
        }
    }
    out.sort_by(|a, b| a["base_font"].as_str().cmp(&b["base_font"].as_str()));
    Ok(out)
}

/// Check structure tags, embedded/Unicode fonts, cluster origins, and links in
/// a single PDF parse.
pub fn audit_pdf_bytes(bytes: &[u8], plan: &Plan) -> Result<(usize, usize)> {
    let pdf = Document::load_mem(bytes)?;
    audit_structure(&pdf, plan)?;
    audit_geometry_doc(&pdf, plan)
}

/// Check serialized cluster origins and link destinations against the accepted plan.
pub fn audit_geometry(bytes: &[u8], plan: &Plan) -> Result<(usize, usize)> {
    let pdf = Document::load_mem(bytes)?;
    audit_geometry_doc(&pdf, plan)
}

pub fn audit_geometry_doc(pdf: &Document, plan: &Plan) -> Result<(usize, usize)> {
    let pages = pdf.get_pages();
    ensure!(
        pages.len() == plan.pages,
        "PDF page count differs from checked plan"
    );
    let mut cluster_count = 0;
    let mut link_count = 0;
    for (index, page) in pages.into_values().enumerate() {
        let (_, content) = page_content(pdf, page)?;
        let origins = glyph_origins(&content.operations, &page_fonts(pdf, page)?)?;
        let mut actual = origins.into_iter();
        for run in page_runs(plan, index) {
            let mut previous = None;
            for glyph in &run.shape.glyphs {
                let (x, y) = actual
                    .next()
                    .context("PDF glyph missing from accepted plan")?;
                if previous != Some(glyph.start) {
                    let expected_x = (run.x + glyph.x) as f64 / GRID as f64;
                    let expected_y = (run.y + glyph.y) as f64 / GRID as f64;
                    ensure!((x - expected_x).abs() <= GRID_POINT && (y - expected_y).abs() <= GRID_POINT,
                        "PDF glyph-cluster origin shifted on page {}: expected ({expected_x},{expected_y}), got ({x},{y})", index + 1);
                    cluster_count += 1;
                    previous = Some(glyph.start);
                }
            }
        }
        ensure!(
            actual.next().is_none(),
            "extra PDF glyphs on page {}",
            index + 1
        );
        let mut expected = page_runs(plan, index)
            .filter_map(|r| r.shape.link.as_deref().map(str::as_bytes))
            .collect::<Vec<_>>();
        let annotations = pdf.get_page_annotations(page)?;
        let mut actual = Vec::new();
        for annotation in annotations {
            if annotation.get(b"Subtype")?.as_name()? == b"Link" {
                let action = annotation.get_deref(b"A", pdf)?.as_dict()?;
                ensure!(
                    action.get(b"S")?.as_name()? == b"URI",
                    "unsupported PDF link action"
                );
                actual.push(action.get(b"URI")?.as_str()?);
            }
        }
        expected.sort_unstable();
        actual.sort_unstable();
        ensure!(
            actual == expected,
            "PDF links differ from accepted plan on page {}",
            index + 1
        );
        link_count += actual.len();
    }
    ensure!(cluster_count > 0, "PDF has no checked text origins");
    Ok((cluster_count, link_count))
}
