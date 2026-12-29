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
use std::process::{Child, Command, Stdio};

struct Encoder {
    out: Vec<u8>,
}

static DIGIT_PAIRS: &[u8; 200] = b"00010203040506070809101112131415161718192021222324252627282930313233343536373839404142434445464748495051525354555657585960616263646566676869707172737475767778798081828384858687888990919293949596979899";

#[inline]
fn write_digits(out: &mut Vec<u8>, mut value: u64) {
    if value < 10 {
        out.push(b'0' + value as u8);
        return;
    }
    let mut buf = [0u8; 20];
    let mut pos = buf.len();
    while value >= 100 {
        let rem = (value % 100) as usize * 2;
        pos -= 2;
        buf[pos] = DIGIT_PAIRS[rem];
        buf[pos + 1] = DIGIT_PAIRS[rem + 1];
        value /= 100;
    }
    if value < 10 {
        pos -= 1;
        buf[pos] = b'0' + value as u8;
    } else {
        let rem = value as usize * 2;
        pos -= 2;
        buf[pos] = DIGIT_PAIRS[rem];
        buf[pos + 1] = DIGIT_PAIRS[rem + 1];
    }
    out.extend_from_slice(&buf[pos..]);
}

#[inline]
fn push_byte_decimal(out: &mut Vec<u8>, byte: u8) {
    if byte >= 100 {
        out.push(b'0' + byte / 100);
        let rem = (byte % 100) as usize * 2;
        out.extend_from_slice(&DIGIT_PAIRS[rem..rem + 2]);
    } else if byte >= 10 {
        let rem = byte as usize * 2;
        out.extend_from_slice(&DIGIT_PAIRS[rem..rem + 2]);
    } else {
        out.push(b'0' + byte);
    }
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
    fn empty() -> Self {
        Self {
            out: Vec::with_capacity(128),
        }
    }

    fn new() -> Self {
        let mut out = Vec::with_capacity(320 * 1024);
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
                push_byte_decimal(&mut self.out, byte);
                self.out.push(b'\n');
                self.out.extend_from_slice(&tail);
            }
        }
        Ok(())
    }

    fn run(&mut self, r: &Run, book: &FontBook) -> Result<()> {
        book.prepare_glyph_boxes_iter(r.shape.face, r.shape.glyphs.iter().map(|g| g.id))?;
        self.i64(r.x);
        self.i64(r.y);
        self.u32(r.shape.face.index())?;
        self.i64(r.shape.size);
        self.i64(r.shape.advance);
        self.bytes(r.shape.text.as_bytes())?;
        self.u32(r.shape.glyphs.len())?;
        book.with_glyph_box_cache(r.shape.face, |boxes| -> Result<()> {
            for g in &r.shape.glyphs {
                let glyph_box = boxes.get(g.id as usize).copied().flatten().flatten();
                let units = glyph_box.map(|b| Rect {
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
            Ok(())
        })?;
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

    // The expected `Spec` list and each planned block carry identical spec
    // bytes. Encode every spec once and splice it into both sections.
    let specs = doc
        .blocks
        .iter()
        .map(|s| {
            let mut e = Encoder::empty();
            e.spec(s)?;
            Ok(e.out)
        })
        .collect::<Result<Vec<_>>>()?;

    // expected: Vec<Spec>
    enc.u32(doc.blocks.len())?;
    for spec in &specs {
        enc.out.extend_from_slice(spec);
    }

    // blocks: Vec<Block>
    enc.u32(plan.blocks.len())?;
    for (spec, b) in specs.iter().zip(&plan.blocks) {
        enc.out.extend_from_slice(spec);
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
fn rattle_command(binary: &Path) -> Result<Command> {
    #[allow(unused_mut)]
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
    Ok(command)
}

pub fn run_rattle_check(binary: &Path, rr1_path: &Path) -> Result<bool> {
    let mut command = rattle_command(binary)?;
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

    /// Certify a freshly laid-out plan while taking ownership of the inputs,
    /// avoiding a redundant document/profile/plan clone.
    #[doc(hidden)]
    pub fn certify_fresh_owned(
        &self,
        doc: Document,
        p: Profile,
        book: &FontBook,
        plan: Plan,
        directory: &Path,
    ) -> Result<super::AcceptedPlan> {
        let (rr1_digest, report) = self.certify_report(&doc, &p, book, &plan, directory)?;
        Ok(super::AcceptedPlan::new(doc, p, plan, report).with_rr1_digest(rr1_digest))
    }

    fn certify_unchecked(
        &self,
        doc: &Document,
        p: &Profile,
        book: &FontBook,
        plan: &Plan,
        directory: &Path,
    ) -> Result<super::AcceptedPlan> {
        let (rr1_digest, report) = self.certify_report(doc, p, book, plan, directory)?;
        Ok(
            super::AcceptedPlan::new(doc.clone(), p.clone(), plan.clone(), report)
                .with_rr1_digest(rr1_digest),
        )
    }

    fn certify_report(
        &self,
        doc: &Document,
        p: &Profile,
        book: &FontBook,
        plan: &Plan,
        directory: &Path,
    ) -> Result<(String, String)> {
        self.start_check(doc, p, book, plan, directory)?.finish()
    }

    /// Encode and launch the proved checker without waiting, so fresh exports
    /// can emit the PDF and bundle artifacts while the checker runs.
    #[doc(hidden)]
    pub fn start_check(
        &self,
        doc: &Document,
        p: &Profile,
        book: &FontBook,
        plan: &Plan,
        directory: &Path,
    ) -> Result<PendingCheck> {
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
        if let Err(error) = written {
            let _ = fs::remove_file(&binary);
            return Err(error).context("write checker snapshot");
        }
        let mut command = rattle_command(&binary)?;
        let child = command
            .arg(&input)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .with_context(|| format!("launch rattle checker {}", binary.display()));
        match child {
            Ok(child) => Ok(PendingCheck {
                child: Some(child),
                binary,
                rr1_digest: digest(&rr1),
                checker_digest: self.digest.clone(),
                proof_path: directory.join("proof.log"),
            }),
            Err(error) => {
                let _ = fs::remove_file(&binary);
                Err(error)
            }
        }
    }
}

/// A proved-checker process that has been launched but not waited for.
pub struct PendingCheck {
    child: Option<Child>,
    binary: std::path::PathBuf,
    rr1_digest: String,
    checker_digest: String,
    proof_path: std::path::PathBuf,
}

impl PendingCheck {
    pub fn finish(mut self) -> Result<(String, String)> {
        let child = self.child.take().expect("pending checker");
        let output = child
            .wait_with_output()
            .context("wait for rattle checker")?;
        let _ = fs::remove_file(&self.binary);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        ensure!(
            output.status.success(),
            "rattle checker failed ({}): {stdout}{stderr}",
            output.status
        );
        match stdout.trim() {
            "verdict=true" => {}
            "verdict=false" => anyhow::bail!("rattle checker rejected the layout"),
            _ => anyhow::bail!("unexpected rattle checker output: {stdout}{stderr}"),
        }
        let report = format!(
            "checker_sha256={}\nrr1_sha256={}\nverdict=true\n",
            self.checker_digest, self.rr1_digest
        );
        fs::write(&self.proof_path, &report)?;
        Ok((self.rr1_digest.clone(), report))
    }
}

impl Drop for PendingCheck {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
            let _ = fs::remove_file(&self.binary);
        }
    }
}
