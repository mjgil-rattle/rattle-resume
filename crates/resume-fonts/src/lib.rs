//! Pinned static Libertine faces and final-fragment shaping.
use anyhow::{ensure, Context, Result};
use resume_model::*;
use std::{cell::RefCell, collections::HashMap};

type ShapeKey = (String, usize, i64, Option<String>, bool);
type PlanKey = (
    usize,
    bool,
    harfrust::Direction,
    Option<harfrust::Script>,
    Option<Vec<u8>>,
);
type BoxCache = RefCell<Vec<Option<Option<ttf_parser::Rect>>>>;

const REGULAR: &[u8] = include_bytes!("../../../assets/fonts/regular.otf");
const BOLD: &[u8] = include_bytes!("../../../assets/fonts/bold.otf");
const ITALIC: &[u8] = include_bytes!("../../../assets/fonts/italic.otf");

pub use ttf_parser::{Face as ParsedFace, GlyphId};

struct LoadedFace {
    hash: String,
    font: harfrust::Font,
    glyph_count: usize,
}

fn load_face(data: &'static [u8], hash: &'static str) -> Result<LoadedFace> {
    let face = ttf_parser::Face::parse(data, 0)?;
    ensure!(
        face.units_per_em() == 1000 && !face.is_variable(),
        "initial PDF contract requires static 1000-UPEM fonts"
    );
    let glyph_count = face.number_of_glyphs() as usize;
    let font = harfrust::Font::new(data, 0).context("load shaped font")?;
    Ok(LoadedFace {
        hash: hash.to_owned(),
        font,
        glyph_count,
    })
}

pub struct FontBook {
    bytes: [&'static [u8]; 3],
    hashes: [String; 3],
    fonts: [harfrust::Font; 3],
    plans: RefCell<HashMap<PlanKey, harfrust::ShapePlan>>,
    cache: RefCell<HashMap<ShapeKey, ShapedRun>>,
    box_cache: [BoxCache; 3],
}
impl FontBook {
    pub fn bundled() -> Result<Self> {
        let regular = load_face(REGULAR, env!("RATTLE_FONT_SHA256_REGULAR"))?;
        let bold = load_face(BOLD, env!("RATTLE_FONT_SHA256_BOLD"))?;
        let italic = load_face(ITALIC, env!("RATTLE_FONT_SHA256_ITALIC"))?;
        let glyph_counts = [regular.glyph_count, bold.glyph_count, italic.glyph_count];
        let box_cache = std::array::from_fn(|i| RefCell::new(vec![None; glyph_counts[i]]));
        Ok(Self {
            bytes: [REGULAR, BOLD, ITALIC],
            hashes: [regular.hash, bold.hash, italic.hash],
            fonts: [regular.font, bold.font, italic.font],
            plans: RefCell::new(HashMap::new()),
            cache: RefCell::new(HashMap::new()),
            box_cache,
        })
    }
    pub fn parsed(&self, face: Face) -> Result<ParsedFace<'_>> {
        Ok(ttf_parser::Face::parse(self.data(face), 0)?)
    }
    pub fn data(&self, face: Face) -> &'static [u8] {
        self.bytes[face.index()]
    }
    pub fn hash(&self, face: Face) -> &str {
        &self.hashes[face.index()]
    }
    pub fn hashes(&self) -> Vec<String> {
        self.hashes.to_vec()
    }
    fn prepare_glyph_boxes<I>(&self, face: Face, ids: I) -> Result<()>
    where
        I: IntoIterator<Item = u16>,
        I::IntoIter: Clone,
    {
        let index = face.index();
        let mut cache = self.box_cache[index].borrow_mut();
        let mut missing = false;
        let ids = ids.into_iter();
        for id in ids.clone() {
            let slot = id as usize;
            if slot >= cache.len() {
                cache.resize(slot + 1, None);
            }
            if cache[slot].is_none() {
                missing = true;
            }
        }
        if !missing {
            return Ok(());
        }
        let parsed = ttf_parser::Face::parse(self.data(face), 0)?;
        for id in ids {
            let slot = id as usize;
            if cache[slot].is_none() {
                cache[slot] = Some(parsed.glyph_bounding_box(GlyphId(id)));
            }
        }
        Ok(())
    }
    /// Raw font-unit glyph bounding boxes, cached per face across layouts and RR1 encoding.
    pub fn glyph_boxes(&self, face: Face, ids: &[u16]) -> Result<Vec<Option<ttf_parser::Rect>>> {
        self.prepare_glyph_boxes(face, ids.iter().copied())?;
        let cache = self.box_cache[face.index()].borrow();
        Ok(ids
            .iter()
            .map(|&id| cache.get(id as usize).copied().flatten().flatten())
            .collect())
    }
    /// Prepare glyph boxes, then return one cached bounding box without hashing.
    pub fn prepare_glyph_boxes_iter<I>(&self, face: Face, ids: I) -> Result<()>
    where
        I: IntoIterator<Item = u16>,
        I::IntoIter: Clone,
    {
        self.prepare_glyph_boxes(face, ids)
    }
    pub fn glyph_box(&self, face: Face, id: u16) -> Option<ttf_parser::Rect> {
        self.box_cache[face.index()]
            .borrow()
            .get(id as usize)
            .copied()
            .flatten()
            .flatten()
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
        let face_index = face.index();
        let shaping_font = &self.fonts[face_index];
        let font = harfrust::ShaperFont::new(shaping_font);
        let mut ascii_alpha = false;
        let mut all_ascii = true;
        for c in text.chars() {
            ensure!(
                font.nominal_glyph(c as u32).is_some(),
                "missing glyph U+{:04X}",
                c as u32
            );
            if c.is_ascii() {
                if c.is_ascii_alphabetic() {
                    ascii_alpha = true;
                }
            } else {
                all_ascii = false;
            }
        }
        let mut buffer = harfrust::Buffer::new();
        buffer.push_str(text);
        if all_ascii {
            buffer.set_direction(harfrust::Direction::LeftToRight);
            if ascii_alpha {
                buffer.set_script(Some(harfrust::Script::LATIN));
            }
        } else {
            buffer.guess_segment_properties();
        }
        let caps_feature = [harfrust::Feature::new(harfrust::Tag::new(b"smcp"), 1, ..)];
        let features = if small_caps { &caps_feature[..] } else { &[] };
        let direction = buffer.direction();
        let script = buffer.script();
        let language = buffer.language().cloned();
        let language_key = language.as_ref().map(|l| l.as_bytes().to_vec());
        let plan_key = (face_index, small_caps, direction, script, language_key);
        let mut plans = self.plans.borrow_mut();
        let plan = plans.entry(plan_key).or_insert_with(|| {
            harfrust::ShapePlan::new(shaping_font, direction, script, language.as_ref(), features)
        });
        harfrust::shape(
            &font,
            &mut buffer,
            harfrust::ShapeOptions::default()
                .plan(Some(&*plan))
                .features(features),
        )
        .context("shaping failed")?;
        drop(plans);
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
    /// Shape the byte range `start..end` of concatenated spans without allocating
    /// sliced span copies for every candidate line break.
    pub fn runs_range(
        &self,
        spans: &[Span],
        start: usize,
        end: usize,
        size: i64,
        mut x: i64,
        y: i64,
    ) -> Result<Vec<Run>> {
        let mut out = vec![];
        let mut offset = 0;
        for span in spans {
            let span_len = span.text.len();
            let lo = start.max(offset);
            let hi = end.min(offset + span_len);
            if lo < hi {
                let slice = &span.text[lo - offset..hi - offset];
                if !slice.is_empty() {
                    let actual_size = if span.small { pt(8) } else { size };
                    let mut shape = self.shape_with_caps(
                        slice,
                        span.face,
                        actual_size,
                        span.link.clone(),
                        span.small_caps,
                    )?;
                    shape.small = span.small;
                    out.push(Run { x, y, shape });
                    x += out.last().unwrap().shape.advance;
                }
            }
            offset += span_len;
            if offset >= end {
                break;
            }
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
