//! In-process PDF text extraction with Poppler `pdftotext -raw`-style geometric
//! word-gap detection.
//!
//! `pdftotext -raw` emits words in content-stream order and decides whether to
//! place whitespace between consecutive words from their geometry: a space when
//! the gap on the same baseline exceeds 0.15 em, a line break when the baseline
//! changes by more than 0.5 em, and no separator when adjacent spans touch.
//! This module reproduces that model for the Identity-H CID fonts emitted by
//! this repository, including ToUnicode `bfchar`/`bfrange` maps, multi-codepoint
//! ligature mappings, marked-content `ActualText` overrides, text matrices,
//! `TJ` adjustments, and the full text state.

use anyhow::{ensure, Context, Result};
use lopdf::content::{Content, Operation};
use lopdf::{Dictionary, Document, Object};
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

type Mat = [f64; 6];

/// True when `(a, b, c)` describes something other than the Identity-H shape
/// expected by this extractor.
#[inline]
fn mat_mul(m1: Mat, m2: Mat) -> Mat {
    // Apply m1 then m2. PDF matrix [a b c d e f]:
    // x' = a x + c y + e, y' = b x + d y + f.
    let (a1, b1, c1, d1, e1, f1) = (m1[0], m1[1], m1[2], m1[3], m1[4], m1[5]);
    let (a2, b2, c2, d2, e2, f2) = (m2[0], m2[1], m2[2], m2[3], m2[4], m2[5]);
    [
        a2 * a1 + c2 * b1,
        b2 * a1 + d2 * b1,
        a2 * c1 + c2 * d1,
        b2 * c1 + d2 * d1,
        a2 * e1 + c2 * f1 + e2,
        b2 * e1 + d2 * f1 + f2,
    ]
}

#[inline]
fn mat_apply(m: Mat, x: f64, y: f64) -> (f64, f64) {
    (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5])
}

#[inline]
fn mat_translate(tx: f64, ty: f64) -> Mat {
    [1.0, 0.0, 0.0, 1.0, tx, ty]
}

const IDENT: Mat = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

fn number(object: &Object) -> Option<f64> {
    match object {
        Object::Integer(i) => Some(*i as f64),
        Object::Real(f) => Some(*f),
        _ => None,
    }
}

/// Poppler's `UnicodeIsWhitespace` table (`poppler/UTF.cc`).
fn is_unicode_whitespace(u: u32) -> bool {
    matches!(
        u,
        0x0009 | 0x000A | 0x000B | 0x000C | 0x000D | 0x0020 | 0x0085 | 0x00A0 | 0x2000
            ..=0x200A | 0x2028 | 0x2029 | 0x202F | 0x205F | 0x3000
    )
}

fn decode_utf16_be(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|c| u16::from_be_bytes([c[0], c[1]]))
        .collect();
    char::decode_utf16(units)
        .map(|r| r.unwrap_or('\u{FFFD}'))
        .collect()
}

fn decode_utf16_le(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    char::decode_utf16(units)
        .map(|r| r.unwrap_or('\u{FFFD}'))
        .collect()
}

/// Decode a PDF text string (`TextStringToUCS4` semantics): UTF-16BE/LE with a
/// byte-order mark, otherwise PDFDocEncoding (approximated as Latin-1 for the
/// printable range used by these documents).
fn decode_pdf_text_string(bytes: &[u8]) -> Vec<char> {
    if bytes.starts_with(&[0xFE, 0xFF]) {
        decode_utf16_be(&bytes[2..]).chars().collect()
    } else if bytes.starts_with(&[0xFF, 0xFE]) {
        decode_utf16_le(&bytes[2..]).chars().collect()
    } else {
        bytes.iter().map(|&b| char::from(b)).collect()
    }
}

#[inline]
fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

#[derive(Debug, Clone)]
struct CMap {
    code_len: usize,
    map: HashMap<Vec<u8>, String>,
}

impl CMap {
    fn parse(data: &[u8]) -> Result<Self> {
        let mut code_len = 2usize;
        let mut code_len_set = false;
        let mut map = HashMap::new();
        let mut pos = 0usize;
        let mut tokens: Vec<String> = Vec::new();
        let mut in_bfchar = false;
        let mut in_bfrange = false;
        let mut in_codespace = false;
        while pos < data.len() {
            let b = data[pos];
            if b.is_ascii_whitespace() {
                pos += 1;
                continue;
            }
            if b == b'%' {
                while pos < data.len() && data[pos] != b'\n' {
                    pos += 1;
                }
                continue;
            }
            if b == b'<' {
                if pos + 1 < data.len() && data[pos + 1] == b'<' {
                    pos += 2;
                    continue;
                }
                pos += 1;
                let start = pos;
                while pos < data.len() && data[pos] != b'>' {
                    pos += 1;
                }
                let hex = &data[start..pos];
                if pos < data.len() {
                    pos += 1;
                }
                let mut bytes = Vec::with_capacity(hex.len() / 2);
                let mut hi: Option<u8> = None;
                for &c in hex {
                    if let Some(v) = hex_val(c) {
                        if let Some(h) = hi.take() {
                            bytes.push((h << 4) | v);
                        } else {
                            hi = Some(v);
                        }
                    }
                }
                if let Some(h) = hi {
                    bytes.push(h << 4);
                }
                tokens.push(format!(
                    "H{}",
                    bytes.iter().map(|b| format!("{b:02x}")).collect::<String>()
                ));
                continue;
            }
            if b == b'>' && pos + 1 < data.len() && data[pos + 1] == b'>' {
                pos += 2;
                continue;
            }
            if b == b'[' {
                tokens.push("[".into());
                pos += 1;
                continue;
            }
            if b == b']' {
                tokens.push("]".into());
                pos += 1;
                continue;
            }
            if b.is_ascii_alphanumeric() || b == b'/' || b == b'-' || b == b'+' || b == b'.' {
                let start = pos;
                while pos < data.len() {
                    let c = data[pos];
                    if c.is_ascii_whitespace()
                        || c == b'<'
                        || c == b'>'
                        || c == b'['
                        || c == b']'
                        || c == b'%'
                    {
                        break;
                    }
                    pos += 1;
                }
                let word = String::from_utf8_lossy(&data[start..pos]).to_string();
                match word.as_str() {
                    "begincodespacerange" => in_codespace = true,
                    "endcodespacerange" => {
                        in_codespace = false;
                        let mut i = 0;
                        while i + 1 < tokens.len() {
                            if let (Some(a), Some(_b)) =
                                (parse_hex_token(&tokens[i]), parse_hex_token(&tokens[i + 1]))
                            {
                                if !code_len_set && !a.is_empty() {
                                    code_len = a.len();
                                    code_len_set = true;
                                }
                            }
                            i += 2;
                        }
                        tokens.clear();
                    }
                    "beginbfchar" => in_bfchar = true,
                    "endbfchar" => {
                        in_bfchar = false;
                        let mut i = 0;
                        while i + 1 < tokens.len() {
                            if let (Some(src), Some(dst)) =
                                (parse_hex_token(&tokens[i]), parse_hex_token(&tokens[i + 1]))
                            {
                                map.insert(src, decode_utf16_be(&dst));
                            }
                            i += 2;
                        }
                        tokens.clear();
                    }
                    "beginbfrange" => in_bfrange = true,
                    "endbfrange" => {
                        in_bfrange = false;
                        let mut i = 0;
                        while i < tokens.len() {
                            let lo = parse_hex_token(&tokens[i]);
                            i += 1;
                            let hi = if i < tokens.len() {
                                parse_hex_token(&tokens[i])
                            } else {
                                None
                            };
                            i += 1;
                            let (Some(lo), Some(hi)) = (lo, hi) else {
                                break;
                            };
                            if i < tokens.len() && tokens[i] == "[" {
                                i += 1;
                                let mut k = lo_int(&lo);
                                let hi_int = lo_int(&hi);
                                while i < tokens.len() && tokens[i] != "]" {
                                    if let Some(dst) = parse_hex_token(&tokens[i]) {
                                        if k <= hi_int {
                                            map.insert(int_key(k, lo.len()), decode_utf16_be(&dst));
                                        }
                                        k += 1;
                                    }
                                    i += 1;
                                }
                                if i < tokens.len() && tokens[i] == "]" {
                                    i += 1;
                                }
                            } else if i < tokens.len() {
                                if let Some(dst) = parse_hex_token(&tokens[i]) {
                                    let lo_i = lo_int(&lo);
                                    let hi_i = lo_int(&hi);
                                    for k in lo_i..=hi_i {
                                        let mut d = dst.clone();
                                        increment_be(&mut d, k - lo_i);
                                        map.insert(int_key(k, lo.len()), decode_utf16_be(&d));
                                    }
                                }
                                i += 1;
                            }
                        }
                        tokens.clear();
                    }
                    _ => {
                        if in_codespace || in_bfchar || in_bfrange {
                            tokens.push(word);
                        }
                    }
                }
                continue;
            }
            pos += 1;
        }
        ensure!(!map.is_empty(), "empty ToUnicode CMap");
        Ok(Self { code_len, map })
    }

    fn decode(&self, bytes: &[u8]) -> String {
        let mut out = String::new();
        let l = self.code_len;
        let mut i = 0;
        while i + l <= bytes.len() {
            match self.map.get(&bytes[i..i + l]) {
                Some(s) => out.push_str(s),
                None => out.push('\u{FFFD}'),
            }
            i += l;
        }
        out
    }
}

fn parse_hex_token(token: &str) -> Option<Vec<u8>> {
    let rest = token.strip_prefix('H')?;
    let bytes = rest.as_bytes();
    if bytes.len() % 2 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity(bytes.len() / 2);
    let mut i = 0;
    while i < bytes.len() {
        out.push((hex_val(bytes[i])? << 4) | hex_val(bytes[i + 1])?);
        i += 2;
    }
    Some(out)
}

fn lo_int(bytes: &[u8]) -> u32 {
    bytes.iter().fold(0u32, |acc, &x| (acc << 8) | u32::from(x))
}

fn int_key(value: u32, len: usize) -> Vec<u8> {
    let mut out = vec![0u8; len];
    for i in 0..len {
        out[len - 1 - i] = ((value >> (8 * i)) & 0xff) as u8;
    }
    out
}

fn increment_be(bytes: &mut [u8], delta: u32) {
    let mut value = u64::from(lo_int(bytes)) + u64::from(delta);
    for byte in bytes.iter_mut().rev() {
        *byte = (value & 0xff) as u8;
        value >>= 8;
    }
}

#[derive(Clone)]
struct Font {
    widths: HashMap<u16, f64>,
    default_width: f64,
    cmap: CMap,
}

impl Font {
    #[inline]
    fn width(&self, cid: u16) -> f64 {
        *self.widths.get(&cid).unwrap_or(&self.default_width)
    }
}

fn load_font(pdf: &Document, dict: &Dictionary) -> Result<Font> {
    let encoding = dict.get(b"Encoding").ok().and_then(|o| o.as_name().ok());
    let identity =
        encoding == Some(b"Identity-H".as_slice()) || encoding == Some(b"Identity-V".as_slice());
    ensure!(
        identity,
        "unsupported PDF font encoding {:?}",
        encoding.map(|e| String::from_utf8_lossy(e).into_owned())
    );
    let descendants = dict
        .get_deref(b"DescendantFonts", pdf)
        .context("read DescendantFonts")?;
    let array = descendants.as_array().context("DescendantFonts array")?;
    let first = array.first().context("empty DescendantFonts")?;
    let (_, object) = pdf.dereference(first)?;
    let descendant = object.as_dict().context("descendant font dictionary")?;
    let default_width = descendant
        .get(b"DW")
        .ok()
        .and_then(number)
        .unwrap_or(1000.0);
    let mut widths = HashMap::new();
    if let Ok(w) = descendant.get_deref(b"W", pdf) {
        let array = w.as_array().context("W array")?;
        let mut i = 0;
        while i < array.len() {
            let first_cid = number(&array[i]).context("W first CID")? as u16;
            i += 1;
            if i >= array.len() {
                break;
            }
            match &array[i] {
                Object::Array(individual) => {
                    for (offset, width) in individual.iter().enumerate() {
                        let cid = first_cid.wrapping_add(offset as u16);
                        widths.insert(cid, number(width).context("W width")?);
                    }
                    i += 1;
                }
                _ => {
                    let last_cid = number(&array[i]).context("W last CID")? as u16;
                    i += 1;
                    if i >= array.len() {
                        break;
                    }
                    let width = number(&array[i]).context("W width")?;
                    i += 1;
                    for cid in first_cid..=last_cid {
                        widths.insert(cid, width);
                    }
                }
            }
        }
    }
    let to_unicode = dict
        .get_deref(b"ToUnicode", pdf)
        .context("read ToUnicode")?;
    let stream = to_unicode.as_stream().context("ToUnicode stream")?;
    let data = stream
        .get_plain_content()
        .context("decode ToUnicode CMap")?;
    let cmap = CMap::parse(&data)?;
    Ok(Font {
        widths,
        default_width,
        cmap,
    })
}

struct Word {
    text: String,
    x_min: f64,
    x_max: f64,
    base: f64,
    font_size: f64,
    last_x_origin: f64,
}

struct ActualTextSpan {
    chars: Vec<char>,
    start_x: f64,
    start_y: f64,
    end_x: f64,
    end_y: f64,
    font_size: f64,
    has_glyph: bool,
}

#[derive(Clone)]
struct SavedState {
    ctm: Mat,
    font_name: Vec<u8>,
    font_size: f64,
    char_space: f64,
    word_space: f64,
    horiz_scale: f64,
    leading: f64,
    rise: f64,
}

struct PageExtractor<'a> {
    fonts: &'a BTreeMap<Vec<u8>, Rc<Font>>,
    words: Vec<Word>,
    cur: Option<Word>,
    last_char_overlap: bool,
    ctm: Mat,
    tm: Mat,
    tlm: Mat,
    font_name: Vec<u8>,
    font_size: f64,
    char_space: f64,
    word_space: f64,
    horiz_scale: f64,
    leading: f64,
    rise: f64,
    stack: Vec<SavedState>,
    actual_text: Option<ActualTextSpan>,
    mc_stack: Vec<bool>,
}

impl<'a> PageExtractor<'a> {
    fn new(fonts: &'a BTreeMap<Vec<u8>, Rc<Font>>) -> Self {
        Self {
            fonts,
            words: Vec::new(),
            cur: None,
            last_char_overlap: false,
            ctm: IDENT,
            tm: IDENT,
            tlm: IDENT,
            font_name: Vec::new(),
            font_size: 0.0,
            char_space: 0.0,
            word_space: 0.0,
            horiz_scale: 1.0,
            leading: 0.0,
            rise: 0.0,
            stack: Vec::new(),
            actual_text: None,
            mc_stack: Vec::new(),
        }
    }

    fn end_word(&mut self) {
        if let Some(word) = self.cur.take() {
            if !word.text.is_empty() {
                self.words.push(word);
            }
        }
    }

    fn add_unicode(&mut self, chars: &[char], x1: f64, y1: f64, w1: f64, font_size: f64) {
        if chars.is_empty() {
            return;
        }
        if chars.len() == 1 {
            let u = u32::from(chars[0]);
            if is_unicode_whitespace(u) {
                self.end_word();
                return;
            }
            if chars[0] == '\0' {
                return;
            }
        }
        if let Some(word) = &self.cur {
            let sp = x1 - word.x_max;
            let delta = x1 - word.last_x_origin;
            let overlap = delta.abs() < 0.1 * font_size && (y1 - word.base).abs() < 0.2 * font_size;
            let break_word = overlap
                || self.last_char_overlap
                || sp < -0.2 * font_size
                || sp > 0.1 * font_size
                || (y1 - word.base).abs() > 0.5
                || font_size != word.font_size;
            if break_word {
                self.end_word();
            }
            self.last_char_overlap = overlap;
        } else {
            self.last_char_overlap = false;
        }
        let last_origin = x1 + (chars.len() - 1) as f64 * (w1 / chars.len() as f64);
        if self.cur.is_none() {
            self.cur = Some(Word {
                text: String::new(),
                x_min: x1,
                x_max: x1 + w1,
                base: y1,
                font_size,
                last_x_origin: last_origin,
            });
        }
        let word = self.cur.as_mut().expect("word initialized");
        if word.text.is_empty() {
            word.x_min = x1;
            word.base = y1;
            word.font_size = font_size;
        } else {
            word.x_max = x1 + w1;
        }
        word.last_x_origin = last_origin;
        word.text.extend(chars);
    }

    fn draw_string(&mut self, bytes: &[u8]) {
        let Some(font) = self.fonts.get(&self.font_name).map(Rc::clone) else {
            return;
        };
        let code_len = font.cmap.code_len;
        let mut i = 0;
        while i + code_len <= bytes.len() {
            let code_bytes = &bytes[i..i + code_len];
            let cid = if code_len == 2 {
                u16::from_be_bytes([code_bytes[0], code_bytes[1]])
            } else {
                u16::from(code_bytes[0])
            };
            i += code_len;
            let decoded = font.cmap.decode(code_bytes);
            let chars: Vec<char> = decoded.chars().collect();
            let matrix = mat_mul(self.tm, self.ctm);
            let (x1, y1) = mat_apply(matrix, 0.0, self.rise);
            let width_units = font.width(cid);
            let dx_text = width_units / 1000.0 * self.font_size * self.horiz_scale;
            let w1 = dx_text * matrix[0];
            let x1f = self.tm[2] * self.font_size;
            let y1f = self.tm[3] * self.font_size;
            let x2 = self.ctm[0] * x1f + self.ctm[2] * y1f;
            let y2 = self.ctm[1] * x1f + self.ctm[3] * y1f;
            let effective_font_size = (x2 * x2 + y2 * y2).sqrt();
            if let Some(span) = self.actual_text.as_mut() {
                if !span.has_glyph {
                    span.start_x = x1;
                    span.start_y = y1;
                    span.has_glyph = true;
                }
                span.end_x = x1 + w1;
                span.end_y = y1;
                span.font_size = effective_font_size;
            } else if !chars.is_empty() {
                self.add_unicode(&chars, x1, y1, w1, effective_font_size);
            }
            let advance = (width_units / 1000.0 * self.font_size
                + self.char_space
                + if cid == 0x20 { self.word_space } else { 0.0 })
                * self.horiz_scale;
            self.tm = mat_mul(mat_translate(advance, 0.0), self.tm);
        }
    }

    fn handle(&mut self, operation: &Operation) {
        match operation.operator.as_str() {
            "BDC" | "BMC" => {
                let actual = if operation.operator == "BDC" {
                    match operation.operands.as_slice() {
                        [Object::Name(tag), Object::Dictionary(dict)] if tag == b"Span" => {
                            dict.get(b"ActualText").ok().and_then(|o| match o {
                                Object::String(bytes, _) => Some(decode_pdf_text_string(bytes)),
                                _ => None,
                            })
                        }
                        _ => None,
                    }
                } else {
                    None
                };
                if let Some(chars) = actual {
                    self.actual_text = Some(ActualTextSpan {
                        chars,
                        start_x: 0.0,
                        start_y: 0.0,
                        end_x: 0.0,
                        end_y: 0.0,
                        font_size: 0.0,
                        has_glyph: false,
                    });
                    self.mc_stack.push(true);
                } else {
                    self.mc_stack.push(false);
                }
            }
            "EMC" => {
                if self.mc_stack.pop() == Some(true) {
                    if let Some(span) = self.actual_text.take() {
                        if span.has_glyph && !span.chars.is_empty() {
                            let width = span.end_x - span.start_x;
                            self.add_unicode(
                                &span.chars,
                                span.start_x,
                                span.start_y,
                                width,
                                span.font_size,
                            );
                        }
                    }
                }
            }
            "q" => self.stack.push(SavedState {
                ctm: self.ctm,
                font_name: self.font_name.clone(),
                font_size: self.font_size,
                char_space: self.char_space,
                word_space: self.word_space,
                horiz_scale: self.horiz_scale,
                leading: self.leading,
                rise: self.rise,
            }),
            "Q" => {
                if let Some(state) = self.stack.pop() {
                    self.ctm = state.ctm;
                    self.font_name = state.font_name;
                    self.font_size = state.font_size;
                    self.char_space = state.char_space;
                    self.word_space = state.word_space;
                    self.horiz_scale = state.horiz_scale;
                    self.leading = state.leading;
                    self.rise = state.rise;
                }
            }
            "cm" => {
                if let [a, b, c, d, e, f] = operation.operands.as_slice() {
                    if let (Some(a), Some(b), Some(c), Some(d), Some(e), Some(f)) = (
                        number(a),
                        number(b),
                        number(c),
                        number(d),
                        number(e),
                        number(f),
                    ) {
                        self.ctm = mat_mul([a, b, c, d, e, f], self.ctm);
                    }
                }
            }
            "BT" => {
                self.tm = IDENT;
                self.tlm = IDENT;
            }
            "ET" => {}
            "Tf" => {
                if let [name, size] = operation.operands.as_slice() {
                    if let (Ok(name), Some(size)) = (name.as_name(), number(size)) {
                        self.font_name = name.to_vec();
                        self.font_size = size;
                    }
                }
            }
            "Tm" => {
                if let [a, b, c, d, e, f] = operation.operands.as_slice() {
                    if let (Some(a), Some(b), Some(c), Some(d), Some(e), Some(f)) = (
                        number(a),
                        number(b),
                        number(c),
                        number(d),
                        number(e),
                        number(f),
                    ) {
                        let matrix = [a, b, c, d, e, f];
                        self.tm = matrix;
                        self.tlm = matrix;
                    }
                }
            }
            "Td" | "TD" => {
                if let [tx, ty] = operation.operands.as_slice() {
                    if let (Some(tx), Some(ty)) = (number(tx), number(ty)) {
                        if operation.operator == "TD" {
                            self.leading = -ty;
                        }
                        self.tlm = mat_mul(mat_translate(tx, ty), self.tlm);
                        self.tm = self.tlm;
                    }
                }
            }
            "T*" => {
                self.tlm = mat_mul(mat_translate(0.0, -self.leading), self.tlm);
                self.tm = self.tlm;
            }
            "TL" => {
                if let Some(v) = operation.operands.first().and_then(number) {
                    self.leading = v;
                }
            }
            "Tc" => {
                if let Some(v) = operation.operands.first().and_then(number) {
                    self.char_space = v;
                }
            }
            "Tw" => {
                if let Some(v) = operation.operands.first().and_then(number) {
                    self.word_space = v;
                }
            }
            "Tz" => {
                if let Some(v) = operation.operands.first().and_then(number) {
                    self.horiz_scale = v / 100.0;
                }
            }
            "Ts" => {
                if let Some(v) = operation.operands.first().and_then(number) {
                    self.rise = v;
                }
            }
            "Tj" => {
                if let Some(Object::String(bytes, _)) = operation.operands.first() {
                    self.draw_string(bytes);
                }
            }
            "'" => {
                self.tlm = mat_mul(mat_translate(0.0, -self.leading), self.tlm);
                self.tm = self.tlm;
                if let Some(Object::String(bytes, _)) = operation.operands.first() {
                    self.draw_string(bytes);
                }
            }
            "\"" => {
                if operation.operands.len() >= 3 {
                    if let Some(aw) = number(&operation.operands[0]) {
                        self.word_space = aw;
                    }
                    if let Some(ac) = number(&operation.operands[1]) {
                        self.char_space = ac;
                    }
                    self.tlm = mat_mul(mat_translate(0.0, -self.leading), self.tlm);
                    self.tm = self.tlm;
                    if let Object::String(bytes, _) = &operation.operands[2] {
                        self.draw_string(bytes);
                    }
                }
            }
            "TJ" => {
                if let Some(Object::Array(array)) = operation.operands.first() {
                    for item in array {
                        match item {
                            Object::String(bytes, _) => self.draw_string(bytes),
                            _ => {
                                if let Some(n) = number(item) {
                                    let tx = -(n / 1000.0) * self.font_size * self.horiz_scale;
                                    self.tm = mat_mul(mat_translate(tx, 0.0), self.tm);
                                }
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn finish(mut self) -> String {
        self.end_word();
        // Poppler `TextOutputDev::TextPage::dump` raw mode: words are emitted
        // in content-stream order and separated by a space when they share a
        // baseline and the gap exceeds 0.15 em; adjacent touching words have no
        // separator; everything else gets a line break.
        let mut out = String::new();
        for (i, word) in self.words.iter().enumerate() {
            out.push_str(&word.text);
            if let Some(next) = self.words.get(i + 1) {
                let same_line = (next.base - word.base).abs() < 0.5 * word.font_size;
                let near = next.x_min > word.x_max - 0.2 * word.font_size;
                if same_line && near {
                    if next.x_min > word.x_max + 0.15 * word.font_size {
                        out.push(' ');
                    }
                } else {
                    out.push('\n');
                }
            }
        }
        out
    }
}

fn extract_page(pdf: &Document, page_id: lopdf::ObjectId) -> Result<String> {
    let font_dicts = pdf.get_page_fonts(page_id)?;
    let mut fonts = BTreeMap::new();
    for (name, dict) in font_dicts {
        fonts.insert(name, Rc::new(load_font(pdf, dict)?));
    }
    let mut extractor = PageExtractor::new(&fonts);
    for content_id in pdf.get_page_contents(page_id) {
        let object = pdf.get_object(content_id)?;
        let stream = object.as_stream().context("page content stream")?;
        let data = stream.get_plain_content().context("decode page content")?;
        let content = Content::decode(&data).context("parse page content")?;
        for operation in &content.operations {
            extractor.handle(operation);
        }
    }
    Ok(extractor.finish())
}

/// Extract text from an already-parsed PDF using Poppler `-raw` semantics.
pub(crate) fn extract_pdf_text(pdf: &Document) -> Result<String> {
    let mut out = String::new();
    for (_, page_id) in pdf.get_pages() {
        out.push_str(&extract_page(pdf, page_id)?);
        out.push_str("\n\x0c");
    }
    Ok(out)
}

/// Extract text from PDF bytes using Poppler `-raw` semantics.
pub fn extract_pdf_bytes(bytes: &[u8]) -> Result<String> {
    let pdf = Document::load_mem(bytes).context("load PDF for text extraction")?;
    extract_pdf_text(&pdf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cmap_parses_bfchar_bfrange_and_ligatures() {
        let cmap = b"/CIDInit /ProcSet findresource begin
12 dict begin begincmap
1 begincodespacerange <0000> <FFFF> endcodespacerange
3 beginbfchar
<0001> <0041>
<0002> <00660069>
<0003> <D83DDE00>
endbfchar
2 beginbfrange
<0010> <0012> <0061>
<0020> <0021> [<0062> <0063>]
endbfrange
endcmap end end";
        let parsed = CMap::parse(cmap).unwrap();
        assert_eq!(parsed.code_len, 2);
        assert_eq!(parsed.decode(&[0, 1]), "A");
        assert_eq!(parsed.decode(&[0, 2]), "fi");
        assert_eq!(parsed.decode(&[0, 3]), "\u{1F600}");
        assert_eq!(parsed.decode(&[0, 0x10]), "a");
        assert_eq!(parsed.decode(&[0, 0x11]), "b");
        assert_eq!(parsed.decode(&[0, 0x12]), "c");
        assert_eq!(parsed.decode(&[0, 0x20]), "b");
        assert_eq!(parsed.decode(&[0, 0x21]), "c");
    }

    #[test]
    fn extracts_committed_examples_with_geometric_spacing() {
        const RESUME: &[u8] = include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../examples/resume.pdf"
        ));
        const CV: &[u8] = include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../examples/cv.pdf"
        ));
        let resume = extract_pdf_bytes(RESUME).unwrap();
        let normalized = resume.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(
            normalized.contains("GitHub LinkedIn example.dev Jane Doe"),
            "{normalized}"
        );
        assert!(
            normalized.contains("Skills Languages: Rust"),
            "{normalized}"
        );
        assert!(!normalized.contains("Languages :"), "{normalized}");
        assert_eq!(resume.matches('\x0c').count(), 1);

        let cv = extract_pdf_bytes(CV).unwrap();
        let normalized = cv.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(
            normalized.contains("Skills Languages: Rust"),
            "{normalized}"
        );
        assert!(normalized.contains("Tooling: Cargo"), "{normalized}");
        assert_eq!(cv.matches('\x0c').count(), 2);
    }

    fn normalize_page_marker(text: &str) -> String {
        // Poppler releases differ on whether the final line break before a
        // page's form feed is emitted ("\n\f" vs "\f").
        text.replace("\n\u{c}", "\u{c}")
    }

    #[test]
    fn matches_poppler_raw_when_poppler_is_installed() {
        if std::process::Command::new("pdftotext")
            .arg("-v")
            .output()
            .is_err()
        {
            eprintln!("skipping: poppler-utils is not installed");
            return;
        }
        for path in [
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/resume.pdf"),
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/cv.pdf"),
        ] {
            let bytes = std::fs::read(path).unwrap();
            let ours = extract_pdf_bytes(&bytes).unwrap();
            let output = std::process::Command::new("pdftotext")
                .arg("-raw")
                .arg(path)
                .arg("-")
                .output()
                .unwrap();
            assert!(output.status.success());
            let poppler = String::from_utf8(output.stdout).unwrap();
            assert_eq!(
                normalize_page_marker(&ours),
                normalize_page_marker(&poppler),
                "extraction parity differs for {path}"
            );
        }
    }
}
