mod audit;
mod bundle;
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

fn export(args: &[String]) -> Result<()> {
    let mut options = flags(args)?;
    let input = PathBuf::from(options.remove("--input").context("--input is required")?);
    let out = PathBuf::from(options.remove("--out").context("--out is required")?);
    let doc: Document = bundle::read_json(&input)?;
    let mut p = match options.remove("--profile") {
        Some(path) => bundle::read_json(Path::new(&path))?,
        None => doc.profile.clone().unwrap_or_default(),
    };
    if let Some(max) = options.remove("--max-pages") {
        p.max_pages = max.parse()?;
    }
    let checker_option = options.remove("--rattle-checker");
    let pdf_emitter = match options.remove("--rattle-pdf-emitter") {
        Some(path) => Some(PathBuf::from(path)),
        None => std::env::var_os("RATTLE_PDF_EMITTER").map(PathBuf::from),
    };
    ensure!(options.is_empty(), "unknown export options");
    let checker = RattleChecker::load(&resolve_checker(checker_option)?)?;
    let pdf_emitter_digest = match &pdf_emitter {
        Some(path) => {
            Some(digest(&std::fs::read(path).with_context(|| {
                format!("read Rattle PDF emitter {}", path.display())
            })?))
        }
        None => None,
    };
    let book = FontBook::bundled()?;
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
        let pdf = match &pdf_emitter {
            Some(path) => resume_pdf::run_rattle_pdf_emitter(
                path,
                accepted.plan(),
                accepted.profile(),
                &book,
            )?,
            None => resume_pdf::emit(&accepted, &book)?,
        };
        artifacts.insert("resume.pdf".into(), digest(&pdf));
        std::fs::write(staging.join("resume.pdf"), &pdf)?;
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
        let audit = audit::audit_pdf(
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
            &bundle::manifest_from_digests(
                artifacts,
                accepted.plan(),
                checker.digest(),
                pdf_emitter_digest.as_deref(),
            )?,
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
    let checker_option = options.remove("--rattle-checker");
    let pdf_emitter = match options.remove("--rattle-pdf-emitter") {
        Some(path) => Some(PathBuf::from(path)),
        None => std::env::var_os("RATTLE_PDF_EMITTER").map(PathBuf::from),
    };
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
    let book = FontBook::bundled()?;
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
        let replay = match (&manifest.rattle_pdf_emitter_digest, &pdf_emitter) {
            (Some(expected), Some(path)) => {
                let bytes = std::fs::read(path)
                    .with_context(|| format!("read Rattle PDF emitter {}", path.display()))?;
                ensure!(
                    digest(&bytes) == *expected,
                    "Rattle PDF emitter digest differs from bundle"
                );
                resume_pdf::run_rattle_pdf_emitter(path, &plan, &p, &book)?
            }
            (Some(_), None) => {
                anyhow::bail!("Rattle PDF bundle requires --rattle-pdf-emitter PATH")
            }
            (None, Some(_)) => {
                anyhow::bail!("bundle was not created with a Rattle PDF emitter")
            }
            (None, None) => match manifest.pdf_encoding {
                bundle::PdfEncoding::Absolute => resume_pdf::emit_legacy(&accepted, &book)?,
                bundle::PdfEncoding::Compact => resume_pdf::emit_compact(&accepted, &book)?,
                bundle::PdfEncoding::Fast => resume_pdf::emit(&accepted, &book)?,
            },
        };
        let pdf_bytes = std::fs::read(dir.join("resume.pdf"))?;
        ensure!(
            replay == pdf_bytes,
            "PDF bytes differ from deterministic accepted-plan replay"
        );
        audit::audit_pdf(&pdf_bytes, &doc, &p, &plan)?;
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
    let doc: Document = bundle::read_json(&input)?;
    let mut p = match options.remove("--profile") {
        Some(path) => bundle::read_json(Path::new(&path))?,
        None => doc.profile.clone().unwrap_or_default(),
    };
    if let Some(max) = options.remove("--max-pages") {
        p.max_pages = max.parse()?;
    }
    ensure!(options.is_empty(), "unknown export-rattle options");
    let book = FontBook::bundled()?;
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

fn export_pdf(args: &[String]) -> Result<()> {
    let mut options = flags(args)?;
    let input = PathBuf::from(options.remove("--input").context("--input is required")?);
    let out = PathBuf::from(options.remove("--out").context("--out is required")?);
    let doc: Document = bundle::read_json(&input)?;
    let mut p = match options.remove("--profile") {
        Some(path) => bundle::read_json(Path::new(&path))?,
        None => doc.profile.clone().unwrap_or_default(),
    };
    if let Some(max) = options.remove("--max-pages") {
        p.max_pages = max.parse()?;
    }
    let pdf_emitter = match options.remove("--rattle-pdf-emitter") {
        Some(path) => Some(PathBuf::from(path)),
        None => std::env::var_os("RATTLE_PDF_EMITTER").map(PathBuf::from),
    };
    ensure!(options.is_empty(), "unknown export-pdf options");
    let book = FontBook::bundled()?;
    let plan = resume_layout::layout(&doc, &p, &book)?;
    let accepted = resume_proof::accepted_from_layout_owned(doc, p, plan, String::new());
    let pages = accepted.plan().pages;
    let bytes = match &pdf_emitter {
        Some(path) => {
            resume_pdf::run_rattle_pdf_emitter(path, accepted.plan(), accepted.profile(), &book)?
        }
        None => resume_pdf::emit(&accepted, &book)?,
    };
    std::fs::write(&out, &bytes)?;
    println!(
        "Exported PDF ({} bytes, {} page(s)): {}",
        bytes.len(),
        pages,
        out.display()
    );
    Ok(())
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
        Some("profile") if args.len() == 1 => {
            println!(
                "{}",
                serde_json::to_string_pretty(&Profile::default()).unwrap()
            );
            Ok(())
        }
        Some("--help") | Some("help") | None => {
            println!(
                "rattle-resume export --input DOC.json --out NEW_BUNDLE --rattle-checker PATH [--rattle-pdf-emitter PATH] [--profile PROFILE.json] [--max-pages N]\n\
                 rattle-resume export-rattle --input DOC.json --out FILE.rr1 [--profile PROFILE.json] [--max-pages N]\n\
                 rattle-resume export-pdf --input DOC.json --out FILE.pdf [--rattle-pdf-emitter PATH] [--profile PROFILE.json] [--max-pages N]\n\
                 rattle-resume verify BUNDLE --rattle-checker PATH [--rattle-pdf-emitter PATH]\n\
                 rattle-resume check --input FILE.rr1 --rattle-checker PATH\n\
                 rattle-resume profile\n\n\
                 Export requires a proved Rattle checker executable.\n\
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
