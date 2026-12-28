//! Pinned static Libertine faces and final-fragment shaping.
use anyhow::{ensure, Context, Result};
use resume_model::*;
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    sync::Arc,
};
type ShapeKey = (String, usize, i64, Option<String>, bool);

const REGULAR: &[u8] = include_bytes!("../../../assets/fonts/regular.otf");
const BOLD: &[u8] = include_bytes!("../../../assets/fonts/bold.otf");
const ITALIC: &[u8] = include_bytes!("../../../assets/fonts/italic.otf");

pub use ttf_parser::{Face as ParsedFace, GlyphId};

pub struct FontBook {
    bytes: [Arc<Vec<u8>>; 3],
    hashes: [String; 3],
    coverage: [HashSet<char>; 3],
    fonts: [harfrust::Font; 3],
    cache: RefCell<HashMap<ShapeKey, ShapedRun>>,
    box_cache: [RefCell<HashMap<u16, Option<ttf_parser::Rect>>>; 3],
}
impl FontBook {
    pub fn bundled() -> Result<Self> {
        let bytes: [Arc<Vec<u8>>; 3] = [
            Arc::new(REGULAR.to_vec()),
            Arc::new(BOLD.to_vec()),
            Arc::new(ITALIC.to_vec()),
        ];
        let mut coverage = [HashSet::new(), HashSet::new(), HashSet::new()];
        for (index, data) in bytes.iter().enumerate() {
            let face = ttf_parser::Face::parse(data, 0)?;
            ensure!(
                face.units_per_em() == 1000 && !face.is_variable(),
                "initial PDF contract requires static 1000-UPEM fonts"
            );
            if let Some(cmap) = face.tables().cmap {
                for subtable in cmap.subtables {
                    if subtable.is_unicode() {
                        subtable.codepoints(|cp| {
                            if subtable.glyph_index(cp).is_some() {
                                if let Some(c) = char::from_u32(cp) {
                                    coverage[index].insert(c);
                                }
                            }
                        });
                    }
                }
            }
        }
        let hashes = std::array::from_fn(|i| digest(bytes[i].as_slice()));
        let fonts = std::array::from_fn(|i| {
            harfrust::Font::new(bytes[i].as_ref().clone(), 0).expect("validated font")
        });
        let box_cache = std::array::from_fn(|_| RefCell::new(HashMap::new()));
        Ok(Self {
            bytes,
            hashes,
            coverage,
            fonts,
            cache: RefCell::new(HashMap::new()),
            box_cache,
        })
    }
    pub fn parsed(&self, face: Face) -> Result<ParsedFace<'_>> {
        Ok(ttf_parser::Face::parse(self.data(face), 0)?)
    }
    pub fn data(&self, face: Face) -> &[u8] {
        self.bytes[face.index()].as_slice()
    }
    /// Share the pinned font bytes with PDF emission without copying them again.
    pub fn data_arc(&self, face: Face) -> Arc<Vec<u8>> {
        Arc::clone(&self.bytes[face.index()])
    }
    pub fn hashes(&self) -> Vec<String> {
        self.hashes.to_vec()
    }
    fn ensure_glyph_boxes(&self, face: Face, ids: &[u16]) -> Result<()> {
        let index = face.index();
        {
            let cache = self.box_cache[index].borrow();
            if ids.iter().all(|id| cache.contains_key(id)) {
                return Ok(());
            }
        }
        let parsed = ttf_parser::Face::parse(self.data(face), 0)?;
        let mut cache = self.box_cache[index].borrow_mut();
        for &id in ids {
            cache
                .entry(id)
                .or_insert_with(|| parsed.glyph_bounding_box(GlyphId(id)));
        }
        Ok(())
    }
    /// Raw font-unit glyph bounding boxes, cached per face across layouts and RR1 encoding.
    pub fn glyph_boxes(&self, face: Face, ids: &[u16]) -> Result<Vec<Option<ttf_parser::Rect>>> {
        self.ensure_glyph_boxes(face, ids)?;
        let cache = self.box_cache[face.index()].borrow();
        Ok(ids
            .iter()
            .map(|id| cache.get(id).copied().flatten())
            .collect())
    }
    pub fn shape(
        &self,
        text: &str,
        face: Face,
        size: i64,
        link: Option<String>,
    ) -> Result<ShapedRun> {
        self.shape_with_caps(text, face, size, link, false)
    }
    fn shape_with_caps(
        &self,
        text: &str,
        face: Face,
        size: i64,
        link: Option<String>,
        small_caps: bool,
    ) -> Result<ShapedRun> {
        ensure!((pt(8)..=pt(36)).contains(&size), "unsupported font size");
        let key = (
            text.to_owned(),
            face.index(),
            size,
            link.clone(),
            small_caps,
        );
        if let Some(cached) = self.cache.borrow().get(&key) {
            return Ok(cached.clone());
        }
        let supported = &self.coverage[face.index()];
        for c in text.chars() {
            ensure!(supported.contains(&c), "missing glyph U+{:04X}", c as u32);
        }
        let font = harfrust::ShaperFont::new(&self.fonts[face.index()]);
        let mut buffer = harfrust::Buffer::new();
        buffer.push_str(text);
        buffer.guess_segment_properties();
        let caps_feature = [harfrust::Feature::new(harfrust::Tag::new(b"smcp"), 1, ..)];
        let features = if small_caps { &caps_feature[..] } else { &[] };
        harfrust::shape(
            &font,
            &mut buffer,
            harfrust::ShapeOptions::default().features(features),
        )
        .context("shaping failed")?;
        let infos = buffer.glyph_infos();
        let positions = buffer.glyph_positions();
        let ids = infos
            .iter()
            .map(|info| {
                let id = u16::try_from(info.glyph_id)?;
                ensure!(id != 0, "missing shaped glyph");
                Ok(id)
            })
            .collect::<Result<Vec<_>>>()?;
        let boxes = self.glyph_boxes(face, &ids)?;
        // Resolve cluster ends in one backward pass instead of scanning the
        // remaining glyphs for every glyph.
        let mut ends = vec![text.len(); infos.len()];
        for i in (0..infos.len().saturating_sub(1)).rev() {
            ends[i] = if infos[i].cluster == infos[i + 1].cluster {
                ends[i + 1]
            } else {
                infos[i + 1].cluster as usize
            };
        }
        let mut glyphs = vec![];
        let mut pen: i64 = 0;
        for (i, ((info, pos), (&id, bounds))) in infos
            .iter()
            .zip(positions)
            .zip(ids.iter().zip(&boxes))
            .enumerate()
        {
            let start = info.cluster as usize;
            let end = ends[i];
            ensure!(
                start < end && text.is_char_boundary(start) && text.is_char_boundary(end),
                "invalid shaping cluster"
            );
            let bounds = bounds.map(|b| Rect {
                left: floor_div(i64::from(b.x_min) * size, 1000) - 2,
                top: floor_div(-i64::from(b.y_max) * size, 1000) - 2,
                right: ceil_div(i64::from(b.x_max) * size, 1000) + 2,
                bottom: ceil_div(-i64::from(b.y_min) * size, 1000) + 2,
            });
            let x = round_div((pen + i64::from(pos.x_offset)) * size, 1000);
            let y = -round_div(i64::from(pos.y_offset) * size, 1000);
            glyphs.push(Glyph {
                id,
                start,
                end,
                x,
                y,
                bounds,
            });
            pen += i64::from(pos.x_advance);
        }
        ensure!(
            text.is_empty() || !glyphs.is_empty(),
            "empty shaping output"
        );
        let run = ShapedRun {
            text: text.into(),
            face,
            small: false,
            small_caps,
            size,
            advance: round_div(pen * size, 1000),
            glyphs,
            link,
        };
        let mut cache = self.cache.borrow_mut();
        if cache.len() >= 4096 {
            cache.clear();
        }
        cache.insert(key, run.clone());
        Ok(run)
    }
    pub fn runs(&self, spans: &[Span], size: i64, mut x: i64, y: i64) -> Result<Vec<Run>> {
        let mut out = vec![];
        for span in spans.iter().filter(|s| !s.text.is_empty()) {
            let actual_size = if span.small { pt(8) } else { size };
            let mut shape = self.shape_with_caps(
                &span.text,
                span.face,
                actual_size,
                span.link.clone(),
                span.small_caps,
            )?;
            shape.small = span.small;
            out.push(Run { x, y, shape });
            x += out.last().unwrap().shape.advance;
        }
        Ok(out)
    }
}
pub fn floor_div(n: i64, d: i64) -> i64 {
    n.div_euclid(d)
}
pub fn ceil_div(n: i64, d: i64) -> i64 {
    -(-n).div_euclid(d)
}
pub fn round_div(n: i64, d: i64) -> i64 {
    (n + d / 2).div_euclid(d)
}
pub fn run_bounds(run: &Run) -> impl Iterator<Item = Rect> + '_ {
    run.shape.glyphs.iter().filter_map(|g| {
        g.bounds.map(|b| Rect {
            left: run.x + g.x + b.left,
            top: run.y + g.y + b.top,
            right: run.x + g.x + b.right,
            bottom: run.y + g.y + b.bottom,
        })
    })
}
pub fn width(runs: &[Run]) -> i64 {
    runs.iter().map(|r| r.shape.advance).sum()
}
pub fn fits(runs: &[Run], left: i64, right: i64) -> bool {
    runs.iter().all(|r| {
        r.x >= left
            && r.x + r.shape.advance <= right
            && run_bounds(r).all(|b| b.left >= left && b.right <= right)
    })
}
