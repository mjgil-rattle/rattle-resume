mod ats;
mod audit;
mod jsonresume;
mod sanitize;
mod textimport;
mod bundle;
mod certificates;
mod docx;
mod themes;
use anyhow::{ensure, Context, Result};
use resume_fonts::FontBook;
use resume_model::*;
use resume_proof::RattleChecker;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

fn flags(args: &[String]) -> Result<BTreeMap<String, String>> {
    ensure!(args.len() % 2 == 0, "options require values");
    let mut out = BTreeMap::new();
    for pair in args.chunks(2) {
        ensure!(
            pair[0].starts_with("--") && out.insert(pair[0].clone(), pair[1].clone()).is_none(),
            "invalid or duplicate option"
        );
    }
    Ok(out)
}

fn resolve_checker(option: Option<String>) -> Result<PathBuf> {
    match option {
        Some(path) => Ok(PathBuf::from(path)),
        None => match std::env::var_os("RATTLE_CHECKER") {
            Some(path) => Ok(PathBuf::from(path)),
            None => anyhow::bail!(
                "a proved checker is required: pass --rattle-checker PATH or set RATTLE_CHECKER"
            ),
        },
    }
}

/// `latin` (default) or `any` (full Unicode text, for user-supplied fonts).
fn parse_charset(name: &str) -> Result<Charset> {
    match name {
        "latin" => Ok(Charset::Latin),
        "any" | "unicode" | "utf8" | "utf-8" => Ok(Charset::Any),
        other => anyhow::bail!("unknown charset {other:?}: expected latin or any"),
    }
}

/// The font book: the bundled Libertine faces, or the faces in `--fonts DIR`.
fn load_book(fonts: Option<PathBuf>) -> Result<FontBook> {
    match fonts {
        Some(dir) => FontBook::from_dir(&dir),
        None => FontBook::bundled(),
    }
}

/// Apply the `--charset` option to a profile (the profile carries the policy;
/// `doc.validate` reads it from `doc.profile`).
fn apply_charset(p: &mut Profile, doc: &mut Document, name: Option<String>) -> Result<()> {
    if let Some(name) = name {
        let charset = parse_charset(&name)?;
        p.charset = charset;
        doc.profile = Some(p.clone());
    }
    Ok(())
}

fn export(args: &[String]) -> Result<()> {
    let mut options = flags(args)?;
    let input = PathBuf::from(options.remove("--input").context("--input is required")?);
    let out = PathBuf::from(options.remove("--out").context("--out is required")?);
    let theme = options.remove("--theme");
    let theme_dir = themes::theme_dir(options.remove("--themes-dir").map(PathBuf::from));
    let mut doc: Document = bundle::read_json(&input)?;
    if let Some(name) = &theme {
        doc = themes::apply_to(&doc, &theme_dir, name)?;
    }
    let mut p = match options.remove("--profile") {
        Some(path) => bundle::read_json(Path::new(&path))?,
        None => doc.profile.clone().unwrap_or_default(),
    };
    if let Some(max) = options.remove("--max-pages") {
        p.max_pages = max.parse()?;
    }
    let charset = options.remove("--charset");
    apply_charset(&mut p, &mut doc, charset)?;
    let fonts = options.remove("--fonts").map(PathBuf::from);
    let checker_option = options.remove("--rattle-checker");
    let assets_dir = options.remove("--assets").map(PathBuf::from);
    ensure!(options.is_empty(), "unknown export options");
    let checker = RattleChecker::load(&resolve_checker(checker_option)?)?;
    let assets = load_assets(&doc, &input, assets_dir)?;
    let book = load_book(fonts)?;
    let plan = resume_layout::layout(&doc, &p, &book)?;
    let staging = bundle::stage(&out)?;
    let result = (|| -> Result<usize> {
        let accepted = resume_proof::accepted_from_layout_owned(doc, p, plan, String::new());
        let pending_check = checker.start_check(
            accepted.document(),
            accepted.profile(),
            &book,
            accepted.plan(),
            &staging,
        )?;
        let mut artifacts = BTreeMap::new();
        let pdf = resume_pdf::emit_with_assets(&accepted, &book, &assets)?;
        artifacts.insert("resume.pdf".into(), digest(&pdf));
        std::fs::write(staging.join("resume.pdf"), &pdf)?;
        // Image assets declared by the document travel in the bundle with
        // their SHA-256 digests (the same digest the decoration declares).
        if !assets.is_empty() {
            std::fs::create_dir(staging.join("assets"))?;
            for (name, bytes) in &assets {
                std::fs::write(staging.join("assets").join(name), bytes)?;
                artifacts.insert(format!("assets/{name}"), digest(bytes));
            }
        }
        let pending_audit = audit::start_pdftotext(&staging.join("resume.pdf"))?;
        artifacts.insert(
            "document.json".into(),
            bundle::write_json(&staging, "document.json", accepted.document())?,
        );
        artifacts.insert(
            "profile.json".into(),
            bundle::write_json(&staging, "profile.json", accepted.profile())?,
        );
        artifacts.insert(
            "plan.json".into(),
            bundle::write_plan_json(&staging, "plan.json", accepted.plan())?,
        );
        std::fs::create_dir(staging.join("fonts"))?;
        let font_hashes = book.hashes();
        for (face, name) in [
            (Face::Regular, "regular"),
            (Face::Bold, "bold"),
            (Face::Italic, "italic"),
        ] {
            std::fs::write(staging.join(format!("fonts/{name}.otf")), book.data(face))?;
            artifacts.insert(
                format!("fonts/{name}.otf"),
                font_hashes[face.index()].clone(),
            );
        }
        let license = include_bytes!("../../../assets/fonts/LICENSE.txt");
        std::fs::write(staging.join("fonts/LICENSE.txt"), license)?;
        artifacts.insert("fonts/LICENSE.txt".into(), digest(license));
        artifacts.insert(
            "fonts.json".into(),
            bundle::write_json(
                &staging,
                "fonts.json",
                &serde_json::json!({
                    "family": "Linux Libertine O",
                    "face_index": 0,
                    "units_per_em": 1000,
                    "faces": ["regular", "bold", "italic"],
                    "sha256": font_hashes,
                    "shaper": "harfrust 0.14.0",
                    "bounds": "ttf-parser 0.25.1; outward rounded, 2 grid units adapter envelope",
                    "features": "HarfRust defaults; smcp=1 for small_caps spans; no c2sc, fallback, or synthetic caps; static faces"
                }),
            )?,
        );
        let cargo_lock = include_bytes!("../../../Cargo.lock");
        std::fs::write(staging.join("Cargo.lock"), cargo_lock)?;
        artifacts.insert("Cargo.lock".into(), digest(cargo_lock));
        for (name, digest) in certificates::write_into(&staging)? {
            artifacts.insert(name, digest);
        }
        let audit = audit::finish_pdf_text(
            pending_audit,
            &pdf,
            accepted.document(),
            accepted.profile(),
            accepted.plan(),
        )?;
        artifacts.insert("pdf-audit.txt".into(), digest(audit.as_bytes()));
        std::fs::write(staging.join("pdf-audit.txt"), audit)?;
        let (rr1_digest, report) = pending_check.finish()?;
        artifacts.insert("layout.rr1".into(), rr1_digest);
        artifacts.insert("proof.log".into(), digest(report.as_bytes()));
        bundle::write_json(
            &staging,
            "manifest.json",
            &bundle::manifest_from_digests(artifacts, accepted.plan(), checker.digest())?,
        )?;
        ensure!(
            !out.exists(),
            "output appeared during export; bundle not replaced"
        );
        let pages = accepted.plan().pages;
        std::fs::rename(&staging, &out)?;
        Ok(pages)
    })();
    if result.is_err() {
        let _ = std::fs::remove_dir_all(&staging);
    }
    let pages = result?;
    println!(
        "Exported {} verified page(s): {}",
        pages,
        out.join("resume.pdf").display()
    );
    Ok(())
}

fn verify(args: &[String]) -> Result<()> {
    let dir = Path::new(&args[0]);
    let mut options = flags(&args[1..])?;
    let fonts = options.remove("--fonts").map(PathBuf::from);
    let checker_option = options.remove("--rattle-checker");
    ensure!(options.is_empty(), "unknown verify options");
    let manifest = bundle::check_manifest(dir)?;
    let checker = RattleChecker::load(&resolve_checker(checker_option)?)?;
    ensure!(
        checker.digest() == manifest.rattle_checker_digest.as_str(),
        "Rattle checker digest differs from bundle"
    );
    let doc: Document = bundle::read_json(&dir.join("document.json"))?;
    let p: Profile = bundle::read_json(&dir.join("profile.json"))?;
    let plan: Plan = bundle::read_json(&dir.join("plan.json"))?;
    let book = load_book(fonts)?;
    ensure!(
        manifest.revision == plan.revision && manifest.pages == plan.pages,
        "bundle revision differs from plan"
    );
    for (face, name) in [
        (Face::Regular, "regular"),
        (Face::Bold, "bold"),
        (Face::Italic, "italic"),
    ] {
        ensure!(
            std::fs::read(dir.join(format!("fonts/{name}.otf")))? == book.data(face),
            "font bytes differ from pinned bundle"
        );
    }
    certificates::verify_dir(dir)?;
    let temporary =
        std::env::temp_dir().join(format!("rattle-resume-verify-{}", std::process::id()));
    std::fs::create_dir_all(&temporary).context("create verification temporary directory")?;
    let result = (|| -> Result<()> {
        let accepted = checker.certify(&doc, &p, &book, &plan, &temporary)?;
        ensure!(
            std::fs::read(dir.join("layout.rr1"))? == std::fs::read(temporary.join("layout.rr1"))?,
            "RR1 evidence differs from the exact encoding of the bundle"
        );
        ensure!(
            std::fs::read_to_string(dir.join("proof.log"))? == accepted.report(),
            "Rattle receipt differs from the replayed check"
        );
        let replay = match manifest.pdf_encoding {
            bundle::PdfEncoding::Absolute => resume_pdf::emit_legacy(&accepted, &book)?,
            bundle::PdfEncoding::Compact => resume_pdf::emit_compact(&accepted, &book)?,
            bundle::PdfEncoding::Fast => resume_pdf::emit(&accepted, &book)?,
        };
        let pdf_bytes = std::fs::read(dir.join("resume.pdf"))?;
        ensure!(
            replay == pdf_bytes,
            "PDF bytes differ from deterministic accepted-plan replay"
        );
        audit::audit_pdf(&dir.join("resume.pdf"), &pdf_bytes, &doc, &p, &plan)?;
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(&temporary);
    result?;
    println!("Verified bundle: {}", dir.display());
    Ok(())
}

fn export_rattle(args: &[String]) -> Result<()> {
    let mut options = flags(args)?;
    let input = PathBuf::from(options.remove("--input").context("--input is required")?);
    let out = PathBuf::from(options.remove("--out").context("--out is required")?);
    let theme = options.remove("--theme");
    let theme_dir = themes::theme_dir(options.remove("--themes-dir").map(PathBuf::from));
    let mut doc: Document = bundle::read_json(&input)?;
    if let Some(name) = &theme {
        doc = themes::apply_to(&doc, &theme_dir, name)?;
    }
    let mut p = match options.remove("--profile") {
        Some(path) => bundle::read_json(Path::new(&path))?,
        None => doc.profile.clone().unwrap_or_default(),
    };
    if let Some(max) = options.remove("--max-pages") {
        p.max_pages = max.parse()?;
    }
    let charset = options.remove("--charset");
    apply_charset(&mut p, &mut doc, charset)?;
    let fonts = options.remove("--fonts").map(PathBuf::from);
    ensure!(options.is_empty(), "unknown export-rattle options");
    let book = load_book(fonts)?;
    let plan = resume_layout::layout(&doc, &p, &book)?;
    let bytes = resume_proof::encode_rattle(&doc, &p, &book, &plan)?;
    std::fs::write(&out, &bytes)?;
    println!(
        "Exported RR1 ({} bytes, {} page(s)): {}",
        bytes.len(),
        plan.pages,
        out.display()
    );
    Ok(())
}

/// Load the asset bytes an image decoration declares.
///
/// `assets_dir` defaults to `assets/` next to the input document. Each asset
/// name must be a plain file name (validated when the document is validated);
/// the bytes are only used if their SHA-256 equals the declared digest.
fn load_assets(
    doc: &Document,
    input: &Path,
    explicit_dir: Option<PathBuf>,
) -> Result<std::collections::HashMap<String, Vec<u8>>> {
    let mut assets = std::collections::HashMap::new();
    let dir = explicit_dir.unwrap_or_else(|| {
        input
            .parent()
            .map(|p| p.join("assets"))
            .unwrap_or_else(|| PathBuf::from("assets"))
    });
    for d in &doc.decorations {
        if let RegionDecoration::Image { asset, sha256, .. } = d {
            let path = dir.join(asset);
            let bytes = std::fs::read(&path)
                .with_context(|| format!("read image asset {}", path.display()))?;
            ensure!(
                resume_model::digest(&bytes) == *sha256,
                "image asset {} digest differs from its declaration",
                asset
            );
            assets.insert(asset.clone(), bytes);
        }
    }
    Ok(assets)
}

fn export_pdf(args: &[String]) -> Result<()> {
    let mut options = flags(args)?;
    let input = PathBuf::from(options.remove("--input").context("--input is required")?);
    let out = PathBuf::from(options.remove("--out").context("--out is required")?);
    let assets_dir = options.remove("--assets").map(PathBuf::from);
    let theme = options.remove("--theme");
    let theme_dir = themes::theme_dir(options.remove("--themes-dir").map(PathBuf::from));
    let mut doc: Document = bundle::read_json(&input)?;
    if let Some(name) = &theme {
        doc = themes::apply_to(&doc, &theme_dir, name)?;
    }
    let mut p = match options.remove("--profile") {
        Some(path) => bundle::read_json(Path::new(&path))?,
        None => doc.profile.clone().unwrap_or_default(),
    };
    if let Some(max) = options.remove("--max-pages") {
        p.max_pages = max.parse()?;
    }
    let charset = options.remove("--charset");
    apply_charset(&mut p, &mut doc, charset)?;
    let fonts = options.remove("--fonts").map(PathBuf::from);
    ensure!(options.is_empty(), "unknown export-pdf options");
    let assets = load_assets(&doc, &input, assets_dir)?;
    let book = load_book(fonts)?;
    let plan = resume_layout::layout(&doc, &p, &book)?;
    let accepted = resume_proof::accepted_from_layout_owned(doc, p, plan, String::new());
    let pages = accepted.plan().pages;
    let bytes = resume_pdf::emit_with_assets(&accepted, &book, &assets)?;
    std::fs::write(&out, &bytes)?;
    println!(
        "Exported PDF ({} bytes, {} page(s)): {}",
        bytes.len(),
        pages,
        out.display()
    );
    Ok(())
}

fn audit_pdf(args: &[String]) -> Result<()> {
    let mut options = flags(args)?;
    let input = PathBuf::from(options.remove("--input").context("--input is required")?);
    let pdf = PathBuf::from(options.remove("--pdf").context("--pdf is required")?);
    let mut doc: Document = bundle::read_json(&input)?;
    let mut p = match options.remove("--profile") {
        Some(path) => bundle::read_json(Path::new(&path))?,
        None => doc.profile.clone().unwrap_or_default(),
    };
    if let Some(max) = options.remove("--max-pages") {
        p.max_pages = max.parse()?;
    }
    let charset = options.remove("--charset");
    apply_charset(&mut p, &mut doc, charset)?;
    let fonts = options.remove("--fonts").map(PathBuf::from);
    ensure!(options.is_empty(), "unknown audit-pdf options");
    let book = load_book(fonts)?;
    let plan = resume_layout::layout(&doc, &p, &book)?;
    let accepted = resume_proof::accepted_from_layout_owned(doc, p, plan, String::new());
    let bytes = std::fs::read(&pdf)?;
    let report = audit::audit_pdf(
        &pdf,
        &bytes,
        accepted.document(),
        accepted.profile(),
        accepted.plan(),
    )?;
    let order = resume_proof::predicates::column_order_valid(accepted.plan())?;
    let flow = resume_proof::predicates::flow_valid(
        accepted.document(),
        accepted.profile(),
        accepted.plan(),
    )?;
    print!("{report}");
    println!(
        "column_order_valid={} flow_valid={}",
        if order { "true" } else { "false" },
        if flow { "true" } else { "false" }
    );
    if !order || !flow {
        anyhow::bail!("region predicate rejected the plan");
    }
    Ok(())
}

fn ats_cmd(args: &[String]) -> Result<()> {
    let mut options = flags(args)?;
    let input = PathBuf::from(options.remove("--input").context("--input is required")?);
    let pdf = options.remove("--pdf").map(PathBuf::from);
    let theme = options.remove("--theme");
    let theme_dir = themes::theme_dir(options.remove("--themes-dir").map(PathBuf::from));
    let out = options.remove("--out").map(PathBuf::from);
    let mut doc: Document = bundle::read_json(&input)?;
    if let Some(name) = &theme {
        doc = themes::apply_to(&doc, &theme_dir, name)?;
    }
    let mut p = match options.remove("--profile") {
        Some(path) => bundle::read_json(Path::new(&path))?,
        None => doc.profile.clone().unwrap_or_default(),
    };
    if let Some(max) = options.remove("--max-pages") {
        p.max_pages = max.parse()?;
    }
    let charset = options.remove("--charset");
    apply_charset(&mut p, &mut doc, charset)?;
    let fonts = options.remove("--fonts").map(PathBuf::from);
    ensure!(options.is_empty(), "unknown ats options");
    let book = load_book(fonts)?;
    let plan = resume_layout::layout(&doc, &p, &book)?;
    let report = ats::report(&doc, &p, &plan, pdf.as_deref())?;
    let text = serde_json::to_string_pretty(&report)?;
    match out {
        Some(path) => {
            std::fs::write(&path, text + "\n")?;
            println!("ATS report: {}", path.display());
        }
        None => println!("{text}"),
    }
    Ok(())
}

fn export_docx(args: &[String]) -> Result<()> {
    let mut options = flags(args)?;
    let input = PathBuf::from(options.remove("--input").context("--input is required")?);
    let out = PathBuf::from(options.remove("--out").context("--out is required")?);
    let theme = options.remove("--theme");
    let theme_dir = themes::theme_dir(options.remove("--themes-dir").map(PathBuf::from));
    let mut doc: Document = bundle::read_json(&input)?;
    if let Some(name) = &theme {
        doc = themes::apply_to(&doc, &theme_dir, name)?;
    }
    let mut p = match options.remove("--profile") {
        Some(path) => bundle::read_json(Path::new(&path))?,
        None => doc.profile.clone().unwrap_or_default(),
    };
    if let Some(max) = options.remove("--max-pages") {
        p.max_pages = max.parse()?;
    }
    let charset = options.remove("--charset");
    apply_charset(&mut p, &mut doc, charset)?;
    ensure!(options.is_empty(), "unknown export-docx options");
    doc.validate()?;
    p.validate()?;
    let bytes = docx::emit(&doc, &p)?;
    std::fs::write(&out, &bytes)?;
    println!("Exported DOCX ({} bytes): {}", bytes.len(), out.display());
    Ok(())
}

fn import_jsonresume(args: &[String]) -> Result<()> {
    let mut options = flags(args)?;
    let input = PathBuf::from(options.remove("--input").context("--input is required")?);
    let out = PathBuf::from(options.remove("--out").context("--out is required")?);
    let warnings_path = options.remove("--warnings").map(PathBuf::from);
    let theme = options.remove("--theme");
    let theme_dir = themes::theme_dir(options.remove("--themes-dir").map(PathBuf::from));
    let profile = options.remove("--profile");
    let charset = options.remove("--charset");
    ensure!(options.is_empty(), "unknown import-jsonresume options");
    let imported_charset = match &charset {
        Some(name) => Some(parse_charset(name)?),
        None => None,
    };
    if let Some(charset) = imported_charset {
        jsonresume::set_charset(charset);
    }
    let bytes = std::fs::read(&input).with_context(|| format!("read {}", input.display()))?;
    let value: serde_json::Value =
        serde_json::from_slice(&bytes).with_context(|| format!("parse {}", input.display()))?;
    let (mut doc, warnings) = jsonresume::import(&value)?;
    if let Some(path) = profile {
        doc.profile = Some(bundle::read_json(Path::new(&path))?);
    }
    if let Some(charset) = imported_charset {
        let mut p = doc.profile.clone().unwrap_or_default();
        p.charset = charset;
        doc.profile = Some(p);
    }
    if let Some(name) = &theme {
        doc = themes::apply_to(&doc, &theme_dir, name)?;
    }
    doc.validate()?;
    let mut text = serde_json::to_string_pretty(&doc)?;
    text.push('\n');
    std::fs::write(&out, &text)?;
    println!("Imported document: {}", out.display());
    for w in &warnings {
        eprintln!("warning: {w}");
    }
    match warnings_path {
        Some(path) => {
            let mut json = serde_json::to_string_pretty(&serde_json::json!({ "warnings": warnings }))?;
            json.push('\n');
            std::fs::write(&path, json)?;
            println!("Warnings: {}", path.display());
        }
        None => {}
    }
    Ok(())
}

fn import_text(args: &[String]) -> Result<()> {
    let mut options = flags(args)?;
    let input = PathBuf::from(options.remove("--input").context("--input is required")?);
    let out = PathBuf::from(options.remove("--out").context("--out is required")?);
    let warnings_path = options.remove("--warnings").map(PathBuf::from);
    let theme = options.remove("--theme");
    let theme_dir = themes::theme_dir(options.remove("--themes-dir").map(PathBuf::from));
    let profile = options.remove("--profile");
    let charset = options.remove("--charset");
    ensure!(options.is_empty(), "unknown import-text options");
    let imported_charset = match &charset {
        Some(name) => Some(parse_charset(name)?),
        None => None,
    };
    if let Some(charset) = imported_charset {
        textimport::set_charset(charset);
    }
    let (mut doc, warnings) = textimport::import(&input)?;
    if let Some(path) = profile {
        doc.profile = Some(bundle::read_json(Path::new(&path))?);
    }
    if let Some(charset) = imported_charset {
        let mut p = doc.profile.clone().unwrap_or_default();
        p.charset = charset;
        doc.profile = Some(p);
    }
    if let Some(name) = &theme {
        doc = themes::apply_to(&doc, &theme_dir, name)?;
    }
    doc.validate()?;
    let mut text = serde_json::to_string_pretty(&doc)?;
    text.push('\n');
    std::fs::write(&out, &text)?;
    println!("Imported document: {}", out.display());
    for w in &warnings {
        eprintln!("warning: {w}");
    }
    if let Some(path) = warnings_path {
        let mut json = serde_json::to_string_pretty(&serde_json::json!({ "warnings": warnings }))?;
        json.push('\n');
        std::fs::write(&path, json)?;
        println!("Warnings: {}", path.display());
    }
    Ok(())
}

fn export_jsonresume(args: &[String]) -> Result<()> {
    let mut options = flags(args)?;
    let input = PathBuf::from(options.remove("--input").context("--input is required")?);
    let out = PathBuf::from(options.remove("--out").context("--out is required")?);
    ensure!(options.is_empty(), "unknown export-jsonresume options");
    let doc: Document = bundle::read_json(&input)?;
    doc.validate()?;
    let value = jsonresume::export(&doc);
    let mut text = serde_json::to_string_pretty(&value)?;
    text.push('\n');
    std::fs::write(&out, &text)?;
    println!("Exported JSON Resume: {}", out.display());
    Ok(())
}

fn fonts_cmd(args: &[String]) -> Result<()> {
    let mut options = flags(args)?;
    let fonts = options.remove("--fonts").map(PathBuf::from);
    let input = options.remove("--input").map(PathBuf::from);
    ensure!(options.is_empty(), "unknown fonts options");
    let book = load_book(fonts)?;
    let mut report = serde_json::json!({
        "schema": 1,
        "source": book.source(),
        "family": book.family(),
        "faces": [
            {"face": "regular", "sha256": book.hash(Face::Regular)},
            {"face": "bold", "sha256": book.hash(Face::Bold)},
            {"face": "italic", "sha256": book.hash(Face::Italic)},
        ],
    });
    if let Some(input) = input {
        let doc: Document = bundle::read_json(&input)?;
        // Every character of the document's text, header and right/label
        // fields: the font-coverage diagnostic lists what the faces lack.
        let mut text = String::new();
        for cell in &doc.header {
            for line in &cell.lines {
                text.push_str(&resume_model::text(line));
            }
        }
        for b in &doc.blocks {
            text.push_str(&resume_model::text(&b.spans));
            text.push_str(&resume_model::text(&b.right));
            text.push_str(&resume_model::text(&b.label));
        }
        let mut missing = vec![];
        for (name, face) in [
            ("regular", Face::Regular),
            ("bold", Face::Bold),
            ("italic", Face::Italic),
        ] {
            let chars = book.missing_chars(face, &text);
            if !chars.is_empty() {
                missing.push(serde_json::json!({
                    "face": name,
                    "missing": chars.iter().map(|c| format!("U+{:04X}", *c as u32)).collect::<Vec<_>>(),
                }));
            }
        }
        report["missing_glyphs"] = serde_json::Value::Array(missing);
        report["charset"] = serde_json::json!(doc
            .profile
            .as_ref()
            .map(|p| p.charset)
            .unwrap_or_default());
    }
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(())
}

fn themes_cmd(args: &[String]) -> Result<()> {
    let mut options = flags(args)?;
    let dir = themes::theme_dir(options.remove("--themes-dir").map(PathBuf::from));
    ensure!(options.is_empty(), "unknown themes options");
    themes::print_list(&dir)
}

fn check(args: &[String]) -> Result<()> {
    let mut options = flags(args)?;
    let rr1 = PathBuf::from(options.remove("--input").context("--input is required")?);
    let checker_option = options.remove("--rattle-checker");
    ensure!(options.is_empty(), "unknown check options");
    let checker = resolve_checker(checker_option)?;
    let verdict = resume_proof::run_rattle_check(&checker, &rr1)?;
    println!("checker_verdict={}", if verdict { "true" } else { "false" });
    if verdict {
        Ok(())
    } else {
        anyhow::bail!("the proved checker rejected the layout")
    }
}

fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("export") => export(&args[1..]),
        Some("export-rattle") => export_rattle(&args[1..]),
        Some("export-pdf") => export_pdf(&args[1..]),
        Some("verify") if args.len() >= 2 => verify(&args[1..]),
        Some("check") => check(&args[1..]),
        Some("audit-pdf") => audit_pdf(&args[1..]),
        Some("ats") => ats_cmd(&args[1..]),
        Some("export-docx") => export_docx(&args[1..]),
        Some("import-jsonresume") => import_jsonresume(&args[1..]),
        Some("import-text") => import_text(&args[1..]),
        Some("export-jsonresume") => export_jsonresume(&args[1..]),
        Some("themes") => themes_cmd(&args[1..]),
        Some("fonts") => fonts_cmd(&args[1..]),
        Some("profile") if args.len() == 1 => {
            println!(
                "{}",
                serde_json::to_string_pretty(&Profile::default()).unwrap()
            );
            Ok(())
        }
        Some("--version") | Some("-V") | Some("version") if args.len() == 1 => {
            println!("rattle-resume {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Some("--help") | Some("help") | None => {
            println!(
                "rattle-resume export --input DOC.json --out NEW_BUNDLE --rattle-checker PATH [--profile PROFILE.json] [--max-pages N]\n\
                 rattle-resume export-rattle --input DOC.json --out FILE.rr1 [--profile PROFILE.json] [--max-pages N]\n\
                 rattle-resume export-pdf --input DOC.json --out FILE.pdf [--profile PROFILE.json] [--max-pages N] [--assets DIR]\n\
                 rattle-resume export ... [--theme NAME] [--assets DIR]\n\
                 rattle-resume verify BUNDLE --rattle-checker PATH\n\
                 rattle-resume check --input FILE.rr1 --rattle-checker PATH\n\
                 rattle-resume audit-pdf --input DOC.json --pdf FILE.pdf [--profile PROFILE.json] [--max-pages N]\n\
                 rattle-resume ats --input DOC.json [--pdf FILE.pdf] [--profile PROFILE.json] [--theme NAME] [--out REPORT.json]\n\
                 rattle-resume export-docx --input DOC.json --out FILE.docx [--profile PROFILE.json] [--theme NAME]\n\
                 rattle-resume import-jsonresume --input RESUME.json --out DOC.json [--profile PROFILE.json] [--theme NAME] [--warnings WARNINGS.json]\n\
                 rattle-resume export-jsonresume --input DOC.json --out RESUME.json\n\
                 rattle-resume import-text --input FILE.md|.txt|.pdf|.docx --out DOC.json [--warnings WARNINGS.json]\n\
                 rattle-resume themes [--themes-dir DIR]\n\
                 rattle-resume fonts [--input DOC.json] [--fonts DIR]\n\
                 Layout commands accept --charset latin|any and --fonts DIR.\n\
                 export/export-pdf/export-rattle accept --theme NAME [--themes-dir DIR]\n\
                 rattle-resume profile\n\
                 rattle-resume --version\n\n\
                 Export requires Poppler pdftotext and a proved Rattle checker executable.\n\
                 Set RATTLE_CHECKER instead of passing --rattle-checker. Coordinates are integer 1/4096 PDF points."
            );
            Ok(())
        }
        _ => Err(anyhow::anyhow!("unknown command; run rattle-resume --help")),
    };
    if let Err(error) = result {
        eprintln!("error: {error:#}");
        std::process::exit(1);
    }
}
