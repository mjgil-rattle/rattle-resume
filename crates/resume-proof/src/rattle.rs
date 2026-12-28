//! Flat `RR1` encoder for the proved `resume-rattle` checker binary.
//!
//! Format is lossless, newline-delimited decimal integers with length-prefixed
//! raw byte payloads (`<len>\n<bytes>\n`) so the Rattle reader needs no JSON
//! escaping or allocator-heavy string splitting.

use anyhow::{ensure, Context, Result};
use resume_fonts::FontBook;
use resume_model::*;
use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::Command;

struct Encoder {
    out: Vec<u8>,
}

#[inline]
fn write_digits(out: &mut Vec<u8>, mut value: u64) {
    let mut buf = [0u8; 20];
    let mut pos = buf.len();
    loop {
        pos -= 1;
        buf[pos] = b'0' + (value % 10) as u8;
        value /= 10;
        if value == 0 {
            break;
        }
    }
    out.extend_from_slice(&buf[pos..]);
}

#[inline]
fn push_u64(out: &mut Vec<u8>, value: u64) {
    write_digits(out, value);
    out.push(b'\n');
}

#[inline]
fn push_i64(out: &mut Vec<u8>, value: i64) {
    if value < 0 {
        out.push(b'-');
        write_digits(out, value.unsigned_abs());
    } else {
        write_digits(out, value as u64);
    }
    out.push(b'\n');
}

impl Encoder {
    fn new() -> Self {
        let mut out = Vec::with_capacity(64 * 1024);
        out.extend_from_slice(b"RR1\n");
        Self { out }
    }

    #[inline]
    fn i64(&mut self, value: i64) {
        push_i64(&mut self.out, value);
    }

    #[inline]
    fn u64(&mut self, value: u64) {
        push_u64(&mut self.out, value);
    }

    #[inline]
    fn u32(&mut self, value: usize) -> Result<()> {
        let value = u32::try_from(value).context("value exceeds u32")?;
        push_u64(&mut self.out, u64::from(value));
        Ok(())
    }

    #[inline]
    fn bool(&mut self, value: bool) {
        self.out
            .extend_from_slice(if value { b"1\n" } else { b"0\n" });
    }

    fn bytes(&mut self, data: &[u8]) -> Result<()> {
        self.u32(data.len())?;
        self.out.extend_from_slice(data);
        self.out.push(b'\n');
        Ok(())
    }

    fn str(&mut self, value: &str) -> Result<()> {
        self.bytes(value.as_bytes())
    }

    fn rect(&mut self, b: Rect) {
        self.i64(b.left);
        self.i64(b.top);
        self.i64(b.right);
        self.i64(b.bottom);
    }

    fn opt_i64(&mut self, value: Option<i64>) {
        match value {
            None => self.bool(false),
            Some(v) => {
                self.bool(true);
                self.i64(v);
            }
        }
    }

    fn opt_rect(&mut self, value: Option<Rect>) {
        match value {
            None => self.bool(false),
            Some(b) => {
                self.bool(true);
                self.rect(b);
            }
        }
    }

    fn source(&mut self, spans: &[Span]) -> Result<()> {
        let total: usize = spans.iter().map(|s| s.text.len()).sum();
        self.u32(total)?;
        for span in spans {
            let face = span.face.index() as u64;
            let mut tail = Vec::with_capacity(24);
            write_digits(&mut tail, face);
            tail.push(b'\n');
            tail.extend_from_slice(if span.small { b"1\n" } else { b"0\n" });
            tail.extend_from_slice(if span.small_caps { b"1\n" } else { b"0\n" });
            for byte in span.text.bytes() {
                push_u64(&mut self.out, u64::from(byte));
                self.out.extend_from_slice(&tail);
            }
        }
        Ok(())
    }

    fn run(&mut self, r: &Run, book: &FontBook) -> Result<()> {
        let ids = r.shape.glyphs.iter().map(|g| g.id).collect::<Vec<_>>();
        let boxes = book.glyph_boxes(r.shape.face, &ids)?;
        self.i64(r.x);
        self.i64(r.y);
        self.u32(r.shape.face.index())?;
        self.i64(r.shape.size);
        self.i64(r.shape.advance);
        self.bytes(r.shape.text.as_bytes())?;
        self.u32(r.shape.glyphs.len())?;
        for (g, glyph_box) in r.shape.glyphs.iter().zip(&boxes) {
            let units = (*glyph_box).map(|b| Rect {
                left: b.x_min.into(),
                top: -i64::from(b.y_max),
                right: b.x_max.into(),
                bottom: -i64::from(b.y_min),
            });
            self.u64(u64::from(g.id));

            self.u32(g.start)?;
            self.u32(g.end)?;
            self.i64(g.x);
            self.i64(g.y);
            self.opt_rect(units);
        }
        self.bool(r.shape.small);
        self.bool(r.shape.small_caps);
        Ok(())
    }

    fn runs(&mut self, rs: &[Run], book: &FontBook) -> Result<()> {
        self.u32(rs.len())?;
        for r in rs {
            self.run(r, book)?;
        }
        Ok(())
    }

    fn boxes(&mut self, ds: &[Decoration]) -> Result<()> {
        self.u32(ds.len())?;
        for d in ds {
            self.rect(d.rect);
        }
        Ok(())
    }

    fn spec(&mut self, b: &Block) -> Result<()> {
        let kind = match b.kind {
            Kind::Section => 0,
            Kind::Row => 1,
            Kind::Compact => 2,
            Kind::Paragraph => 3,
            Kind::Bullet => 4,
        };
        self.str(&b.id)?;
        self.u32(kind)?;
        self.source(&b.spans)?;
        self.source(&b.label)?;
        self.source(&b.right)?;
        self.u32(b.required_breaks.len())?;
        for &pos in &b.required_breaks {
            self.u32(pos)?;
        }
        self.u32(b.min_lines)?;
        self.u32(b.max_lines)?;
        self.bool(b.keep_next);
        self.bool(b.paragraph_before);
        self.i64(b.space_after);
        self.str(b.page_group.as_deref().unwrap_or(""))?;
        Ok(())
    }

    fn profile(&mut self, p: &Profile) -> Result<()> {
        self.i64(p.width);
        self.i64(p.height);
        self.i64(p.margin);
        self.i64(p.body_size);
        self.i64(p.heading_size);
        self.i64(p.leading);
        self.i64(p.block_gap);
        self.i64(p.section_gap);
        self.i64(p.row_gap);
        self.i64(p.header_height);
        self.i64(p.header_leading);
        self.bool(p.repeat_header);
        self.i64(p.indent);
        self.i64(p.marker_width);
        self.i64(p.marker_gap);
        self.i64(p.label_gap);
        self.u32(p.max_pages)?;
        self.i64(p.vmargin());
        self.opt_i64(p.line_ascent);
        self.opt_i64(p.line_descent);
        self.i64(p.header_y());
        self.i64(p.paragraph_gap);
        self.i64(p.section_tail);
        self.i64(p.left_inset);
        self.i64(p.right_inset);
        self.i64(p.rule_offset);
        self.i64(p.rule_thickness);
        self.opt_i64(p.header_rule);
        self.i64(p.header_rule_thickness);
        Ok(())
    }
}

/// Encode a laid-out resume into the flat `RR1` binary/text input accepted by
/// the proved `resume_rattle_check` program.
pub fn encode_rattle(doc: &Document, p: &Profile, book: &FontBook, plan: &Plan) -> Result<Vec<u8>> {
    ensure!(
        plan.blocks.len() == doc.blocks.len(),
        "missing or duplicated blocks"
    );
    let mut enc = Encoder::new();
    enc.profile(p)?;
    enc.u32(plan.pages)?;

    // expected: Vec<Spec>
    enc.u32(doc.blocks.len())?;
    for s in &doc.blocks {
        enc.spec(s)?;
    }

    // blocks: Vec<Block>
    enc.u32(plan.blocks.len())?;
    for (s, b) in doc.blocks.iter().zip(&plan.blocks) {
        enc.spec(s)?;
        enc.str(&b.id)?;
        enc.u32(b.page)?;
        enc.rect(b.region);
        enc.u32(b.lines.len())?;
        for l in &b.lines {
            enc.u32(l.start)?;
            enc.u32(l.end)?;
            enc.i64(l.origin_x);
            enc.i64(l.baseline);
            enc.runs(&l.runs, book)?;
        }
        enc.runs(&b.prefix, book)?;
        enc.runs(&b.right, book)?;
        enc.boxes(&b.markers)?;
        enc.boxes(&b.rules)?;
    }

    // header_specs: Vec<HeaderSpec>
    let header_specs: Vec<_> = doc
        .header
        .iter()
        .enumerate()
        .flat_map(|(c, cell)| cell.lines.iter().enumerate().map(move |(i, s)| (c, i, s)))
        .collect();
    enc.u32(header_specs.len())?;
    for (c, i, s) in &header_specs {
        enc.u32(*c)?;
        enc.u32(*i)?;
        enc.source(s)?;
    }

    // header: Vec<HeaderLine>
    enc.u32(plan.header.len())?;
    for h in &plan.header {
        let index = header_specs
            .iter()
            .position(|(c, l, _)| *c == h.cell && *l == h.line)
            .unwrap_or(header_specs.len());
        enc.u32(index)?;
        enc.u32(h.page)?;
        enc.u32(h.cell)?;
        enc.u32(h.line)?;
        enc.rect(h.region);
        enc.runs(&h.runs, book)?;
        enc.boxes(&h.rules)?;
    }

    Ok(enc.out)
}

/// Run the proved `resume_rattle_check` binary on an `RR1` file and return
/// whether the layout was accepted (`verdict=true`).
pub fn run_rattle_check(binary: &Path, rr1_path: &Path) -> Result<bool> {
    let mut command = Command::new(binary);
    #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
    {
        use std::io::Read;
        let mut header = [0; 20];
        let mut file = fs::File::open(binary)?;
        if file.read_exact(&mut header).is_ok()
            && header.starts_with(b"\x7fELF\x02\x01")
            && header[18..20] == [62, 0]
        {
            command = Command::new("qemu-x86_64");
            command.arg(binary);
        }
    }
    let output = command
        .arg(rr1_path)
        .output()
        .with_context(|| format!("launch rattle checker {}", binary.display()))?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    ensure!(
        output.status.success(),
        "rattle checker failed ({}): {stdout}{stderr}",
        output.status
    );
    match stdout.trim() {
        "verdict=true" => Ok(true),
        "verdict=false" => Ok(false),
        _ => anyhow::bail!("unexpected rattle checker output: {stdout}{stderr}"),
    }
}

/// A caller-supplied proved executable, snapshotted so the recorded digest
/// identifies the bytes that run.
pub struct RattleChecker {
    bytes: Vec<u8>,
    digest: String,
}

impl RattleChecker {
    pub fn load(path: &Path) -> Result<Self> {
        let bytes = fs::read(path).with_context(|| format!("read checker {}", path.display()))?;
        let digest = digest(&bytes);
        Ok(Self { bytes, digest })
    }

    pub fn digest(&self) -> &str {
        &self.digest
    }

    pub fn certify(
        &self,
        doc: &Document,
        p: &Profile,
        book: &FontBook,
        plan: &Plan,
        directory: &Path,
    ) -> Result<super::AcceptedPlan> {
        super::validate_evidence(doc, p, book, plan)?;
        self.certify_unchecked(doc, p, book, plan, directory)
    }

    /// Certify a plan that was just produced by layout in this process. The
    /// external checker still validates the complete RR1 evidence; only the
    /// redundant in-process re-walk is skipped.
    #[doc(hidden)]
    pub fn certify_fresh(
        &self,
        doc: &Document,
        p: &Profile,
        book: &FontBook,
        plan: &Plan,
        directory: &Path,
    ) -> Result<super::AcceptedPlan> {
        self.certify_unchecked(doc, p, book, plan, directory)
    }

    fn certify_unchecked(
        &self,
        doc: &Document,
        p: &Profile,
        book: &FontBook,
        plan: &Plan,
        directory: &Path,
    ) -> Result<super::AcceptedPlan> {
        let rr1 = encode_rattle(doc, p, book, plan)?;
        fs::create_dir_all(directory)?;
        let directory = directory.canonicalize()?;
        let input = directory.join("layout.rr1");
        fs::write(&input, &rr1)?;
        let binary = directory.join("resume_rattle_check");
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o700);
        }
        let mut file = options.open(&binary)?;
        let written = file.write_all(&self.bytes);
        drop(file);
        let verdict = written
            .context("write checker snapshot")
            .and_then(|()| run_rattle_check(&binary, &input));
        fs::remove_file(&binary)?;
        ensure!(verdict?, "rattle checker rejected the layout");
        let rr1_digest = digest(&rr1);
        let report = format!(
            "checker_sha256={}\nrr1_sha256={}\nverdict=true\n",
            self.digest, rr1_digest
        );
        fs::write(directory.join("proof.log"), &report)?;
        Ok(
            super::AcceptedPlan::new(doc.clone(), p.clone(), plan.clone(), report)
                .with_rr1_digest(rr1_digest),
        )
    }
}
