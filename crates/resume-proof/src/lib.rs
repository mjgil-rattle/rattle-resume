//! Layout evidence validation and the proved Rattle checker gate.
pub mod predicates;
mod rattle;
use anyhow::{ensure, Context, Result};
pub use rattle::{
    encode_rattle, encode_rattle_regions, run_rattle_check, PendingCheck, RattleChecker,
};
use resume_fonts::FontBook;
use resume_layout::slice_spans;
use resume_model::*;

fn validate_runs(
    actual: &[Run],
    expected: &[Span],
    size: i64,
    book: &FontBook,
    x: i64,
    y: i64,
) -> Result<()> {
    ensure!(
        actual == book.runs(expected, size, x, y)?,
        "shaped text/styles/links/positions do not match source"
    );
    Ok(())
}

fn validate_evidence(doc: &Document, p: &Profile, book: &FontBook, plan: &Plan) -> Result<()> {
    doc.validate()?;
    p.validate()?;
    let fonts = book.hashes();
    ensure!(
        plan.schema == SCHEMA && plan.revision == revision(doc, p, &fonts)? && plan.fonts == fonts,
        "stale schema, input revision, or font bundle"
    );
    ensure!(
        plan.blocks.len() == doc.blocks.len(),
        "missing or duplicated blocks"
    );
    for b in &plan.blocks {
        ensure!(
            b.page < plan.pages
                && b.repeat_pages
                    .iter()
                    .all(|page| *page < plan.pages && *page != b.page),
            "{}: repeated page out of range",
            b.id
        );
    }
    for (spec, b) in doc.blocks.iter().zip(&plan.blocks) {
        let size = if spec.kind == Kind::Section {
            p.heading_size
        } else {
            p.body_size
        };
        let body = text(&spec.spans);
        for l in &b.lines {
            ensure!(
                l.start <= l.end
                    && l.end <= body.len()
                    && body.is_char_boundary(l.start)
                    && body.is_char_boundary(l.end),
                "invalid source range in {}",
                b.id
            );
            validate_runs(
                &l.runs,
                &slice_spans(&spec.spans, l.start, l.end),
                size,
                book,
                l.origin_x,
                l.baseline,
            )?;
        }
        let first = b.lines.first().context("empty block lines")?;
        if !b.prefix.is_empty() {
            validate_runs(
                &b.prefix,
                &spec.label,
                size,
                book,
                b.prefix[0].x,
                first.baseline,
            )?;
        }
        if !b.right.is_empty() {
            validate_runs(
                &b.right,
                &spec.right,
                size,
                book,
                b.right[0].x,
                first.baseline,
            )?;
        }
        ensure!(
            b.markers.iter().all(|d| d.circle) && b.rules.iter().all(|d| !d.circle),
            "invalid decoration type"
        );
    }
    for h in &plan.header {
        let spec = doc
            .header
            .get(h.cell)
            .and_then(|c| c.lines.get(h.line))
            .context("unknown header cell/line")?;
        let first = h.runs.first().context("empty header line")?;
        let size = if h.cell == 1 && h.line == 0 {
            p.heading_size + pt(4)
        } else {
            p.body_size
        };
        validate_runs(&h.runs, spec, size, book, first.x, first.y)?;
    }
    Ok(())
}

/// A layout plan that has been accepted by the proved checker.
#[derive(Debug)]
pub struct AcceptedPlan {
    document: Document,
    profile: Profile,
    plan: Plan,
    report: String,
    rr1_digest: Option<String>,
}

impl AcceptedPlan {
    pub(crate) fn new(document: Document, profile: Profile, plan: Plan, report: String) -> Self {
        Self {
            document,
            profile,
            plan,
            report,
            rr1_digest: None,
        }
    }
    pub(crate) fn with_rr1_digest(mut self, digest: String) -> Self {
        self.rr1_digest = Some(digest);
        self
    }
    pub fn rr1_digest(&self) -> Option<&str> {
        self.rr1_digest.as_deref()
    }
    pub fn document(&self) -> &Document {
        &self.document
    }
    pub fn profile(&self) -> &Profile {
        &self.profile
    }
    pub fn plan(&self) -> &Plan {
        &self.plan
    }
    pub fn report(&self) -> &str {
        &self.report
    }
}

/// Create an accepted plan backed by a caller-supplied checker executable.
/// This exists for tests and embedders that have already run the checker.
#[doc(hidden)]
pub fn accepted_from_evidence(
    doc: &Document,
    p: &Profile,
    book: &FontBook,
    plan: &Plan,
    report: String,
) -> Result<AcceptedPlan> {
    validate_evidence(doc, p, book, plan)?;
    Ok(AcceptedPlan::new(
        doc.clone(),
        p.clone(),
        plan.clone(),
        report,
    ))
}

/// Wrap a plan that was just produced in-process by `resume_layout::layout`.
/// Fresh exports rely on the external checker for acceptance and skip the
/// redundant in-process evidence re-walk.
#[doc(hidden)]
pub fn accepted_from_layout(
    doc: &Document,
    p: &Profile,
    plan: &Plan,
    report: String,
) -> AcceptedPlan {
    AcceptedPlan::new(doc.clone(), p.clone(), plan.clone(), report)
}

/// Wrap a freshly laid-out plan by taking ownership of it, avoiding a full
/// document/plan clone on fresh export paths.
#[doc(hidden)]
pub fn accepted_from_layout_owned(
    doc: Document,
    p: Profile,
    plan: Plan,
    report: String,
) -> AcceptedPlan {
    AcceptedPlan::new(doc, p, plan, report)
}

/// Validate the evidence chain for `plan` without running the external checker.
pub fn validate_plan(doc: &Document, p: &Profile, book: &FontBook, plan: &Plan) -> Result<()> {
    validate_evidence(doc, p, book, plan)
}
