//! Versioned semantic input and immutable layout data. All geometry is 1/4096 PDF pt.
mod layout;
use anyhow::{bail, ensure, Result};
pub use layout::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::collections::BTreeSet;

pub const GRID: i64 = 4096;
/// Current schema: v1 flat document, v2 adds the `layout` region tree.
pub const SCHEMA: u32 = 2;
/// Oldest accepted schema.
pub const SCHEMA_MIN: u32 = 1;
pub const fn pt(n: i64) -> i64 {
    n * GRID
}
pub fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
pub fn canonical<T: Serialize>(value: &T) -> Result<Vec<u8>> {
    Ok(serde_json::to_vec(value)?)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Face {
    #[default]
    Regular,
    Bold,
    Italic,
}
impl Face {
    pub fn index(self) -> usize {
        match self {
            Self::Regular => 0,
            Self::Bold => 1,
            Self::Italic => 2,
        }
    }
}

/// The character policy applied to all document text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Charset {
    /// Latin policy: printable ASCII, Latin-1/Latin Extended, combining marks
    /// and the four typographic punctuation characters (the default).
    #[default]
    Latin,
    /// Any Unicode scalar value except control characters and non-ASCII
    /// whitespace; use with a user-supplied font that covers the text.
    Any,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Span {
    pub text: String,
    #[serde(default)]
    pub face: Face,
    #[serde(default)]
    pub link: Option<String>,
    #[serde(default)]
    pub small: bool,
    #[serde(default)]
    pub small_caps: bool,
}
impl Span {
    pub fn plain(text: &str) -> Self {
        Self {
            text: text.into(),
            face: Face::Regular,
            link: None,
            small: false,
            small_caps: false,
        }
    }
    pub fn italic(text: &str) -> Self {
        Self {
            face: Face::Italic,
            ..Self::plain(text)
        }
    }
}
pub fn text(spans: &[Span]) -> String {
    spans.iter().map(|s| s.text.as_str()).collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Section,
    Row,
    Compact,
    Paragraph,
    Bullet,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Block {
    pub id: String,
    pub kind: Kind,
    pub spans: Vec<Span>,
    #[serde(default)]
    pub right: Vec<Span>,
    #[serde(default)]
    pub label: Vec<Span>,
    #[serde(default)]
    pub required_breaks: Vec<usize>,
    pub max_lines: usize,
    #[serde(default)]
    pub min_lines: usize,
    #[serde(default)]
    pub keep_next: bool,
    #[serde(default)]
    pub page_group: Option<String>,
    #[serde(default)]
    pub paragraph_before: bool,
    #[serde(default)]
    pub space_after: i64,
}
impl Block {
    pub fn bullet(id: &str, spans: Vec<Span>, max_lines: usize) -> Self {
        Self {
            id: id.into(),
            kind: Kind::Bullet,
            spans,
            right: vec![],
            label: vec![],
            required_breaks: vec![],
            max_lines,
            min_lines: 1,
            keep_next: false,
            page_group: None,
            paragraph_before: false,
            space_after: 0,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HeaderCell {
    pub lines: Vec<Vec<Span>>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Document {
    pub schema: u32,
    #[serde(default)]
    pub source_digest: Option<String>,
    #[serde(default)]
    pub profile: Option<Profile>,
    #[serde(default)]
    pub header: Vec<HeaderCell>,
    pub blocks: Vec<Block>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<LayoutNode>,
    /// Region decorations (fills, rules, images) attached to named regions.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub decorations: Vec<RegionDecoration>,
}
impl Document {
    pub fn single(block: Block) -> Self {
        Self {
            schema: SCHEMA,
            source_digest: None,
            profile: None,
            header: vec![],
            blocks: vec![block],
            layout: None,
            decorations: vec![],
        }
    }
    pub fn validate(&self) -> Result<()> {
        ensure!(
            (SCHEMA_MIN..=SCHEMA).contains(&self.schema),
            "unsupported document schema"
        );
        ensure!(
            self.layout.is_none() || self.schema >= 2,
            "document schema 2 is required for a layout tree"
        );
        ensure!(
            !self.blocks.is_empty() && self.blocks.len() <= 192,
            "document needs 1..192 blocks"
        );
        ensure!(
            self.header.is_empty() || self.header.len() == 3,
            "header requires three regions"
        );
        let charset = self
            .profile
            .as_ref()
            .map(|p| p.charset)
            .unwrap_or_default();
        let mut ids = BTreeSet::new();
        let mut groups = BTreeSet::new();
        let mut previous_group = None;
        for b in &self.blocks {
            if let Some(group) = b.page_group.as_deref() {
                ensure!(
                    !group.is_empty()
                        && group.len() <= 128
                        && group.as_bytes()[0].is_ascii_alphanumeric()
                        && group
                            .bytes()
                            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-'),
                    "{}: invalid page group",
                    b.id
                );
                if previous_group != Some(group) {
                    ensure!(
                        groups.insert(group),
                        "page group {group} must be contiguous"
                    );
                }
            }
            previous_group = b.page_group.as_deref();
            ensure!(
                (0..=pt(144)).contains(&b.space_after),
                "{}: invalid after spacing",
                b.id
            );
            ensure!(
                !b.id.is_empty() && ids.insert(&b.id),
                "empty/duplicate block id: {}",
                b.id
            );
            ensure!(
                b.max_lines > 0 && b.max_lines <= 8 && b.min_lines <= b.max_lines,
                "{}: invalid line limits",
                b.id
            );
            ensure!(
                b.kind != Kind::Section || b.keep_next,
                "{}: section heading must keep following content",
                b.id
            );
            ensure!(
                b.kind != Kind::Bullet || b.max_lines <= 2,
                "{}: initial bullets allow at most two lines",
                b.id
            );
            ensure!(
                b.kind == Kind::Bullet || b.label.is_empty(),
                "{}: labels require bullets",
                b.id
            );
            ensure!(
                b.kind == Kind::Row || b.right.is_empty(),
                "{}: right field requires a row",
                b.id
            );
            ensure!(
                b.kind != Kind::Row || !b.right.is_empty(),
                "{}: empty right field",
                b.id
            );
            let body = text(&b.spans);
            ensure!(!body.trim().is_empty(), "{}: empty content", b.id);
            for spans in [&b.spans, &b.right, &b.label] {
                validate_spans(spans, charset)?;
            }
            ensure!(
                body.len() <= 16000
                    && !body.starts_with(' ')
                    && !body.ends_with(' ')
                    && !body.contains("  "),
                "{}: body must use normalized spaces",
                b.id
            );
            let mut last = None;
            for &at in &b.required_breaks {
                ensure!(
                    at > 0
                        && at + 1 < body.len()
                        && body.as_bytes()[at] == b' '
                        && body.is_char_boundary(at),
                    "{}: required break must identify an interior separating space",
                    b.id
                );
                ensure!(
                    last.is_none_or(|n| n < at),
                    "{}: breaks must be sorted/unique",
                    b.id
                );
                last = Some(at);
            }
        }
        ensure!(
            !self.blocks.last().unwrap().keep_next,
            "last block cannot keep next"
        );
        let mut region_names = BTreeSet::new();
        if let Some(layout) = &self.layout {
            let names = validate_layout(layout, self)?;
            region_names.extend(names);
        }
        ensure!(
            self.decorations.is_empty() || self.schema >= 2,
            "document schema 2 is required for decorations"
        );
        ensure!(
            self.decorations.len() <= 32,
            "document has more than 32 decorations"
        );
        for d in &self.decorations {
            d.validate(&region_names)?;
        }
        for c in &self.header {
            ensure!(
                !c.lines.is_empty() && c.lines.len() <= 3,
                "header has 1..3 lines"
            );
            for l in &c.lines {
                validate_spans(l, charset)?;
                ensure!(!text(l).is_empty(), "empty header line");
            }
        }
        Ok(())
    }
}
/// `true` when `c` is in the Latin character policy.
pub fn latin_character(c: char) -> bool {
    (' '..='~').contains(&c)
        || ('\u{00a0}'..='\u{024f}').contains(&c)
        || ('\u{0300}'..='\u{036f}').contains(&c)
        || "–—‘’“”".contains(c)
}

/// `true` when `c` is in the `charset` policy.
pub fn allowed_character(c: char, charset: Charset) -> bool {
    match charset {
        Charset::Latin => latin_character(c),
        // Any scalar value except C0/C1 controls and non-ASCII whitespace.
        Charset::Any => !c.is_control() && !(c.is_whitespace() && c != ' '),
    }
}

fn validate_spans(spans: &[Span], charset: Charset) -> Result<()> {
    for s in spans {
        for c in s.text.chars() {
            if !allowed_character(c, charset) {
                bail!("unsupported character U+{:04X}", c as u32);
            }
            ensure!(c != '\u{00ad}', "invisible soft hyphen is unsupported");
            ensure!(
                !c.is_whitespace() || c == ' ',
                "only ordinary spaces are supported"
            );
        }
        if let Some(url) = &s.link {
            ensure!(
                (url.starts_with("https://")
                    || url.starts_with("http://")
                    || url.starts_with("mailto:"))
                    && !url.chars().any(char::is_control),
                "unsupported link target"
            );
        }
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Profile {
    pub schema: u32,
    /// Character policy for document text (`latin` default, `any` for
    /// user-supplied Unicode/CJK fonts).
    pub charset: Charset,
    pub width: i64,
    pub height: i64,
    pub margin: i64,
    pub body_size: i64,
    pub heading_size: i64,
    pub leading: i64,
    pub block_gap: i64,
    pub section_gap: i64,
    pub row_gap: i64,
    pub header_height: i64,
    pub header_leading: i64,
    pub repeat_header: bool,
    pub indent: i64,
    pub marker_width: i64,
    pub marker_gap: i64,
    pub label_gap: i64,
    pub max_pages: usize,
    pub vertical_margin: Option<i64>,
    pub line_ascent: Option<i64>,
    pub line_descent: Option<i64>,
    pub header_baseline: Option<i64>,
    pub paragraph_gap: i64,
    pub section_tail: i64,
    pub left_inset: i64,
    pub right_inset: i64,
    pub rule_offset: i64,
    pub rule_thickness: i64,
    pub header_rule: Option<i64>,
    pub header_rule_thickness: i64,
}
impl Default for Profile {
    fn default() -> Self {
        Self {
            schema: SCHEMA,
            charset: Charset::Latin,
            width: pt(612),
            height: pt(792),
            margin: pt(36),
            body_size: pt(10),
            heading_size: pt(12),
            leading: pt(12),
            // Each block already reserves line/descender space. Extra paragraph
            // gaps between every résumé row would push the fixture onto page two.
            block_gap: 0,
            section_gap: pt(6),
            row_gap: pt(8),
            header_height: pt(48),
            header_leading: pt(14),
            repeat_header: true,
            indent: pt(8),
            marker_width: pt(4),
            marker_gap: pt(5),
            label_gap: 0,
            max_pages: 1,
            vertical_margin: None,
            line_ascent: None,
            line_descent: None,
            header_baseline: None,
            paragraph_gap: 0,
            section_tail: pt(5),
            left_inset: 0,
            right_inset: 0,
            rule_offset: pt(3),
            rule_thickness: GRID / 2,
            header_rule: None,
            header_rule_thickness: GRID / 2,
        }
    }
}
impl Profile {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            (SCHEMA_MIN..=SCHEMA).contains(&self.schema) && (1..=20).contains(&self.max_pages),
            "invalid profile schema/page budget"
        );
        ensure!(
            self.width >= pt(144)
                && self.width <= pt(1440)
                && self.height >= pt(144)
                && self.height <= pt(1440),
            "page dimensions out of range"
        );
        ensure!(
            self.margin >= pt(36)
                && self.margin * 2 < self.width
                && self.vmargin() * 2 + self.header_height < self.height,
            "invalid margins/header (margins must be at least 36 pt / 0.5 in)"
        );
        ensure!(
            self.body_size >= pt(10)
                && self.body_size <= pt(24)
                && self.heading_size >= self.body_size
                && self.heading_size <= pt(36),
            "font sizes outside readable limits"
        );
        ensure!(
            self.leading >= self.body_size && self.leading <= pt(48),
            "invalid leading"
        );
        for n in [
            self.block_gap,
            self.paragraph_gap,
            self.section_tail,
            self.left_inset,
            self.right_inset,
            self.rule_offset,
            self.rule_thickness,
            self.header_rule_thickness,
            self.section_gap,
            self.row_gap,
            self.header_height,
            self.indent,
            self.marker_width,
            self.marker_gap,
            self.label_gap,
        ] {
            ensure!((0..=pt(144)).contains(&n), "spacing outside bounds");
        }
        ensure!(
            (GRID..=pt(8)).contains(&self.marker_width),
            "marker width must be 1..8 pt"
        );
        ensure!(
            self.header_leading >= self.body_size && self.header_leading <= pt(48),
            "invalid header leading"
        );
        ensure!(
            (pt(36)..=pt(144)).contains(&self.vmargin()),
            "invalid vertical margin (must be 36..144 pt)"
        );
        ensure!(self.edge_left() < self.edge_right(), "invalid edge insets");
        for n in [
            self.line_ascent,
            self.line_descent,
            self.header_baseline,
            self.header_rule,
        ]
        .into_iter()
        .flatten()
        {
            ensure!(
                (0..=pt(144)).contains(&n),
                "line/header spacing outside bounds"
            );
        }
        Ok(())
    }
    pub fn edge_left(&self) -> i64 {
        self.margin + self.left_inset
    }
    pub fn edge_right(&self) -> i64 {
        self.width - self.margin - self.right_inset
    }
    pub fn vmargin(&self) -> i64 {
        self.vertical_margin.unwrap_or(self.margin)
    }
    pub fn ascent(&self, size: i64) -> i64 {
        self.line_ascent.unwrap_or(size)
    }
    pub fn descent(&self, size: i64) -> i64 {
        self.line_descent
            .unwrap_or((self.leading - size).max(pt(3)))
    }
    pub fn header_y(&self) -> i64 {
        self.header_baseline.unwrap_or(self.vmargin() + pt(16))
    }
    pub fn body_top(&self, header: bool, page: usize) -> i64 {
        self.vmargin()
            + if header && (page == 0 || self.repeat_header) {
                self.header_height
            } else {
                0
            }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rect {
    pub left: i64,
    pub top: i64,
    pub right: i64,
    pub bottom: i64,
}
impl Rect {
    pub fn contains(&self, b: Self) -> bool {
        self.left <= b.left && self.top <= b.top && b.right <= self.right && b.bottom <= self.bottom
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Glyph {
    pub id: u16,
    pub start: usize,
    pub end: usize,
    pub x: i64,
    pub y: i64,
    pub bounds: Option<Rect>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShapedRun {
    pub text: String,
    pub face: Face,
    #[serde(default)]
    pub small: bool,
    #[serde(default)]
    pub small_caps: bool,
    pub size: i64,
    pub advance: i64,
    pub glyphs: Vec<Glyph>,
    pub link: Option<String>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Run {
    pub x: i64,
    pub y: i64,
    pub shape: ShapedRun,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Line {
    pub start: usize,
    pub end: usize,
    pub origin_x: i64,
    pub baseline: i64,
    pub runs: Vec<Run>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Decoration {
    pub rect: Rect,
    pub circle: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<Fill>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule: Option<Rule>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<ImageRef>,
}
/// A solid fill colour (`#rrggbb`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fill {
    pub color: String,
}
/// A horizontal rule of `thickness` grid units.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub thickness: i64,
}
/// An image asset with its SHA-256 digest.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImageRef {
    pub asset: String,
    pub sha256: String,
}
/// A decoration attached to a named region of the layout tree.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum RegionDecoration {
    Fill {
        region: String,
        color: String,
    },
    Rule {
        region: String,
        thickness: i64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        y: Option<i64>,
    },
    Image {
        region: String,
        asset: String,
        sha256: String,
    },
}
impl RegionDecoration {
    pub fn region(&self) -> &str {
        match self {
            RegionDecoration::Fill { region, .. }
            | RegionDecoration::Rule { region, .. }
            | RegionDecoration::Image { region, .. } => region,
        }
    }
    fn validate(&self, names: &BTreeSet<String>) -> Result<()> {
        let region = self.region();
        ensure!(
            names.contains(region),
            "decoration references unknown region: {region}"
        );
        match self {
            RegionDecoration::Fill { color, .. } => validate_color(color),
            RegionDecoration::Rule { thickness, y, .. } => {
                ensure!(
                    (1..=pt(8)).contains(thickness),
                    "rule thickness outside 1..8 pt"
                );
                ensure!(
                    y.is_none_or(|v| (0..=pt(1440)).contains(&v)),
                    "rule y outside the page"
                );
                Ok(())
            }
            RegionDecoration::Image { asset, sha256, .. } => {
                ensure!(
                    !asset.is_empty()
                        && asset.len() <= 128
                        && asset.bytes().all(|c| c.is_ascii_alphanumeric()
                            || c == b'.'
                            || c == b'-'
                            || c == b'_')
                        && !asset.contains(".."),
                    "invalid image asset name"
                );
                ensure!(
                    sha256.len() == 64
                        && sha256
                            .bytes()
                            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()),
                    "image sha256 must be 64 lowercase hex digits"
                );
                Ok(())
            }
        }
    }
}
/// Depth-first left-to-right block ids of a layout tree's leaves.
pub fn leaf_order(layout: LayoutNode) -> Vec<String> {
    let mut out = vec![];
    fn visit(node: LayoutNode, out: &mut Vec<String>) {
        if node.kind == NodeKind::Blocks {
            out.extend(node.ids);
        }
        for child in node.children {
            visit(child, out);
        }
    }
    visit(layout, &mut out);
    out
}

/// A reviewed theme preset: profile + layout tree + decorations as data.
///
/// `rattle-resume export --theme <name> --input DOC` applies a preset to a
/// document (the input's blocks and header stay; the preset supplies the
/// profile, the layout tree and the decorations).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Theme {
    pub name: String,
    pub profile: Profile,
    pub layout: LayoutNode,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub decorations: Vec<RegionDecoration>,
}

impl Theme {
    /// Apply the preset to a document: schema 2, the preset's profile, layout
    /// and decorations; blocks and header are kept.
    pub fn apply(&self, doc: &Document) -> Document {
        let mut merged = doc.clone();
        merged.schema = SCHEMA;
        merged.profile = Some(self.profile.clone());
        merged.layout = Some(self.layout.clone());
        merged.decorations = self.decorations.clone();
        // `validate_layout` requires the blocks to be listed in declared
        // document order (the layout's depth-first left-to-right leaf order),
        // so reorder the flat block list to the layout's leaf order.
        let order = leaf_order(self.layout.clone());
        if order.len() == merged.blocks.len() {
            let mut by_id: BTreeMap<String, Block> = merged
                .blocks
                .iter()
                .map(|b| (b.id.clone(), b.clone()))
                .collect();
            if order.iter().all(|id| by_id.contains_key(id)) {
                merged.blocks = order
                    .into_iter()
                    .filter_map(|id| by_id.remove(&id))
                    .collect();
            }
        }
        merged
    }
    /// Validate the preset against the document it will be applied to.
    pub fn validate(&self, doc: &Document) -> Result<()> {
        ensure!(!self.name.is_empty(), "theme name is empty");
        self.profile.validate()?;
        let merged = self.apply(doc);
        merged.validate()
    }
}

/// `#rrggbb` lower-case hex colour.
pub fn validate_color(color: &str) -> Result<()> {
    ensure!(
        color.len() == 7
            && color.starts_with('#')
            && color[1..]
                .bytes()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()),
        "colour must be #rrggbb lower-case hex: {color}"
    );
    Ok(())
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlannedBlock {
    pub id: String,
    pub page: usize,
    pub region: Rect,
    pub lines: Vec<Line>,
    pub prefix: Vec<Run>,
    pub right: Vec<Run>,
    pub markers: Vec<Decoration>,
    pub rules: Vec<Decoration>,
    /// Pages after `page` where an identical copy of this block is drawn
    /// (a `synchronized` column repeats on every following page).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub repeat_pages: Vec<usize>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HeaderLine {
    pub page: usize,
    pub cell: usize,
    pub line: usize,
    pub region: Rect,
    pub runs: Vec<Run>,
    #[serde(default)]
    pub rules: Vec<Decoration>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub schema: u32,
    pub revision: String,
    pub fonts: Vec<String>,
    pub pages: usize,
    pub blocks: Vec<PlannedBlock>,
    pub header: Vec<HeaderLine>,
    /// Region decorations resolved to page coordinates.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub decorations: Vec<PageDecoration>,
}
/// A resolved decoration with the pages it is drawn on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PageDecoration {
    pub pages: Vec<usize>,
    pub decoration: Decoration,
}
pub fn revision(doc: &Document, p: &Profile, fonts: &[String]) -> Result<String> {
    Ok(digest(&canonical(&(doc, p, fonts))?))
}
