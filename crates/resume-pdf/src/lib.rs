//! PDF replay of the accepted glyph positions and document structure.
mod stream;
pub use stream::{audit_embedded_fonts, audit_geometry, audit_pdf_bytes};

use anyhow::{ensure, Context, Result};
use krilla::tagging::{
    Artifact, ArtifactType, ContentTag, ListNumbering, SpanTag, Tag, TagGroup, TagTree,
};
use krilla::{
    action::LinkAction,
    annotation::{Annotation, LinkAnnotation, Target},
};
use krilla::{
    geom::{PathBuilder, Point, Rect as PdfRect},
    page::{Page, PageSettings},
    text::{Font, GlyphId, KrillaGlyph},
};
use krilla::{surface::Surface, tagging::Identifier};
use krilla::{Document as Pdf, SerializeSettings};
use resume_fonts::{run_bounds, FontBook};
use resume_model::*;
use resume_proof::AcceptedPlan;
use std::{collections::HashMap, num::NonZeroU16};

fn f(v: i64) -> f32 {
    v as f32 / GRID as f32
}
fn rect(b: Rect) -> Result<PdfRect> {
    PdfRect::from_ltrb(f(b.left), f(b.top), f(b.right), f(b.bottom))
        .context("invalid PDF rectangle")
}

fn add_links<'a>(
    page: &mut Page<'_>,
    rs: impl Iterator<Item = (&'a Run, bool)>,
) -> Result<HashMap<usize, Identifier>> {
    let mut ids = HashMap::new();
    for (r, artifact) in rs {
        if let Some(url) = &r.shape.link {
            let bounds = run_bounds(r)
                .reduce(|a, b| Rect {
                    left: a.left.min(b.left),
                    top: a.top.min(b.top),
                    right: a.right.max(b.right),
                    bottom: a.bottom.max(b.bottom),
                })
                .context("link has no visible glyphs")?;
            let ann = Annotation::new_link(
                LinkAnnotation::new(
                    rect(bounds)?,
                    Target::Action(LinkAction::new(url.clone()).into()),
                ),
                Some(r.shape.text.clone()),
            );
            if artifact {
                page.add_annotation(ann);
            } else {
                ids.insert(r as *const Run as usize, page.add_tagged_annotation(ann));
            }
        }
    }
    Ok(ids)
}
fn draw_run(
    surface: &mut Surface<'_>,
    r: &Run,
    font: &Font,
    artifact: bool,
    links: &mut HashMap<usize, Identifier>,
    batch: bool,
) -> Result<Option<TagGroup>> {
    let identifier = if artifact {
        surface.start_tagged(ContentTag::Artifact(Artifact::with_kind(
            ArtifactType::Header,
        )))
    } else {
        surface.start_tagged(ContentTag::Span(SpanTag::empty()))
    };
    let mut start = 0;
    while start < r.shape.glyphs.len() {
        let first = &r.shape.glyphs[start];
        let mut end = start + 1;
        while end < r.shape.glyphs.len() && r.shape.glyphs[end].start == first.start {
            end += 1;
        }
        ensure!(
            end - start <= 32,
            "unsupported cluster with more than 32 glyphs"
        );
        start = end;
    }
    if batch {
        // Krilla emits one compact TJ run with per-glyph adjustments. Offsets stay
        // relative to the first glyph so the absolute grid origin is not lost, while
        // shared clusters still receive one ActualText mapping.
        if let Some(first) = r.shape.glyphs.first() {
            let offset = |delta: i64| -> f32 {
                // Quantize to PDF's 1000-unit em space so grid-rounded glyph
                // origins do not create tiny per-glyph TJ adjustments.
                let units = (delta as f64 * 1000.0 / r.shape.size as f64).round() as i64;
                units as f32 / 1000.0
            };
            let glyphs = r
                .shape
                .glyphs
                .iter()
                .map(|g| {
                    KrillaGlyph::new(
                        GlyphId::new(g.id.into()),
                        0.0,
                        offset(g.x - first.x),
                        -(g.y - first.y) as f32 / r.shape.size as f32,
                        0.0,
                        g.start..g.end,
                        None,
                    )
                })
                .collect::<Vec<_>>();
            surface.draw_glyphs(
                Point::from_xy(f(r.x + first.x), f(r.y + first.y)),
                &glyphs,
                font.clone(),
                &r.shape.text,
                f(r.shape.size),
                false,
            );
        }
    } else {
        // Absolute placement per cluster prevents line-long advance/TJ accumulation.
        // Single-glyph clusters use a plain Tm/Tj. Shared clusters stay in one call so
        // Krilla supplies one ActualText mapping for ligatures/combining marks.
        let mut start = 0;
        while start < r.shape.glyphs.len() {
            let first = &r.shape.glyphs[start];
            let mut end = start + 1;
            while end < r.shape.glyphs.len() && r.shape.glyphs[end].start == first.start {
                end += 1;
            }
            let glyphs = r.shape.glyphs[start..end]
                .iter()
                .map(|g| {
                    KrillaGlyph::new(
                        GlyphId::new(g.id.into()),
                        0.0,
                        (g.x - first.x) as f32 / r.shape.size as f32,
                        -(g.y - first.y) as f32 / r.shape.size as f32,
                        0.0,
                        g.start..g.end,
                        None,
                    )
                })
                .collect::<Vec<_>>();
            surface.draw_glyphs(
                Point::from_xy(f(r.x + first.x), f(r.y + first.y)),
                &glyphs,
                font.clone(),
                &r.shape.text,
                f(r.shape.size),
                false,
            );
            start = end;
        }
    }
    surface.end_tagged();
    if artifact {
        return Ok(None);
    }
    let mut group = TagGroup::new(Tag::Span);
    if r.shape.link.is_some() {
        group = TagGroup::new(Tag::Link);
        group.push(
            links
                .remove(&(r as *const Run as usize))
                .context("missing link annotation")?,
        );
    }
    group.push(identifier);
    Ok(Some(group))
}

fn ellipse(path: &mut PathBuilder, b: Rect) {
    let x = f(b.left);
    let y = f(b.top);
    let w = f(b.right - b.left);
    let h = f(b.bottom - b.top);
    let k = 0.552_284_8;
    path.move_to(x + w / 2.0, y);
    path.cubic_to(
        x + w / 2.0 + k * w / 2.0,
        y,
        x + w,
        y + h / 2.0 - k * h / 2.0,
        x + w,
        y + h / 2.0,
    );
    path.cubic_to(
        x + w,
        y + h / 2.0 + k * h / 2.0,
        x + w / 2.0 + k * w / 2.0,
        y + h,
        x + w / 2.0,
        y + h,
    );
    path.cubic_to(
        x + w / 2.0 - k * w / 2.0,
        y + h,
        x,
        y + h / 2.0 + k * h / 2.0,
        x,
        y + h / 2.0,
    );
    path.cubic_to(
        x,
        y + h / 2.0 - k * h / 2.0,
        x + w / 2.0 - k * w / 2.0,
        y,
        x + w / 2.0,
        y,
    );
    path.close();
}
fn rgb_color(color: &str) -> Result<krilla::color::rgb::Color> {
    ensure!(
        color.len() == 7 && color.starts_with('#'),
        "invalid fill colour {color}"
    );
    let parse = |range: std::ops::Range<usize>| -> Result<u8> {
        u8::from_str_radix(&color[range], 16).context("invalid fill colour")
    };
    Ok(krilla::color::rgb::Color::new(
        parse(1..3)?,
        parse(3..5)?,
        parse(5..7)?,
    ))
}

fn decoration_fill(d: &Decoration) -> Result<Option<krilla::paint::Fill>> {
    if let Some(fill) = &d.fill {
        return Ok(Some(krilla::paint::Fill {
            paint: rgb_color(&fill.color)?.into(),
            opacity: krilla::num::NormalizedF32::ONE,
            rule: krilla::paint::FillRule::NonZero,
        }));
    }
    Ok(None)
}

/// Load an image decoration's asset: the bytes must be the exact file whose
/// SHA-256 is recorded, and PNG/JPEG are embedded as XObjects.
fn load_image(
    image_ref: &ImageRef,
    assets: &HashMap<String, Vec<u8>>,
) -> Result<krilla::image::Image> {
    let bytes = assets
        .get(&image_ref.asset)
        .with_context(|| format!("image asset {} is not in the bundle", image_ref.asset))?;
    let digest = resume_model::digest(bytes);
    ensure!(
        digest == image_ref.sha256,
        "image asset {} digest differs from the declaration",
        image_ref.asset
    );
    let lower = image_ref.asset.to_ascii_lowercase();
    if lower.ends_with(".png") {
        krilla::image::Image::from_png(bytes.clone().into(), false)
    } else if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        krilla::image::Image::from_jpeg(bytes.clone().into(), false)
    } else {
        anyhow::bail!("unsupported image asset type: {}", image_ref.asset);
    }
    .map_err(|error| anyhow::anyhow!("image {}: {error}", image_ref.asset))
}

/// Draw a prepared image into the decoration rect (the current transform
/// scales the unit image to the rect).
fn draw_image(surface: &mut Surface<'_>, d: &Decoration, image: krilla::image::Image) {
    let width = f(d.rect.right - d.rect.left);
    let height = f(d.rect.bottom - d.rect.top);
    let transform = krilla::geom::Transform::from_row(
        width,
        0.0,
        0.0,
        -height,
        f(d.rect.left),
        f(d.rect.bottom),
    );
    surface.push_transform(&transform);
    surface.draw_image(image, krilla::geom::Size::from_wh(1.0, 1.0).unwrap());
    surface.pop();
}

fn decorations(
    surface: &mut Surface<'_>,
    items: &[Decoration],
    assets: &HashMap<String, Vec<u8>>,
) -> Result<()> {
    if items.is_empty() {
        return Ok(());
    }
    // Resolve and validate every item first: a bad image digest must fail
    // before any tagged content is opened.
    let mut images = Vec::with_capacity(items.len());
    for d in items {
        if let Some(image_ref) = &d.image {
            images.push(Some(load_image(image_ref, assets)?));
        } else {
            images.push(None);
        }
    }
    surface.start_tagged(ContentTag::Artifact(Artifact::with_kind(
        ArtifactType::Layout,
    )));
    for (d, image) in items.iter().zip(images) {
        if let Some(image) = image {
            draw_image(surface, d, image);
            continue;
        }
        if let Some(fill) = decoration_fill(d)? {
            let mut path = PathBuilder::new();
            path.push_rect(rect(d.rect)?);
            surface.set_fill(Some(fill));
            surface.draw_path(&path.finish().context("invalid decoration path")?);
            continue;
        }
        let mut path = PathBuilder::new();
        if d.circle {
            ellipse(&mut path, d.rect);
            let inset = GRID / 2;
            ellipse(
                &mut path,
                Rect {
                    left: d.rect.left + inset,
                    top: d.rect.top + inset,
                    right: d.rect.right - inset,
                    bottom: d.rect.bottom - inset,
                },
            );
            surface.set_fill(Some(krilla::paint::Fill {
                rule: krilla::paint::FillRule::EvenOdd,
                ..Default::default()
            }));
        } else {
            path.push_rect(rect(d.rect)?);
        }
        surface.draw_path(&path.finish().context("invalid decoration path")?);
    }
    surface.end_tagged();
    Ok(())
}

pub fn emit(accepted: &AcceptedPlan, book: &FontBook) -> Result<Vec<u8>> {
    emit_with(accepted, book, &HashMap::new(), true, true, false)
}

/// Emit the PDF while resolving image decorations from `assets` (asset name to
/// file bytes; the bytes must hash to the decoration's recorded SHA-256).
pub fn emit_with_assets(
    accepted: &AcceptedPlan,
    book: &FontBook,
    assets: &HashMap<String, Vec<u8>>,
) -> Result<Vec<u8>> {
    emit_with(accepted, book, assets, true, true, false)
}

/// Replay the serialization used by bundles exported before batched/Krilla
/// content-stream compression.
pub fn emit_legacy(accepted: &AcceptedPlan, book: &FontBook) -> Result<Vec<u8>> {
    emit_with(accepted, book, &HashMap::new(), false, false, true)
}

/// Previous compact encoding: absolute per-cluster glyph placement followed by
/// lopdf stream compaction. Kept for replaying historical bundles.
pub fn emit_compact(accepted: &AcceptedPlan, book: &FontBook) -> Result<Vec<u8>> {
    stream::compact(&emit_legacy(accepted, book)?)
}

fn emit_with(
    accepted: &AcceptedPlan,
    book: &FontBook,
    assets: &HashMap<String, Vec<u8>>,
    batch: bool,
    compress_content_streams: bool,
    xmp_metadata: bool,
) -> Result<Vec<u8>> {
    let p = accepted.profile();
    let plan = accepted.plan();
    ensure!(
        plan.fonts.len() == 3
            && [Face::Regular, Face::Bold, Face::Italic]
                .into_iter()
                .enumerate()
                .all(|(i, face)| plan.fonts[i] == book.hash(face)),
        "font bundle changed after proof"
    );
    let fonts = [Face::Regular, Face::Bold, Face::Italic]
        .into_iter()
        .map(|face| {
            Font::new(book.data(face).to_vec().into(), 0).context("PDF font parsing")
        })
        .collect::<Result<Vec<_>>>()?;
    let mut document = Pdf::new_with(SerializeSettings {
        enable_tagging: true,
        compress_content_streams,
        xmp_metadata,
        ..Default::default()
    });
    let mut tree = TagTree::new();
    tree.lang = Some("en-US".into());
    for page_index in 0..plan.pages {
        let mut page = document.start_page_with(
            PageSettings::from_wh(f(p.width), f(p.height)).context("invalid PDF page size")?,
        );
        let header_runs = plan
            .header
            .iter()
            .filter(|h| h.page == page_index)
            .flat_map(|h| h.runs.iter().map(move |r| (r, page_index > 0)));
        let body_runs = plan
            .blocks
            .iter()
            .filter(|b| b.page == page_index || b.repeat_pages.contains(&page_index))
            .flat_map(|b| {
                b.prefix
                    .iter()
                    .chain(b.lines.iter().flat_map(|l| &l.runs))
                    .chain(&b.right)
            })
            .map(|r| (r, false));
        let mut links = add_links(&mut page, header_runs.chain(body_runs))?;
        let mut surface = page.surface();
        // Page-level region decorations (fills, rules, images) are drawn first,
        // so text sits on top of them.
        let page_decorations: Vec<Decoration> = plan
            .decorations
            .iter()
            .filter(|d| d.pages.contains(&page_index))
            .map(|d| d.decoration.clone())
            .collect();
        decorations(&mut surface, &page_decorations, assets)?;
        for h in plan.header.iter().filter(|h| h.page == page_index) {
            let mut group = TagGroup::new(Tag::P);
            for r in &h.runs {
                if let Some(child) = draw_run(
                    &mut surface,
                    r,
                    &fonts[r.shape.face.index()],
                    page_index > 0,
                    &mut links,
                    batch,
                )? {
                    group.push(child);
                }
            }
            decorations(&mut surface, &h.rules, assets)?;
            if page_index == 0 {
                tree.push(group);
            }
        }
        for (index, b) in plan
            .blocks
            .iter()
            .enumerate()
            .filter(|(_, b)| b.page == page_index || b.repeat_pages.contains(&page_index))
        {
            let spec = &accepted.document().blocks[index];
            let mut group = if spec.kind == Kind::Section {
                TagGroup::new(Tag::Hn(
                    NonZeroU16::new(1).unwrap(),
                    Some(text(&spec.spans)),
                ))
            } else {
                TagGroup::new(Tag::P)
            };
            for r in b
                .prefix
                .iter()
                .chain(b.lines.iter().flat_map(|l| &l.runs))
                .chain(&b.right)
            {
                if let Some(child) = draw_run(
                    &mut surface,
                    r,
                    &fonts[r.shape.face.index()],
                    false,
                    &mut links,
                    batch,
                )? {
                    group.push(child);
                }
            }
            if spec.kind == Kind::Bullet {
                let mut body = TagGroup::new(Tag::LBody);
                body.push(group);
                let mut item = TagGroup::new(Tag::LI);
                item.push(body);
                let mut list = TagGroup::new(Tag::L(ListNumbering::Disc));
                list.push(item);
                tree.push(list);
            } else {
                tree.push(group);
            }
            decorations(&mut surface, &b.markers, assets)?;
            decorations(&mut surface, &b.rules, assets)?;
        }
        surface.finish();
        page.finish();
    }
    document.set_tag_tree(tree);
    Ok(document.finish()?)
}
