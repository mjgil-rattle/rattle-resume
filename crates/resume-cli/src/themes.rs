//! Theme presets as data (`themes/<name>.json`).
//!
//! A theme supplies the profile, the layout tree and the decorations for a
//! document; the document's blocks and header are kept. Presets are reviewed
//! JSON files, not renderer branches: `DEFAULT_DIR` is `themes/` relative to
//! the working directory (override with `--themes-dir DIR`).

use anyhow::{bail, ensure, Context, Result};
use resume_model::Theme;
use std::path::{Path, PathBuf};

pub const DEFAULT_DIR: &str = "themes";

/// Directory holding `*.json` theme presets.
pub fn theme_dir(explicit: Option<PathBuf>) -> PathBuf {
    explicit.unwrap_or_else(|| PathBuf::from(DEFAULT_DIR))
}

/// Every preset in the directory, sorted by name.
pub fn list(dir: &Path) -> Result<Vec<(String, PathBuf)>> {
    let entries = std::fs::read_dir(dir)
        .with_context(|| format!("read theme directory {}", dir.display()))?;
    let mut out = vec![];
    for entry in entries {
        let header = entry?;
        let path = header.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let name = path
            .file_stem()
            .and_then(|s| s.to_str())
            .context("theme file without a name")?
            .to_string();
        out.push((name, path));
    }
    out.sort();
    Ok(out)
}

/// Load one preset by name; the `name` field must equal the file name.
pub fn load(dir: &Path, name: &str) -> Result<Theme> {
    ensure!(
        !name.is_empty()
            && name
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_'),
        "invalid theme name: {name}"
    );
    let path = dir.join(format!("{name}.json"));
    let bytes = std::fs::read(&path)
        .with_context(|| format!("read theme {} ({})", name, path.display()))?;
    let theme: Theme = serde_json::from_slice(&bytes)
        .with_context(|| format!("parse theme {}", path.display()))?;
    ensure!(
        theme.name == name,
        "theme {} declares name {}",
        name,
        theme.name
    );
    Ok(theme)
}

/// Load the preset named by `--theme` and apply it to `doc`.
pub fn apply_to(
    doc: &resume_model::Document,
    dir: &Path,
    name: &str,
) -> Result<resume_model::Document> {
    let theme = load(dir, name)?;
    theme.validate(doc)?;
    Ok(theme.apply(doc))
}

/// Print the preset list (`rattle-resume themes`).
pub fn print_list(dir: &Path) -> Result<()> {
    let entries = list(dir)?;
    if entries.is_empty() {
        bail!("no themes in {}", dir.display());
    }
    for (name, _) in entries {
        println!("{name}");
    }
    Ok(())
}
