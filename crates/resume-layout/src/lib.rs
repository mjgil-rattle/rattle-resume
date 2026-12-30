//! Deterministic, restricted line and page planning. The result is a proposal for Lean.
mod regions;
pub use regions::{resolve, split_columns, Column, Frame, Group, NamedRegion, Regions};
use anyhow::{bail, ensure, Context, Result};
use resume_fonts::{fits, run_bounds, width, FontBook};
use resume_model::*;

pub fn slice_spans(spans: &[Span], start: usize, end: usize) -> Vec<Span> {
    let mut offset = 0;
    let mut out = vec![];
    for s in spans {
        let lo = start.max(offset);
        let hi = end.min(offset + s.text.len());
        if lo < hi {
            out.push(Span {
                text: s.text[lo - offset..hi - offset].into(),
                ..s.clone()
            });
        }
        offset += s.text.len();
    }
    out
}

fn fragments(
    b: &Block,
    book: &FontBook,
    p: &Profile,
    x: i64,
    right: i64,
    size: i64,
    left: i64,
) -> Result<Vec<(usize, usize, Vec<Run>)>> {
    let body = text(&b.spans);
    let make = |start, end| book.runs_range(&b.spans, start, end, size, x, 0);
    if b.required_breaks.is_empty() && b.min_lines <= 1 {
        let runs = make(0, body.len())?;
        if fits(&runs, left, right) {
            return Ok(vec![(0, body.len(), runs)]);
        }
    }
    ensure!(
        b.kind == Kind::Bullet || b.kind == Kind::Paragraph,
        "{}: single-line row does not fit its allocated width",
        b.id
    );
    // Bounded split search for the résumé's one/two-line bullet grammar.
    if b.max_lines <= 2 {
        let candidates: Vec<usize> = if b.required_breaks.is_empty() {
            body.match_indices(' ').map(|(i, _)| i).collect()
        } else {
            b.required_breaks.clone()
        };
        let mut best = None;
        if b.required_breaks.is_empty() && !candidates.is_empty() {
            // Prefix/suffix fits are monotone as the break moves right, and the
            // balance cost is V-shaped between them. Probe only the feasible
            // boundaries and the crossing point instead of every split.
            struct Half {
                fits: bool,
                width: i64,
                runs: Vec<Run>,
            }
            fn probe<'a>(
                cache: &'a mut [Option<Half>],
                idx: usize,
                make: &impl Fn(usize, usize) -> Result<Vec<Run>>,
                start: usize,
                end: usize,
                left: i64,
                right: i64,
            ) -> Result<&'a Half> {
                if cache[idx].is_none() {
                    let runs = make(start, end)?;
                    let fits = fits(&runs, left, right);
                    let width = width(&runs);
                    cache[idx] = Some(Half { fits, width, runs });
                }
                Ok(cache[idx].as_ref().unwrap())
            }
            let n = candidates.len();
            let mut first_cache: Vec<Option<Half>> = (0..n).map(|_| None).collect();
            let mut second_cache: Vec<Option<Half>> = (0..n).map(|_| None).collect();
            let mut lo = 0;
            let mut hi = n;
            while lo < hi {
                let mid = (lo + hi) / 2;
                let at = candidates[mid];
                let first = probe(&mut first_cache, mid, &make, 0, at, left, right)?;
                if first.fits {
                    lo = mid + 1;
                } else {
                    hi = mid;
                }
            }
            let upper = lo;
            lo = 0;
            hi = n;
            while lo < hi {
                let mid = (lo + hi) / 2;
                let at = candidates[mid];
                let second = probe(
                    &mut second_cache,
                    mid,
                    &make,
                    at + 1,
                    body.len(),
                    left,
                    right,
                )?;
                if second.fits {
                    hi = mid;
                } else {
                    lo = mid + 1;
                }
            }
            let lower = lo;
            if lower < upper {
                let mut lo = lower;
                let mut hi = upper;
                while lo < hi {
                    let mid = (lo + hi) / 2;
                    let at = candidates[mid];
                    let first = probe(&mut first_cache, mid, &make, 0, at, left, right)?;
                    let second = probe(
                        &mut second_cache,
                        mid,
                        &make,
                        at + 1,
                        body.len(),
                        left,
                        right,
                    )?;
                    if first.width >= second.width {
                        hi = mid;
                    } else {
                        lo = mid + 1;
                    }
                }
                let cross = lo;
                let mut indices = Vec::with_capacity(2);
                if cross > lower {
                    indices.push(cross - 1);
                }
                if cross < upper {
                    indices.push(cross);
                }
                for idx in indices {
                    let at = candidates[idx];
                    let first = probe(&mut first_cache, idx, &make, 0, at, left, right)?;
                    let second = probe(
                        &mut second_cache,
                        idx,
                        &make,
                        at + 1,
                        body.len(),
                        left,
                        right,
                    )?;
                    if !first.fits || !second.fits {
                        continue;
                    }
                    let cost = (first.width - second.width).abs();
                    if best.as_ref().is_none_or(|(c, _)| cost < *c) {
                        best = Some((
                            cost,
                            vec![
                                (0, at, first.runs.clone()),
                                (at + 1, body.len(), second.runs.clone()),
                            ],
                        ));
                    }
                }
            }
        }
        if best.is_none() {
            for at in candidates {
                if b.required_breaks.len() > 1 {
                    break;
                }
                let first = make(0, at)?;
                if !fits(&first, left, right) {
                    continue;
                }
                let second = make(at + 1, body.len())?;
                if !fits(&second, left, right) {
                    continue;
                }
                let cost = (width(&first) - width(&second)).abs();
                if best.as_ref().is_none_or(|(c, _)| cost < *c) {
                    best = Some((cost, vec![(0, at, first), (at + 1, body.len(), second)]));
                }
            }
        }
        if let Some((_, lines)) = best {
            return Ok(lines);
        }
    } else {
        // Paragraphs use a forward break graph and backtracking, with required boundaries.
        let mut endpoints: Vec<usize> = body.match_indices(' ').map(|(i, _)| i).collect();
        endpoints.push(body.len());
        fn solve(
            start: usize,
            body: &str,
            endpoints: &[usize],
            b: &Block,
            make: &impl Fn(usize, usize) -> Result<Vec<Run>>,
            x: i64,
            right: i64,
            remaining: usize,
        ) -> Result<Option<Vec<(usize, usize, Vec<Run>)>>> {
            if remaining == 0 {
                return Ok(None);
            }
            for &end in endpoints.iter().rev().filter(|&&e| e > start) {
                if b.required_breaks.iter().any(|&v| start <= v && v < end) {
                    continue;
                }
                let run = make(start, end)?;
                if !fits(&run, x, right) {
                    continue;
                }
                if end == body.len() {
                    return Ok(Some(vec![(start, end, run)]));
                }
                if let Some(mut rest) =
                    solve(end + 1, body, endpoints, b, make, x, right, remaining - 1)?
                {
                    rest.insert(0, (start, end, run));
                    return Ok(Some(rest));
                }
            }
            Ok(None)
        }
        if let Some(lines) = solve(0, &body, &endpoints, b, &make, left, right, b.max_lines)? {
            return Ok(lines);
        }
    }
    let _ = p;
    bail!(
        "{}: no accepted line layout found within {} lines (available {:.2} pt)",
        b.id,
        b.max_lines,
        (right - x) as f64 / GRID as f64
    )
}

fn prepare(b: &Block, p: &Profile, book: &FontBook, left: i64, right: i64) -> Result<PlannedBlock> {
    let size = if b.kind == Kind::Section {
        p.heading_size
    } else {
        p.body_size
    };
    let top = if b.kind == Kind::Section {
        p.section_gap
    } else {
        0
    };
    let baseline = top
        + p.ascent(size)
        + if b.paragraph_before {
            p.paragraph_gap
        } else {
            0
        };
    let text_x =
        left + if b.kind == Kind::Section {
            p.left_inset + 2
        } else {
            p.indent
        } + if b.kind == Kind::Bullet {
            p.marker_width + p.marker_gap
        } else {
            0
        };
    let prefix = book.runs(&b.label, size, text_x, baseline)?;
    let x = text_x + width(&prefix) + if prefix.is_empty() { 0 } else { p.label_gap };
    let body_len: usize = b.spans.iter().map(|s| s.text.len()).sum();
    let mut lines = if b.kind == Kind::Row || b.kind == Kind::Compact || b.kind == Kind::Section {
        let runs = book.runs(&b.spans, size, x, baseline)?;
        ensure!(fits(&runs,left,right), "{}: single-line row does not fit: origin {:.3}, advance end {:.3}, ink [{:.3}, {:.3}], allowed right {:.3} pt",b.id,x as f64/GRID as f64,(x+width(&runs)) as f64/GRID as f64,runs.iter().flat_map(run_bounds).map(|b|b.left).min().unwrap_or(x) as f64/GRID as f64,runs.iter().flat_map(run_bounds).map(|b|b.right).max().unwrap_or(x) as f64/GRID as f64,right as f64/GRID as f64);
        vec![Line {
            start: 0,
            end: body_len,
            origin_x: x,
            baseline,
            runs,
        }]
    } else {
        fragments(b, book, p, x, right, size, left)?
            .into_iter()
            .enumerate()
            .map(|(i, (start, end, mut runs))| {
                let y = baseline + i as i64 * p.leading;
                for r in &mut runs {
                    r.y = y;
                }
                Line {
                    start,
                    end,
                    origin_x: x,
                    baseline: y,
                    runs,
                }
            })
            .collect::<Vec<_>>()
    };
    ensure!(
        lines.len() >= b.min_lines.max(1) && lines.len() <= b.max_lines,
        "{}: line count violates policy",
        b.id
    );
    let mut right_runs = book.runs(&b.right, size, 0, baseline)?;
    let right_extent = right_runs
        .iter()
        .flat_map(run_bounds)
        .map(|b| b.right)
        .max()
        .unwrap_or(0)
        .max(width(&right_runs));
    let right_x = right - p.right_inset - right_extent - 2;
    for r in &mut right_runs {
        r.x += right_x;
    }
    if !right_runs.is_empty() {
        let left_edge = lines[0]
            .runs
            .iter()
            .map(|r| r.x + r.shape.advance)
            .max()
            .unwrap_or(x);
        let ink_edge = lines[0]
            .runs
            .iter()
            .flat_map(run_bounds)
            .map(|b| b.right)
            .max()
            .unwrap_or(left_edge);
        let right_edge = right_runs
            .iter()
            .flat_map(run_bounds)
            .map(|b| b.left)
            .min()
            .unwrap_or(right_x)
            .min(right_x);
        ensure!(
            fits(&right_runs, left, right),
            "{}: right field glyph bounds overflow",
            b.id
        );
        ensure!(left_edge.max(ink_edge)+p.row_gap<=right_edge,"{}: left/right row gap is smaller than {:.2} pt (left edge {:.2}, right field {:.2}, usable right {:.2})",b.id,p.row_gap as f64/GRID as f64,left_edge.max(ink_edge) as f64/GRID as f64,right_edge as f64/GRID as f64,right as f64/GRID as f64);
    }
    for pair in lines.windows(2) {
        let bottom = pair[0]
            .runs
            .iter()
            .flat_map(run_bounds)
            .map(|b| b.bottom)
            .max()
            .unwrap_or(pair[0].baseline);
        let top = pair[1]
            .runs
            .iter()
            .flat_map(run_bounds)
            .map(|b| b.top)
            .min()
            .unwrap_or(pair[1].baseline);
        ensure!(
            bottom <= top,
            "{}: visible ink overlaps consecutive lines",
            b.id
        );
    }
    let last = lines.last().unwrap().baseline;
    let mut markers = vec![];
    let mut rules = vec![];
    if b.kind == Kind::Bullet {
        let mid = baseline - size / 3;
        let x = left + p.indent;
        markers.push(Decoration {
            rect: Rect {
                left: x,
                top: mid - p.marker_width / 2,
                right: x + p.marker_width,
                bottom: mid + p.marker_width / 2,
            },
            circle: true,
            fill: None,
            rule: None,
            image: None,
        });
    }
    let extra = if b.kind == Kind::Section {
        let y = last + p.rule_offset;
        rules.push(Decoration {
            rect: Rect {
                left: left + p.left_inset,
                top: y,
                right: right - p.right_inset,
                bottom: y + p.rule_thickness,
            },
            circle: false,
            fill: None,
            rule: None,
            image: None,
        });
        p.section_tail
    } else {
        0
    };
    let bottom = last + p.descent(size) + p.block_gap + extra + b.space_after;
    let region = Rect {
        left,
        top: 0,
        right,
        bottom,
    };
    for r in lines
        .iter()
        .flat_map(|l| &l.runs)
        .chain(&prefix)
        .chain(&right_runs)
    {
        ensure!(
            run_bounds(r).all(|v| region.contains(v)),
            "{}: glyph ink exceeds line/block bounds",
            b.id
        );
    }
    Ok(PlannedBlock {
        id: b.id.clone(),
        page: 0,
        region,
        lines: std::mem::take(&mut lines),
        prefix,
        right: right_runs,
        markers,
        rules,
        repeat_pages: vec![],
    })
}
/// Take a prepared block out, leaving an empty placeholder in its slot.
fn take_planned(prepared: &mut [PlannedBlock], idx: usize) -> PlannedBlock {
    std::mem::replace(
        &mut prepared[idx],
        PlannedBlock {
            id: String::new(),
            page: 0,
            region: Rect {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            },
            lines: vec![],
            prefix: vec![],
            right: vec![],
            markers: vec![],
            rules: vec![],
            repeat_pages: vec![],
        },
    )
}

fn translate(b: &mut PlannedBlock, dy: i64, page: usize) {
    b.page = page;
    b.region.top += dy;
    b.region.bottom += dy;
    for l in &mut b.lines {
        l.baseline += dy;
        for r in &mut l.runs {
            r.y += dy;
        }
    }
    for r in b.prefix.iter_mut().chain(&mut b.right) {
        r.y += dy;
    }
    for d in b.markers.iter_mut().chain(&mut b.rules) {
        d.rect.top += dy;
        d.rect.bottom += dy;
    }
}
pub fn layout(doc: &Document, p: &Profile, book: &FontBook) -> Result<Plan> {
    doc.validate()?;
    p.validate()?;
    let regions = resolve(doc, p)?;
    // Every block belongs to exactly one column; `resolve` lists ids per column
    // in declared reading order and `validate_layout` has already proved the
    // union is every block exactly once. Band columns are fixed above the flow.
    let mut col_of = vec![usize::MAX; doc.blocks.len()];
    let mut per_column: Vec<Vec<usize>> = vec![vec![]; regions.group.columns.len()];
    let index_of: std::collections::HashMap<&str, usize> = doc
        .blocks
        .iter()
        .enumerate()
        .map(|(i, b)| (b.id.as_str(), i))
        .collect();
    let mut frame_of: Vec<(i64, i64)> = vec![(0, 0); doc.blocks.len()];
    let mut band_indices: Vec<usize> = vec![];
    for column in &regions.band {
        for id in &column.ids {
            let idx = *index_of
                .get(id.as_str())
                .with_context(|| format!("layout references unknown block {id}"))?;
            ensure!(col_of[idx] == usize::MAX, "block {id} appears in two columns");
            col_of[idx] = usize::MAX - 1;
            frame_of[idx] = (column.left, column.right);
            band_indices.push(idx);
        }
    }
    for (ci, column) in regions.group.columns.iter().enumerate() {
        for id in &column.ids {
            let idx = *index_of
                .get(id.as_str())
                .with_context(|| format!("layout references unknown block {id}"))?;
            ensure!(col_of[idx] == usize::MAX, "block {id} appears in two columns");
            col_of[idx] = ci;
            frame_of[idx] = (column.left, column.right);
            per_column[ci].push(idx);
        }
    }
    ensure!(
        col_of.iter().all(|c| *c != usize::MAX),
        "layout does not place every block"
    );
    let flowing = regions.group.flow == Flow::Flowing && regions.group.columns.len() > 1;
    let mut placed: Vec<Option<PlannedBlock>> = vec![None; doc.blocks.len()];
    let band_height = regions.band_height;
    let mut max_page = 0usize;
    if flowing {
        // Flowing columns: the blocks of every column concatenate in declared
        // reading order and fill each column to the page bottom, then the next
        // column, then the next page.
        let mut order: Vec<(usize, usize)> = vec![];
        for (ci, indices) in per_column.iter().enumerate() {
            for idx in indices {
                order.push((ci, *idx));
            }
        }
        let columns = &regions.group.columns;
        let mut page = 0usize;
        let mut col = 0usize;
        let mut y = p.body_top(!doc.header.is_empty(), 0) + band_height;
        let mut start_y = y;
        let mut i = 0;
        while i < order.len() {
            // keep_next chains and shared page_groups move as one unit.
            let mut end = i;
            while end + 1 < order.len()
                && (doc.blocks[order[end].1].keep_next
                    || doc.blocks[order[end].1]
                        .page_group
                        .as_ref()
                        .is_some_and(|group| {
                            doc.blocks[order[end + 1].1].page_group.as_ref() == Some(group)
                        }))
            {
                end += 1;
            }
            // The unit is laid out in the current column frame; if it does not
            // fit, it moves to the next column (re-prepared for that width).
            loop {
                let frame = (columns[col].left, columns[col].right);
                let mut units = Vec::with_capacity(end - i + 1);
                let mut height = 0i64;
                for (_, idx) in &order[i..=end] {
                    let b = &doc.blocks[*idx];
                    let block = prepare(b, p, book, frame.0, frame.1)
                        .with_context(|| format!("planning {}", b.id))?;
                    height += block.region.bottom;
                    units.push(block);
                }
                if y + height <= p.height - p.vmargin() {
                    for (slot, mut block) in units.into_iter().enumerate() {
                        let h = block.region.bottom;
                        translate(&mut block, y, page);
                        placed[order[i + slot].1] = Some(block);
                        y += h;
                    }
                    break;
                }
                // Doesn't fit: a column that already holds content ends here;
                // an empty column means the unit is taller than a column.
                ensure!(
                    y > start_y,
                    "{}: kept group is taller than a column",
                    doc.blocks[order[i].1].id
                );
                col += 1;
                if col == columns.len() {
                    col = 0;
                    page += 1;
                }
                ensure!(
                    page < p.max_pages,
                    "{}: page budget {} exceeded; no accepted layout found",
                    doc.blocks[order[i].1].id,
                    p.max_pages
                );
                y = p.body_top(!doc.header.is_empty(), page) + if page == 0 { band_height } else { 0 };
                start_y = y;
            }
            i = end + 1;
        }
        max_page = page;
    } else {
        let mut prepared = Vec::with_capacity(doc.blocks.len());
        for (idx, b) in doc.blocks.iter().enumerate() {
            let (left, right) = frame_of[idx];
            prepared.push(
                prepare(b, p, book, left, right)
                    .with_context(|| format!("planning {}", b.id))?,
            );
        }
        // Place the fixed band content first, stacked from the page top.
        let mut band_y = 0i64;
        for idx in &band_indices {
            let h = prepared[*idx].region.bottom;
            let mut block = take_planned(&mut prepared, *idx);
            translate(&mut block, band_y, 0);
            band_y += h;
            placed[*idx] = Some(block);
        }
        ensure!(
            band_y <= band_height,
            "bleed band content is {:.2} pt tall but the band is {:.2} pt",
            band_y as f64 / GRID as f64,
            band_height as f64 / GRID as f64
        );
        for indices in per_column.iter() {
            let mut page = 0usize;
            let mut y = p.body_top(!doc.header.is_empty(), 0) + band_height;
            let mut i = 0;
            while i < indices.len() {
                let mut end = i;
                while end + 1 < indices.len()
                    && (doc.blocks[indices[end]].keep_next
                        || doc.blocks[indices[end]]
                            .page_group
                            .as_ref()
                            .is_some_and(|group| {
                                doc.blocks[indices[end + 1]].page_group.as_ref() == Some(group)
                            }))
                {
                    end += 1;
                }
                let height: i64 = indices[i..=end]
                    .iter()
                    .map(|idx| prepared[*idx].region.bottom)
                    .sum();
                if y + height > p.height - p.vmargin() {
                    page += 1;
                    y = p.body_top(!doc.header.is_empty(), page);
                }
                ensure!(
                    y + height <= p.height - p.vmargin(),
                    "{}: kept group is taller than usable page",
                    prepared[indices[i]].id
                );
                ensure!(
                    page < p.max_pages,
                    "{}: page budget {} exceeded; no accepted layout found",
                    prepared[indices[i]].id,
                    p.max_pages
                );
                for idx in &indices[i..=end] {
                    let h = prepared[*idx].region.bottom;
                    let mut block = take_planned(&mut prepared, *idx);
                    translate(&mut block, y, page);
                    placed[*idx] = Some(block);
                    y += h;
                }
                i = end + 1;
            }
            max_page = max_page.max(page);
        }
    }
    let mut blocks = placed
        .into_iter()
        .map(|b| b.context("block was not placed in any column"))
        .collect::<Result<Vec<_>>>()?;
    // Synchronized columns: every column except the last (the sidebar) repeats
    // its first-page content on every later page of the document. A sidebar
    // that itself paginates would drop content, so it is rejected.
    if regions.group.flow == Flow::Synchronized && regions.group.columns.len() > 1 {
        for ci in 0..regions.group.columns.len() - 1 {
            for &idx in &per_column[ci] {
                ensure!(
                    blocks[idx].page == 0,
                    "{}: synchronized sidebar column must fit on one page",
                    blocks[idx].id
                );
                blocks[idx].repeat_pages = (1..=max_page).collect();
            }
        }
    }
    let page = max_page;
    let mut header = vec![];
    for page_num in 0..=page {
        if page_num > 0 && !p.repeat_header {
            continue;
        }
        let total = p.edge_right() - p.edge_left();
        let edges = [
            p.edge_left(),
            p.edge_left() + total * 23 / 100,
            p.edge_left() + total * 77 / 100,
            p.edge_right(),
        ];
        for (cell, c) in doc.header.iter().enumerate() {
            for (line, spans) in c.lines.iter().enumerate() {
                let size = if cell == 1 && line == 0 {
                    p.heading_size + pt(4)
                } else {
                    p.body_size
                };
                let baseline = band_height + p.header_y() + line as i64 * p.header_leading;
                let mut runs = book.runs(spans, size, 0, baseline)?;
                let w = width(&runs);
                let x = match cell {
                    0 => edges[cell] + 2,
                    1 => (edges[cell] + edges[cell + 1] - w) / 2,
                    _ => edges[cell + 1] - w - 2,
                };
                for r in &mut runs {
                    r.x += x;
                }
                let region = Rect {
                    left: edges[cell],
                    right: edges[cell + 1],
                    top: band_height + p.vmargin(),
                    bottom: band_height + p.vmargin() + p.header_height,
                };
                ensure!(
                    fits(&runs, region.left, region.right)
                        && runs.iter().flat_map(run_bounds).all(|b| region.contains(b)),
                    "header cell {cell} line {line}: content exceeds reserved region"
                );
                header.push(HeaderLine {
                    page: page_num,
                    cell,
                    line,
                    region,
                    runs,
                    rules: if cell == 0 && line == 0 {
                        p.header_rule
                            .map(|y| Decoration {
                                rect: Rect {
                                    left: p.edge_left(),
                                    right: p.edge_right(),
                                    top: band_height + y - p.header_rule_thickness / 2,
                                    bottom: band_height + y - p.header_rule_thickness / 2
                                        + p.header_rule_thickness,
                                },
                                circle: false,
                                fill: None,
                                rule: None,
                                image: None,
                            })
                            .into_iter()
                            .collect()
                    } else {
                        vec![]
                    },
                });
            }
        }
    }
    let decorations = resolve_decorations(doc, p, &regions, page + 1)?;
    let fonts = book.hashes();
    Ok(Plan {
        schema: SCHEMA,
        revision: revision(doc, p, &fonts)?,
        fonts,
        pages: page + 1,
        blocks,
        header,
        decorations,
    })
}

/// Turn the document's region decorations into page-space decorations.
///
/// A `fill` covers the named region's frame: the bleed band for a band
/// region (`0..band_height`), otherwise the full page height
/// (`0..height`). A `rule` spans the same frame at its `y` offset (default
/// 0). Every decoration is checked to lie inside its region and inside the
/// page; a decoration that does not is rejected rather than clipped.
fn resolve_decorations(
    doc: &Document,
    p: &Profile,
    regions: &Regions,
    pages: usize,
) -> Result<Vec<PageDecoration>> {
    let mut out = Vec::with_capacity(doc.decorations.len());
    let all_pages: Vec<usize> = (0..pages).collect();
    for d in &doc.decorations {
        let region = regions
            .named
            .iter()
            .find(|r| r.name == d.region())
            .with_context(|| format!("decoration region {} is not in the layout", d.region()))?;
        let top = 0i64;
        let bottom = if region.band { regions.band_height } else { p.height };
        let rect = Rect {
            left: region.frame.left,
            right: region.frame.right,
            top,
            bottom,
        };
        let ensure_contained = |r: Rect| -> Result<()> {
            ensure!(
                r.left >= 0
                    && r.top >= 0
                    && r.right <= p.width
                    && r.bottom <= p.height
                    && r.left < r.right
                    && r.top < r.bottom,
                "decoration for region {} exceeds the page",
                region.name
            );
            ensure!(
                rect.left <= r.left
                    && r.right <= rect.right
                    && rect.top <= r.top
                    && r.bottom <= rect.bottom,
                "decoration for region {} exceeds its region frame",
                region.name
            );
            Ok(())
        };
        let decoration = match d {
            RegionDecoration::Fill { color, .. } => {
                ensure_contained(rect)?;
                Decoration {
                    rect,
                    circle: false,
                    fill: Some(Fill {
                        color: color.clone(),
                    }),
                    rule: None,
                    image: None,
                }
            }
            RegionDecoration::Rule { thickness, y, .. } => {
                let y = y.unwrap_or(0);
                let r = Rect {
                    left: rect.left,
                    right: rect.right,
                    top: y,
                    bottom: y + thickness,
                };
                ensure_contained(r)?;
                Decoration {
                    rect: r,
                    circle: false,
                    fill: None,
                    rule: Some(Rule {
                        thickness: *thickness,
                    }),
                    image: None,
                }
            }
            RegionDecoration::Image { asset, sha256, .. } => {
                ensure_contained(rect)?;
                Decoration {
                    rect,
                    circle: false,
                    fill: None,
                    rule: None,
                    image: Some(ImageRef {
                        asset: asset.clone(),
                        sha256: sha256.clone(),
                    }),
                }
            }
        };
        out.push(PageDecoration {
            pages: all_pages.clone(),
            decoration,
        });
    }
    Ok(out)
}
