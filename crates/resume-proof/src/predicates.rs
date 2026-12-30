//! Evaluators for the schema-v2 region predicates.
//!
//! The predicate definitions come from the single shared IR
//! (`proofs/ir/predicates.json`); the same clauses are emitted into Z3
//! obligations (`proofs/obligations/*.json`) and AnTT specs
//! (`proofs/specs/*.antt`). This module only *evaluates* the IR: no predicate
//! body is written by hand here.

use anyhow::{bail, ensure, Context, Result};
use resume_model::*;
use std::collections::BTreeMap;

/// The shared predicate IR, compiled into the checker.
pub const IR_JSON: &str = include_str!("../../../proofs/ir/predicates.json");

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    Int(i64),
    Bool(bool),
}

/// A parsed S-expression of the IR expression language.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Expr {
    Int(i64),
    Bool(bool),
    Field(String),
    Call(String, Vec<Expr>),
}

fn tokenize(text: &str) -> Vec<String> {
    text.replace('(', " ( ")
        .replace(')', " ) ")
        .split_whitespace()
        .map(str::to_string)
        .collect()
}

fn parse_atom(tok: &str) -> Expr {
    if let Ok(n) = tok.parse::<i64>() {
        return Expr::Int(n);
    }
    match tok {
        "true" => Expr::Bool(true),
        "false" => Expr::Bool(false),
        _ => Expr::Field(tok.to_string()),
    }
}

/// Parse one IR expression: `(op arg...)`, an atom, or a field name.
pub fn parse(text: &str) -> Result<Expr> {
    let tokens = tokenize(text);
    let mut pos = 0usize;
    fn item(tokens: &[String], pos: &mut usize) -> Result<Expr> {
        let tok = tokens.get(*pos).context("unexpected end of expression")?;
        *pos += 1;
        if tok == "(" {
            let head = tokens.get(*pos).context("missing operator")?.clone();
            *pos += 1;
            let mut args = vec![];
            while tokens.get(*pos).map(String::as_str) != Some(")") {
                args.push(item(tokens, pos)?);
            }
            *pos += 1;
            Ok(Expr::Call(head, args))
        } else if tok == ")" {
            bail!("unexpected )")
        } else {
            Ok(parse_atom(tok))
        }
    }
    let out = item(&tokens, &mut pos)?;
    ensure!(pos == tokens.len(), "trailing tokens in IR expression");
    Ok(out)
}

fn eval_int(expr: &Expr, env: &BTreeMap<&str, i64>) -> Result<i64> {
    match expr {
        Expr::Int(n) => Ok(*n),
        Expr::Field(name) => env
            .get(name.as_str())
            .copied()
            .with_context(|| format!("unbound field {name}")),
        Expr::Call(op, args) => {
            ensure!(args.len() == 2, "{op} takes two arguments");
            let a = eval_int(&args[0], env)?;
            let b = eval_int(&args[1], env)?;
            Ok(match op.as_str() {
                "+" => a + b,
                "-" => a - b,
                "*" => a * b,
                _ => bail!("{op} is not an integer operator"),
            })
        }
        other => bail!("not an integer expression: {other:?}"),
    }
}

fn eval_bool(expr: &Expr, env: &BTreeMap<&str, i64>, bools: &BTreeMap<&str, bool>) -> Result<bool> {
    match expr {
        Expr::Bool(b) => Ok(*b),
        Expr::Field(name) => bools
            .get(name.as_str())
            .copied()
            .with_context(|| format!("unbound boolean field {name}")),
        Expr::Call(op, args) => match op.as_str() {
            "and" => {
                for a in args {
                    if !eval_bool(a, env, bools)? {
                        return Ok(false);
                    }
                }
                Ok(true)
            }
            "or" => {
                for a in args {
                    if eval_bool(a, env, bools)? {
                        return Ok(true);
                    }
                }
                Ok(false)
            }
            "not" => {
                ensure!(args.len() == 1, "not takes one argument");
                Ok(!eval_bool(&args[0], env, bools)?)
            }
            "=>" => {
                ensure!(args.len() == 2, "=> takes two arguments");
                Ok(!eval_bool(&args[0], env, bools)? || eval_bool(&args[1], env, bools)?)
            }
            "<=" | "<" | ">=" | ">" | "=" => {
                ensure!(args.len() == 2, "{op} takes two arguments");
                let a = eval_int(&args[0], env)?;
                let b = eval_int(&args[1], env)?;
                Ok(match op.as_str() {
                    "<=" => a <= b,
                    "<" => a < b,
                    ">=" => a >= b,
                    ">" => a > b,
                    _ => a == b,
                })
            }
            other => bail!("unknown boolean operator {other}"),
        },
        other => bail!("not a boolean expression: {other:?}"),
    }
}

/// The predicate definitions loaded from the shared IR.
pub struct Predicates {
    by_name: BTreeMap<String, Vec<Expr>>,
}

impl Predicates {
    /// Parse `proofs/ir/predicates.json`.
    pub fn load() -> Result<Self> {
        let ir: serde_json::Value = serde_json::from_str(IR_JSON)?;
        let list = ir["predicates"]
            .as_array()
            .context("IR has no predicates")?;
        let mut by_name = BTreeMap::new();
        for pred in list {
            let name = pred["name"].as_str().context("predicate without name")?;
            let clauses = pred["clauses"]
                .as_array()
                .context("predicate without clauses")?;
            let mut exprs = vec![];
            for clause in clauses {
                let text = clause["expr"].as_str().context("clause without expr")?;
                exprs.push(parse(text)?);
            }
            by_name.insert(name.to_string(), exprs);
        }
        Ok(Self { by_name })
    }

    /// Evaluate every clause of `name` under `ints`/`bools`.
    pub fn holds(
        &self,
        name: &str,
        ints: &BTreeMap<&str, i64>,
        bools: &BTreeMap<&str, bool>,
    ) -> Result<bool> {
        let clauses = self
            .by_name
            .get(name)
            .with_context(|| format!("predicate {name} missing from IR"))?;
        for clause in clauses {
            if !eval_bool(clause, ints, bools)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    pub fn names(&self) -> Vec<&str> {
        self.by_name.keys().map(String::as_str).collect()
    }
}

fn predicates() -> Result<Predicates> {
    Predicates::load()
}

/// The reading sequence of the plan: page-major, then left-to-right, then
/// top-to-bottom, skipping a block after its first appearance (a synchronized
/// sidebar repeats on later pages without changing the order).
pub fn reading_sequence(plan: &Plan) -> Vec<usize> {
    let mut seen = vec![false; plan.blocks.len()];
    let mut out = vec![];
    for page in 0..plan.pages {
        let mut on_page: Vec<usize> = (0..plan.blocks.len())
            .filter(|i| {
                let b = &plan.blocks[*i];
                b.page == page || b.repeat_pages.contains(&page)
            })
            .collect();
        on_page.sort_by_key(|i| {
            let b = &plan.blocks[*i];
            (b.region.left, b.region.top, *i)
        });
        for i in on_page {
            if !seen[i] {
                seen[i] = true;
                out.push(i);
            }
        }
    }
    // Any block that was never on a page is still part of the declared order.
    for (i, was_seen) in seen.iter().enumerate() {
        if !was_seen {
            out.push(i);
        }
    }
    out
}

/// Reading rank of every block (0-based position in `reading_sequence`).
pub fn reading_ranks(plan: &Plan) -> Vec<usize> {
    let seq = reading_sequence(plan);
    let mut rank = vec![0usize; plan.blocks.len()];
    for (pos, idx) in seq.into_iter().enumerate() {
        rank[idx] = pos;
    }
    rank
}

/// `columnOrderValid`: the Plan reading order equals the declared
/// depth-first, left-to-right order over leaf regions (document order).
pub fn column_order_valid(plan: &Plan) -> Result<bool> {
    let preds = predicates()?;
    let rank = reading_ranks(plan);
    let n = plan.blocks.len();
    for a in 0..n {
        for b in (a + 1)..n {
            let ints: BTreeMap<&str, i64> = BTreeMap::from([
                ("a_declared", a as i64),
                ("b_declared", b as i64),
                ("a_reading", rank[a] as i64),
                ("b_reading", rank[b] as i64),
            ]);
            if !preds.holds("columnOrderValid", &ints, &BTreeMap::new())? {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

/// Column index of a horizontal position among the resolved column frames.
fn column_of(columns: &[(i64, i64)], left: i64) -> Option<usize> {
    columns
        .iter()
        .position(|(l, r)| *l <= left && left < *r)
        .or_else(|| columns.iter().position(|(_, r)| left < *r))
}

/// `flowValid`: a flowing column fill is monotone downward within a column,
/// restarts at the top of the next column, and continues on the first column
/// of the next page.
pub fn flow_valid(doc: &Document, p: &Profile, plan: &Plan) -> Result<bool> {
    let regions = resume_layout::resolve(doc, p)?;
    let columns: Vec<(i64, i64)> = regions
        .group
        .columns
        .iter()
        .map(|c| (c.left, c.right))
        .collect();
    if regions.group.flow != Flow::Flowing || columns.is_empty() {
        return Ok(true);
    }
    let preds = predicates()?;
    let seq = reading_sequence(plan);
    let first_col = 0i64;
    for pair in seq.windows(2) {
        let a = &plan.blocks[pair[0]];
        let b = &plan.blocks[pair[1]];
        let a_col = column_of(&columns, a.region.left).context("block outside column frame")?;
        let b_col = column_of(&columns, b.region.left).context("block outside column frame")?;
        let col_top = p.body_top(!doc.header.is_empty(), b.page)
            + if b.page == 0 { regions.band_height } else { 0 };
        let ints: BTreeMap<&str, i64> = BTreeMap::from([
            ("a_page", a.page as i64),
            ("b_page", b.page as i64),
            ("a_col", a_col as i64),
            ("b_col", b_col as i64),
            ("a_top", a.region.top),
            ("b_top", b.region.top),
            ("col_top", col_top),
            ("first_col", first_col),
        ]);
        if !preds.holds("flowValid", &ints, &BTreeMap::new())? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// `decorationContained`: every resolved decoration is well-formed, inside its
/// named region frame, and inside the page.
///
/// A decoration attaches to the named region whose frame matches its
/// horizontal extent (the bleed band for a band region, otherwise the full
/// page height); the page is `0..width x 0..height`. A decoration that matches
/// no region frame, or leaves it, fails the predicate.
pub fn decoration_contained(doc: &Document, p: &Profile, plan: &Plan) -> Result<bool> {
    let preds = predicates()?;
    let regions = resume_layout::resolve(doc, p)?;
    for page_dec in &plan.decorations {
        let d = &page_dec.decoration;
        let frame = regions.named.iter().find(|r| {
            d.rect.left == r.frame.left
                && d.rect.right == r.frame.right
                && d.rect.bottom
                    <= if r.band {
                        regions.band_height
                    } else {
                        p.height
                    }
        });
        let frame = match frame {
            Some(f) => f,
            None => return Ok(false),
        };
        let bottom = if frame.band {
            regions.band_height
        } else {
            p.height
        };
        let ints: BTreeMap<&str, i64> = BTreeMap::from([
            ("dec_left", d.rect.left),
            ("dec_top", d.rect.top),
            ("dec_right", d.rect.right),
            ("dec_bottom", d.rect.bottom),
            ("region_left", frame.frame.left),
            ("region_top", 0),
            ("region_right", frame.frame.right),
            ("region_bottom", bottom),
            ("page_right", p.width),
            ("page_bottom", p.height),
        ]);
        if !preds.holds("decorationContained", &ints, &BTreeMap::new())? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Extended `coverage`: every source character of every block is placed in
/// exactly one line across columns, lines are ordered without overlap, and the
/// block's first line starts at 0 while the last ends at the body length.
pub fn coverage_valid(doc: &Document, plan: &Plan) -> Result<bool> {
    let preds = predicates()?;
    // Every block id must be listed in exactly one leaf of the layout tree
    // (`occurrences`); a document without a layout tree has one implicit leaf
    // over every block.
    let leaf_ids: Vec<String> = match &doc.layout {
        Some(layout) => leaf_order(layout.clone()),
        None => doc.blocks.iter().map(|b| b.id.clone()).collect(),
    };
    let block_count = doc.blocks.len() as i64;
    for (declared, (spec, block)) in doc.blocks.iter().zip(&plan.blocks).enumerate() {
        let occurrences = leaf_ids.iter().filter(|id| *id == &spec.id).count() as i64;
        let body_len = text(&spec.spans).len() as i64;
        let lines = &block.lines;
        let (mut s1, mut e1, mut s2, mut e2, mut s3, mut e3) = (0i64, 0, 0, 0, 0, 0);
        if let Some(l) = lines.first() {
            s1 = l.start as i64;
            e1 = l.end as i64;
        }
        if let Some(l) = lines.get(1) {
            s2 = l.start as i64;
            e2 = l.end as i64;
        }
        if let Some(l) = lines.get(2) {
            s3 = l.start as i64;
            e3 = l.end as i64;
        }
        let ints: BTreeMap<&str, i64> = BTreeMap::from([
            ("body_len", body_len),
            ("line1_start", s1),
            ("line1_end", e1),
            ("line2_start", s2),
            ("line2_end", e2),
            ("line3_start", s3),
            ("line3_end", e3),
            ("line_count", lines.len() as i64),
            ("occurrences", occurrences),
            ("declared_index", declared as i64),
            ("block_count", block_count),
        ]);
        // The IR clause set is written for up to three lines per block; a
        // plan with more lines is checked by the geometric audit instead and
        // rejected here as out of the IR's envelope rather than silently
        // accepted.
        if lines.len() > 3 {
            return Ok(false);
        }
        if !lines.is_empty() {
            // Check the first and last line against the body directly, then
            // the IR clauses for the gaps.
            if lines[0].start != 0 || lines.last().unwrap().end as i64 != body_len {
                return Ok(false);
            }
        }
        if !preds.holds("coverage", &ints, &BTreeMap::new())? {
            return Ok(false);
        }
    }
    Ok(true)
}
