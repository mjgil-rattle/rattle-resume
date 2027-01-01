use anyhow::{ensure, Context, Result};
use resume_model::*;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PdfEncoding {
    #[default]
    Absolute,
    Compact,
    Fast,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub schema: u32,
    pub revision: String,
    pub pages: usize,
    pub rattle_checker_digest: String,
    #[serde(default)]
    pub pdf_encoding: PdfEncoding,
    pub artifacts: BTreeMap<String, String>,
    pub guarantee: String,
}

pub fn write_json<T: Serialize>(dir: &Path, name: &str, value: &T) -> Result<String> {
    let bytes = canonical(value)?;
    std::fs::write(dir.join(name), &bytes)?;
    Ok(digest(&bytes))
}

fn check_confidential(text: &str) -> Result<()> {
    let mut word = String::new();
    for c in text.chars() {
        if c.is_alphabetic() {
            if word.len() <= 16 {
                for lower in c.to_lowercase() {
                    word.push(lower);
                }
            }
        } else {
            if word == "confidential" {
                anyhow::bail!("CONFIDENTIAL document detected: reading stopped");
            }
            word.clear();
        }
    }
    if word == "confidential" {
        anyhow::bail!("CONFIDENTIAL document detected: reading stopped");
    }
    Ok(())
}

/// `true` for the YAML authoring front-end file extensions (`.yaml`, `.yml`).
pub fn is_yaml(path: &Path) -> bool {
    matches!(
        path.extension().and_then(|e| e.to_str()),
        Some("yaml") | Some("yml")
    )
}

/// Read a document or profile from JSON, or from the YAML authoring front end
/// (`.yaml`/`.yml`): YAML is parsed and converted to the canonical JSON model,
/// which is then schema-validated exactly like JSON input (same `deny_unknown_fields`
/// structs and `validate()`).
pub fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    let bytes = std::fs::read(path).with_context(|| format!("read {}", path.display()))?;
    let text = String::from_utf8_lossy(&bytes);
    check_confidential(&text)?;
    if is_yaml(path) {
        let value: serde_json::Value = serde_yaml::from_slice(&bytes)
            .with_context(|| format!("parse YAML {}", path.display()))?;
        return Ok(serde_json::from_value(value)
            .with_context(|| format!("validate YAML {}", path.display()))?);
    }
    Ok(serde_json::from_slice(&bytes).with_context(|| format!("parse {}", path.display()))?)
}

pub fn stage(destination: &Path) -> Result<PathBuf> {
    ensure!(
        !destination.exists(),
        "output already exists; choose a new bundle directory"
    );
    let parent = destination
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    std::fs::create_dir_all(parent)?;
    let name = destination
        .file_name()
        .context("output needs a directory name")?
        .to_string_lossy();
    let path = parent.join(format!(".{name}.staging-{}", std::process::id()));
    ensure!(!path.exists(), "staging path already exists");
    std::fs::create_dir(&path)?;
    Ok(path)
}

const ARTIFACTS: [&str; 13] = [
    "resume.pdf",
    "document.json",
    "profile.json",
    "plan.json",
    "fonts.json",
    "fonts/regular.otf",
    "fonts/bold.otf",
    "fonts/italic.otf",
    "fonts/LICENSE.txt",
    "proof.log",
    "pdf-audit.txt",
    "Cargo.lock",
    "layout.rr1",
];

/// Extra artifacts the Z3 certificate gate adds to every bundle (RTP-18).
const CERTIFICATE_ARTIFACTS: [&str; 6] = [
    "certificates/regionValid.json",
    "certificates/regionLeafValid.json",
    "certificates/columnOrderValid.json",
    "certificates/flowValid.json",
    "certificates/decorationContained.json",
    "certificates/coverage.json",
];

/// Required artifacts: the original 13 plus the certificate files when the
/// bundle carries them (bundles exported before RTP-18 stay valid).
fn required_artifacts(artifacts: &BTreeMap<String, String>) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = ARTIFACTS.to_vec();
    if CERTIFICATE_ARTIFACTS
        .iter()
        .any(|name| artifacts.contains_key(*name))
    {
        out.extend(CERTIFICATE_ARTIFACTS.iter().copied());
    }
    out
}

/// Image assets declared by the document live under `assets/<name>`; the set
/// is data-driven (only the assets the document names), so an artifact table
/// with `assets/` entries is complete when every listed asset is present and
/// no unexpected entry exists.
fn asset_artifacts(artifacts: &BTreeMap<String, String>) -> Vec<&str> {
    artifacts
        .keys()
        .filter(|name| name.starts_with("assets/"))
        .map(String::as_str)
        .collect()
}

/// True when `artifacts` is exactly the required set plus its own assets.
fn complete_artifact_set(artifacts: &BTreeMap<String, String>) -> bool {
    let required = required_artifacts(artifacts);
    let assets = asset_artifacts(artifacts);
    artifacts.len() == required.len() + assets.len()
        && required.iter().all(|name| artifacts.contains_key(*name))
}

pub fn manifest_from_digests(
    artifacts: BTreeMap<String, String>,
    plan: &Plan,
    checker_digest: &str,
) -> Result<Manifest> {
    ensure!(
        complete_artifact_set(&artifacts),
        "incomplete artifact digest table"
    );
    Ok(Manifest {
        schema: SCHEMA,
        revision: plan.revision.clone(),
        pages: plan.pages,
        rattle_checker_digest: checker_digest.to_owned(),
        pdf_encoding: PdfEncoding::Fast,
        artifacts,
        guarantee: "Layout accepted by the supplied Rattle checker relative to pinned font and shaping evidence. Input exchange, shaping, and PDF serialization remain trusted. PDF output is also audited.".into(),
    })
}

pub fn check_manifest(dir: &Path) -> Result<Manifest> {
    let m: Manifest = read_json(&dir.join("manifest.json"))?;
    ensure!(m.schema == SCHEMA, "schema revision mismatch");
    ensure!(
        complete_artifact_set(&m.artifacts),
        "incomplete or unknown artifact manifest"
    );
    for (name, hash) in &m.artifacts {
        ensure!(
            digest(&std::fs::read(dir.join(name))?) == *hash,
            "artifact digest mismatch: {name}"
        );
    }
    Ok(m)
}

fn json_string(out: &mut Vec<u8>, value: &str) {
    out.push(b'"');
    for &b in value.as_bytes() {
        match b {
            b'"' => out.extend_from_slice(b"\\\""),
            b'\\' => out.extend_from_slice(b"\\\\"),
            0x08 => out.extend_from_slice(b"\\b"),
            0x0c => out.extend_from_slice(b"\\f"),
            b'\n' => out.extend_from_slice(b"\\n"),
            b'\r' => out.extend_from_slice(b"\\r"),
            b'\t' => out.extend_from_slice(b"\\t"),
            0..=0x1f => {
                const HEX: &[u8; 16] = b"0123456789abcdef";
                out.extend_from_slice(b"\\u00");
                out.push(HEX[(b >> 4) as usize]);
                out.push(HEX[(b & 15) as usize]);
            }
            _ => out.push(b),
        }
    }
    out.push(b'"');
}

fn json_i64(out: &mut Vec<u8>, mut value: i64) {
    if value == 0 {
        out.push(b'0');
        return;
    }
    if value < 0 {
        out.push(b'-');
        let mut buf = [0u8; 20];
        let mut pos = buf.len();
        let mut unsigned = value.unsigned_abs();
        while unsigned > 0 {
            pos -= 1;
            buf[pos] = b'0' + (unsigned % 10) as u8;
            unsigned /= 10;
        }
        out.extend_from_slice(&buf[pos..]);
        return;
    }
    let mut buf = [0u8; 20];
    let mut pos = buf.len();
    while value > 0 {
        pos -= 1;
        buf[pos] = b'0' + (value % 10) as u8;
        value /= 10;
    }
    out.extend_from_slice(&buf[pos..]);
}

fn json_u64(out: &mut Vec<u8>, value: u64) {
    let mut buf = [0u8; 20];
    let mut pos = buf.len();
    let mut value = value;
    if value == 0 {
        out.push(b'0');
        return;
    }
    while value > 0 {
        pos -= 1;
        buf[pos] = b'0' + (value % 10) as u8;
        value /= 10;
    }
    out.extend_from_slice(&buf[pos..]);
}

fn json_rect(out: &mut Vec<u8>, rect: &Rect) {
    out.extend_from_slice(b"{\"left\":");
    json_i64(out, rect.left);
    out.extend_from_slice(b",\"top\":");
    json_i64(out, rect.top);
    out.extend_from_slice(b",\"right\":");
    json_i64(out, rect.right);
    out.extend_from_slice(b",\"bottom\":");
    json_i64(out, rect.bottom);
    out.push(b'}');
}

fn json_decoration(out: &mut Vec<u8>, decoration: &Decoration) {
    out.extend_from_slice(b"{\"rect\":");
    json_rect(out, &decoration.rect);
    out.extend_from_slice(if decoration.circle {
        b",\"circle\":true"
    } else {
        b",\"circle\":false"
    });
    if let Some(fill) = &decoration.fill {
        out.extend_from_slice(b",\"fill\":{\"color\":");
        json_string(out, &fill.color);
        out.push(b'}');
    }
    if let Some(rule) = &decoration.rule {
        out.extend_from_slice(b",\"rule\":{\"thickness\":");
        json_i64(out, rule.thickness);
        out.push(b'}');
    }
    if let Some(image) = &decoration.image {
        out.extend_from_slice(b",\"image\":{\"asset\":");
        json_string(out, &image.asset);
        out.extend_from_slice(b",\"sha256\":");
        json_string(out, &image.sha256);
        out.push(b'}');
    }
    out.push(b'}');
}

fn json_run(out: &mut Vec<u8>, run: &Run) {
    out.extend_from_slice(b"{\"x\":");
    json_i64(out, run.x);
    out.extend_from_slice(b",\"y\":");
    json_i64(out, run.y);
    out.extend_from_slice(b",\"shape\":{\"text\":");
    json_string(out, &run.shape.text);
    out.extend_from_slice(match run.shape.face {
        Face::Regular => b",\"face\":\"regular\"",
        Face::Bold => b",\"face\":\"bold\"",
        Face::Italic => b",\"face\":\"italic\"",
    });
    out.extend_from_slice(if run.shape.small {
        b",\"small\":true"
    } else {
        b",\"small\":false"
    });
    out.extend_from_slice(if run.shape.small_caps {
        b",\"small_caps\":true"
    } else {
        b",\"small_caps\":false"
    });
    out.extend_from_slice(b",\"size\":");
    json_i64(out, run.shape.size);
    out.extend_from_slice(b",\"advance\":");
    json_i64(out, run.shape.advance);
    out.extend_from_slice(b",\"glyphs\":[");
    for (index, glyph) in run.shape.glyphs.iter().enumerate() {
        if index > 0 {
            out.push(b',');
        }
        out.extend_from_slice(b"{\"id\":");
        json_u64(out, u64::from(glyph.id));
        out.extend_from_slice(b",\"start\":");
        json_u64(out, glyph.start as u64);
        out.extend_from_slice(b",\"end\":");
        json_u64(out, glyph.end as u64);
        out.extend_from_slice(b",\"x\":");
        json_i64(out, glyph.x);
        out.extend_from_slice(b",\"y\":");
        json_i64(out, glyph.y);
        out.extend_from_slice(b",\"bounds\":");
        match &glyph.bounds {
            Some(bounds) => json_rect(out, bounds),
            None => out.extend_from_slice(b"null"),
        }
        out.push(b'}');
    }
    out.extend_from_slice(b"],\"link\":");
    match &run.shape.link {
        Some(link) => json_string(out, link),
        None => out.extend_from_slice(b"null"),
    }
    out.extend_from_slice(b"}}");
}

fn json_runs(out: &mut Vec<u8>, runs: &[Run]) {
    out.push(b'[');
    for (index, run) in runs.iter().enumerate() {
        if index > 0 {
            out.push(b',');
        }
        json_run(out, run);
    }
    out.push(b']');
}

/// Serialize the plan directly in the same compact JSON shape as serde_json,
/// avoiding generic serialization overhead on the largest bundle artifact.
pub fn write_plan_json(dir: &Path, name: &str, plan: &Plan) -> Result<String> {
    let mut out = Vec::with_capacity(256 * 1024);
    out.extend_from_slice(b"{\"schema\":");
    json_u64(&mut out, u64::from(plan.schema));
    out.extend_from_slice(b",\"revision\":");
    json_string(&mut out, &plan.revision);
    out.extend_from_slice(b",\"fonts\":[");
    for (index, font) in plan.fonts.iter().enumerate() {
        if index > 0 {
            out.push(b',');
        }
        json_string(&mut out, font);
    }
    out.extend_from_slice(b"],\"pages\":");
    json_u64(&mut out, plan.pages as u64);
    out.extend_from_slice(b",\"blocks\":[");
    for (index, block) in plan.blocks.iter().enumerate() {
        if index > 0 {
            out.push(b',');
        }
        out.extend_from_slice(b"{\"id\":");
        json_string(&mut out, &block.id);
        out.extend_from_slice(b",\"page\":");
        json_u64(&mut out, block.page as u64);
        out.extend_from_slice(b",\"region\":");
        json_rect(&mut out, &block.region);
        out.extend_from_slice(b",\"lines\":[");
        for (line_index, line) in block.lines.iter().enumerate() {
            if line_index > 0 {
                out.push(b',');
            }
            out.extend_from_slice(b"{\"start\":");
            json_u64(&mut out, line.start as u64);
            out.extend_from_slice(b",\"end\":");
            json_u64(&mut out, line.end as u64);
            out.extend_from_slice(b",\"origin_x\":");
            json_i64(&mut out, line.origin_x);
            out.extend_from_slice(b",\"baseline\":");
            json_i64(&mut out, line.baseline);
            out.extend_from_slice(b",\"runs\":");
            json_runs(&mut out, &line.runs);
            out.push(b'}');
        }
        out.extend_from_slice(b"],\"prefix\":");
        json_runs(&mut out, &block.prefix);
        out.extend_from_slice(b",\"right\":");
        json_runs(&mut out, &block.right);
        out.extend_from_slice(b",\"markers\":[");
        for (marker_index, marker) in block.markers.iter().enumerate() {
            if marker_index > 0 {
                out.push(b',');
            }
            json_decoration(&mut out, marker);
        }
        out.extend_from_slice(b"],\"rules\":[");
        for (rule_index, rule) in block.rules.iter().enumerate() {
            if rule_index > 0 {
                out.push(b',');
            }
            json_decoration(&mut out, rule);
        }
        if block.repeat_pages.is_empty() {
            out.extend_from_slice(b"]}");
        } else {
            out.extend_from_slice(b"],\"repeat_pages\":[");
            for (index, page) in block.repeat_pages.iter().enumerate() {
                if index > 0 {
                    out.push(b',');
                }
                json_u64(&mut out, *page as u64);
            }
            out.extend_from_slice(b"]}");
        }
    }
    out.extend_from_slice(b"]");
    if !plan.decorations.is_empty() {
        out.extend_from_slice(b",\"decorations\":[");
        for (index, page_dec) in plan.decorations.iter().enumerate() {
            if index > 0 {
                out.push(b',');
            }
            out.extend_from_slice(b"{\"pages\":[");
            for (page_index, page) in page_dec.pages.iter().enumerate() {
                if page_index > 0 {
                    out.push(b',');
                }
                json_u64(&mut out, *page as u64);
            }
            out.extend_from_slice(b"],\"decoration\":");
            json_decoration(&mut out, &page_dec.decoration);
            out.push(b'}');
        }
        out.push(b']');
    }
    out.extend_from_slice(b",\"header\":[");
    for (index, header) in plan.header.iter().enumerate() {
        if index > 0 {
            out.push(b',');
        }
        out.extend_from_slice(b"{\"page\":");
        json_u64(&mut out, header.page as u64);
        out.extend_from_slice(b",\"cell\":");
        json_u64(&mut out, header.cell as u64);
        out.extend_from_slice(b",\"line\":");
        json_u64(&mut out, header.line as u64);
        out.extend_from_slice(b",\"region\":");
        json_rect(&mut out, &header.region);
        out.extend_from_slice(b",\"runs\":");
        json_runs(&mut out, &header.runs);
        out.extend_from_slice(b",\"rules\":[");
        for (rule_index, rule) in header.rules.iter().enumerate() {
            if rule_index > 0 {
                out.push(b',');
            }
            json_decoration(&mut out, rule);
        }
        out.extend_from_slice(b"]}");
    }
    out.extend_from_slice(b"]}");
    std::fs::write(dir.join(name), &out)?;
    Ok(digest(&out))
}
