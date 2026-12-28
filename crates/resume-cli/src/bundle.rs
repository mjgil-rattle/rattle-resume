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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rattle_pdf_emitter_digest: Option<String>,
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

pub fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    let bytes = std::fs::read(path).with_context(|| format!("read {}", path.display()))?;
    let text = String::from_utf8_lossy(&bytes).to_lowercase();
    if text
        .split(|c: char| !c.is_alphabetic())
        .any(|w| w == "confidential")
    {
        anyhow::bail!("CONFIDENTIAL document detected: reading stopped");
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

pub fn manifest_from_digests(
    artifacts: BTreeMap<String, String>,
    plan: &Plan,
    checker_digest: &str,
    pdf_emitter_digest: Option<&str>,
) -> Result<Manifest> {
    ensure!(
        artifacts.len() == ARTIFACTS.len()
            && ARTIFACTS.iter().all(|name| artifacts.contains_key(*name)),
        "incomplete artifact digest table"
    );
    Ok(Manifest {
        schema: SCHEMA,
        revision: plan.revision.clone(),
        pages: plan.pages,
        rattle_checker_digest: checker_digest.to_owned(),
        rattle_pdf_emitter_digest: pdf_emitter_digest.map(str::to_owned),
        pdf_encoding: PdfEncoding::Fast,
        artifacts,
        guarantee: "Layout accepted by the supplied Rattle checker relative to pinned font and shaping evidence. Input exchange, shaping, and PDF serialization remain trusted. PDF output is also audited.".into(),
    })
}

pub fn check_manifest(dir: &Path) -> Result<Manifest> {
    let m: Manifest = read_json(&dir.join("manifest.json"))?;
    ensure!(m.schema == SCHEMA, "schema revision mismatch");
    ensure!(
        m.artifacts.len() == ARTIFACTS.len()
            && ARTIFACTS
                .into_iter()
                .all(|name| m.artifacts.contains_key(name)),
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
