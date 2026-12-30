//! Pagination helpers and decoration resolution for `layout`.

use anyhow::{ensure, Context, Result};
use resume_model::*;

use crate::regions::Regions;

pub(crate) fn take_planned(prepared: &mut [PlannedBlock], idx: usize) -> PlannedBlock {
    std::mem::replace(
        &mut prepared[idx],
        PlannedBlock {
            id: String::new(),
            page: 0,
            region: Rect {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            },
            lines: vec![],
            prefix: vec![],
            right: vec![],
            markers: vec![],
            rules: vec![],
            repeat_pages: vec![],
        },
    )
}

pub(crate) fn translate(b: &mut PlannedBlock, dy: i64, page: usize) {
    b.page = page;
    b.region.top += dy;
    b.region.bottom += dy;
    for l in &mut b.lines {
        l.baseline += dy;
        for r in &mut l.runs {
            r.y += dy;
        }
    }
    for r in b.prefix.iter_mut().chain(&mut b.right) {
        r.y += dy;
    }
    for d in b.markers.iter_mut().chain(&mut b.rules) {
        d.rect.top += dy;
        d.rect.bottom += dy;
    }
}

pub(crate) fn resolve_decorations(
    doc: &Document,
    p: &Profile,
    regions: &Regions,
    pages: usize,
) -> Result<Vec<PageDecoration>> {
    let mut out = Vec::with_capacity(doc.decorations.len());
    let all_pages: Vec<usize> = (0..pages).collect();
    for d in &doc.decorations {
        let region = regions
            .named
            .iter()
            .find(|r| r.name == d.region())
            .with_context(|| format!("decoration region {} is not in the layout", d.region()))?;
        let top = 0i64;
        let bottom = if region.band {
            regions.band_height
        } else {
            p.height
        };
        let rect = Rect {
            left: region.frame.left,
            right: region.frame.right,
            top,
            bottom,
        };
        let ensure_contained = |r: Rect| -> Result<()> {
            ensure!(
                r.left >= 0
                    && r.top >= 0
                    && r.right <= p.width
                    && r.bottom <= p.height
                    && r.left < r.right
                    && r.top < r.bottom,
                "decoration for region {} exceeds the page",
                region.name
            );
            ensure!(
                rect.left <= r.left
                    && r.right <= rect.right
                    && rect.top <= r.top
                    && r.bottom <= rect.bottom,
                "decoration for region {} exceeds its region frame",
                region.name
            );
            Ok(())
        };
        let decoration = match d {
            RegionDecoration::Fill { color, .. } => {
                ensure_contained(rect)?;
                Decoration {
                    rect,
                    circle: false,
                    fill: Some(Fill {
                        color: color.clone(),
                    }),
                    rule: None,
                    image: None,
                }
            }
            RegionDecoration::Rule { thickness, y, .. } => {
                let y = y.unwrap_or(0);
                let r = Rect {
                    left: rect.left,
                    right: rect.right,
                    top: y,
                    bottom: y + thickness,
                };
                ensure_contained(r)?;
                Decoration {
                    rect: r,
                    circle: false,
                    fill: None,
                    rule: Some(Rule {
                        thickness: *thickness,
                    }),
                    image: None,
                }
            }
            RegionDecoration::Image { asset, sha256, .. } => {
                ensure_contained(rect)?;
                Decoration {
                    rect,
                    circle: false,
                    fill: None,
                    rule: None,
                    image: Some(ImageRef {
                        asset: asset.clone(),
                        sha256: sha256.clone(),
                    }),
                }
            }
        };
        out.push(PageDecoration {
            pages: all_pages.clone(),
            decoration,
        });
    }
    Ok(out)
}
