//! Flat `RP1` encoder for the Rattle PDF emitter and a small runner.
//!
//! `RP1` mirrors the accepted layout in the order the PDF content stream draws
//! it: per page, header lines then blocks; per group, runs then decorations.
//! Each run carries its shaped glyphs, link target/box and source text (used as
//! tagged `/ActualText` and to build the font `ToUnicode` maps).

use anyhow::{ensure, Context, Result};
use resume_fonts::{run_bounds, FontBook, GlyphId, ParsedFace};
use resume_model::*;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

fn w_i64(out: &mut Vec<u8>, v: i64) {
    out.extend_from_slice(v.to_string().as_bytes());
    out.push(b'\n');
}

fn w_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(v.to_string().as_bytes());
    out.push(b'\n');
}

fn w_bool(out: &mut Vec<u8>, v: bool) {
    out.push(if v { b'1' } else { b'0' });
    out.push(b'\n');
}

fn w_bytes(out: &mut Vec<u8>, data: &[u8]) {
    w_u32(out, data.len() as u32);
    out.extend_from_slice(data);
    out.push(b'\n');
}

fn w_run(out: &mut Vec<u8>, run: &Run, faces: &[ParsedFace<'_>; 3]) -> Result<()> {
    w_i64(out, run.x);
    w_i64(out, run.y);
    w_u32(out, run.shape.face.index() as u32);
    w_i64(out, run.shape.size);
    w_bytes(out, run.shape.text.as_bytes());
    w_u32(out, run.shape.glyphs.len() as u32);
    for g in &run.shape.glyphs {
        w_u32(out, u32::from(g.id));
        w_i64(out, g.x);
        w_i64(out, g.y);
        w_u32(out, g.start as u32);
        w_u32(out, g.end as u32);
        let width = faces[run.shape.face.index()]
            .glyph_hor_advance(GlyphId(g.id))
            .context("missing horizontal advance for glyph")?;
        w_u32(out, u32::from(width));
    }
    if let Some(url) = &run.shape.link {
        let mut ink: Option<Rect> = None;
        for b in run_bounds(run) {
            ink = Some(match ink {
                None => b,
                Some(a) => Rect {
                    left: a.left.min(b.left),
                    top: a.top.min(b.top),
                    right: a.right.max(b.right),
                    bottom: a.bottom.max(b.bottom),
                },
            });
        }
        let rect = ink.context("link has no visible glyphs")?;
        w_bool(out, true);
        w_i64(out, rect.left);
        w_i64(out, rect.top);
        w_i64(out, rect.right);
        w_i64(out, rect.bottom);
        w_bytes(out, url.as_bytes());
    } else {
        w_bool(out, false);
    }
    Ok(())
}

fn w_rect(out: &mut Vec<u8>, rect: Rect, circle: bool) {
    w_i64(out, rect.left);
    w_i64(out, rect.top);
    w_i64(out, rect.right);
    w_i64(out, rect.bottom);
    w_bool(out, circle);
}

fn w_group_runs(
    out: &mut Vec<u8>,
    runs: &[Run],
    faces: &[ParsedFace<'_>; 3],
) -> Result<()> {
    w_u32(out, runs.len() as u32);
    for r in runs {
        w_run(out, r, faces)?;
    }
    Ok(())
}

fn w_group_decos(out: &mut Vec<u8>, decos: &[Decoration]) {
    w_u32(out, decos.len() as u32);
    for d in decos {
        w_rect(out, d.rect, d.circle);
    }
}

/// Encode an accepted layout as the `RP1` input consumed by the Rattle PDF
/// emitter.
pub fn encode_rattle_pdf(
    plan: &Plan,
    profile: &Profile,
    book: &FontBook,
) -> Result<Vec<u8>> {
    let faces = [
        book.parsed(Face::Regular)?,
        book.parsed(Face::Bold)?,
        book.parsed(Face::Italic)?,
    ];
    let mut out = Vec::with_capacity(128 * 1024);
    out.extend_from_slice(b"RP1\n");
    w_i64(&mut out, profile.width);
    w_i64(&mut out, profile.height);
    w_u32(&mut out, plan.pages as u32);

    for page in 0..plan.pages {
        let header: Vec<&HeaderLine> = plan.header.iter().filter(|h| h.page == page).collect();
        w_u32(&mut out, header.len() as u32);
        for h in header {
            w_group_runs(&mut out, &h.runs, &faces)?;
            w_group_decos(&mut out, &h.rules);
        }

        let blocks: Vec<&PlannedBlock> =
            plan.blocks.iter().filter(|b| b.page == page).collect();
        w_u32(&mut out, blocks.len() as u32);
        for b in blocks {
            let mut runs: Vec<&Run> = Vec::new();
            runs.extend(b.prefix.iter());
            for line in &b.lines {
                runs.extend(line.runs.iter());
            }
            runs.extend(b.right.iter());
            w_u32(&mut out, runs.len() as u32);
            for r in runs {
                w_run(&mut out, r, &faces)?;
            }
            let mut decos: Vec<Decoration> = Vec::new();
            decos.extend(b.markers.iter().cloned());
            decos.extend(b.rules.iter().cloned());
            w_group_decos(&mut out, &decos);
        }
    }
    Ok(out)
}

fn unique_temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "rattle-resume-pdf-{}-{}-{}",
        std::process::id(),
        tag,
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    dir
}

fn checker_needs_qemu(binary: &Path) -> bool {
    #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
    {
        use std::io::Read;
        let mut header = [0; 20];
        if let Ok(mut file) = fs::File::open(binary) {
            if file.read_exact(&mut header).is_ok()
                && header.starts_with(b"\x7fELF\x02\x01")
                && header[18..20] == [62, 0]
            {
                return true;
            }
        }
    }
    let _ = binary;
    false
}

/// Run the Rattle PDF emitter `binary` on `plan`/`profile`, returning the PDF
/// bytes. Fonts are materialized from the pinned `FontBook` for the emitter.
pub fn run_rattle_pdf_emitter(
    binary: &Path,
    plan: &Plan,
    profile: &Profile,
    book: &FontBook,
) -> Result<Vec<u8>> {
    ensure!(binary.is_file(), "Rattle PDF emitter not found: {}", binary.display());
    let dir = unique_temp_dir("emit");
    fs::create_dir_all(&dir)?;
    let input = dir.join("layout.rp1");
    let output = dir.join("resume.pdf");
    let f0 = dir.join("regular.otf");
    let f1 = dir.join("bold.otf");
    let f2 = dir.join("italic.otf");
    fs::write(&input, encode_rattle_pdf(plan, profile, book)?)?;
    fs::write(&f0, book.data(Face::Regular))?;
    fs::write(&f1, book.data(Face::Bold))?;
    fs::write(&f2, book.data(Face::Italic))?;

    let run = |program: &Path, prefix: Option<&Path>| {
        let mut command = Command::new(program);
        if let Some(binary) = prefix {
            command.arg(binary);
        }
        command
            .arg(&input)
            .arg(&output)
            .arg(&f0)
            .arg(&f1)
            .arg(&f2)
            .output()
    };
    let output_result = if checker_needs_qemu(binary) {
        match run(Path::new("qemu-x86_64"), Some(binary)) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                run(Path::new("qemu-x86_64-static"), Some(binary))
            }
            other => other,
        }
    } else {
        run(binary, None)
    };
    let status = match output_result {
        Ok(status) => status,
        Err(error) => {
            let _ = fs::remove_dir_all(&dir);
            return Err(error)
                .with_context(|| format!("launch Rattle PDF emitter {}", binary.display()));
        }
    };
    let pdf = if status.status.success() {
        fs::read(&output).context("read Rattle PDF output")
    } else {
        let _ = fs::remove_dir_all(&dir);
        anyhow::bail!(
            "Rattle PDF emitter failed ({}): {}{}",
            status.status,
            String::from_utf8_lossy(&status.stdout),
            String::from_utf8_lossy(&status.stderr)
        );
    };
    let _ = fs::remove_dir_all(&dir);
    pdf
}
