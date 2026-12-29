//! Deterministic, restricted line and page planning. The result is a proposal for Lean.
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
) -> Result<Vec<(usize, usize, Vec<Run>)>> {
    let body = joined_text(&b.spans);
    let make = |start, end| book.runs_range(&b.spans, start, end, size, x, 0);
    if b.required_breaks.is_empty() && b.min_lines <= 1 {
        let (single_fits, _) =
            book.measure_range(&b.spans, 0, body.len(), size, x, p.margin, right)?;
        if single_fits {
            let runs = make(0, body.len())?;
            if fits(&runs, p.margin, right) {
                return Ok(vec![(0, body.len(), runs)]);
            }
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
            }
            fn probe(
                cache: &mut [Option<Half>],
                idx: usize,
                spans: &[Span],
                start: usize,
                end: usize,
                book: &FontBook,
                size: i64,
                x: i64,
                left: i64,
                right: i64,
            ) -> Result<()> {
                if cache[idx].is_none() {
                    let (fits, width) =
                        book.measure_range(spans, start, end, size, x, left, right)?;
                    cache[idx] = Some(Half { fits, width });
                }
                Ok(())
            }
            let n = candidates.len();
            let mut first_cache: Vec<Option<Half>> = (0..n).map(|_| None).collect();
            let mut second_cache: Vec<Option<Half>> = (0..n).map(|_| None).collect();
            let mut lo = 0;
            let mut hi = n;
            while lo < hi {
                let mid = (lo + hi) / 2;
                let at = candidates[mid];
                probe(
                    &mut first_cache,
                    mid,
                    &b.spans,
                    0,
                    at,
                    book,
                    size,
                    x,
                    p.margin,
                    right,
                )?;
                if first_cache[mid].as_ref().unwrap().fits {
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
                probe(
                    &mut second_cache,
                    mid,
                    &b.spans,
                    at + 1,
                    body.len(),
                    book,
                    size,
                    x,
                    p.margin,
                    right,
                )?;
                if second_cache[mid].as_ref().unwrap().fits {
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
                    probe(
                        &mut first_cache,
                        mid,
                        &b.spans,
                        0,
                        at,
                        book,
                        size,
                        x,
                        p.margin,
                        right,
                    )?;
                    probe(
                        &mut second_cache,
                        mid,
                        &b.spans,
                        at + 1,
                        body.len(),
                        book,
                        size,
                        x,
                        p.margin,
                        right,
                    )?;
                    if first_cache[mid].as_ref().unwrap().width
                        >= second_cache[mid].as_ref().unwrap().width
                    {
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
                    let first = make(0, at)?;
                    if !fits(&first, p.margin, right) {
                        continue;
                    }
                    let second = make(at + 1, body.len())?;
                    if !fits(&second, p.margin, right) {
                        continue;
                    }
                    let cost = (width(&first) - width(&second)).abs();
                    if best.as_ref().is_none_or(|(c, _)| cost < *c) {
                        best = Some((cost, vec![(0, at, first), (at + 1, body.len(), second)]));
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
                if !fits(&first, p.margin, right) {
                    continue;
                }
                let second = make(at + 1, body.len())?;
                if !fits(&second, p.margin, right) {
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
        if let Some(lines) = solve(0, &body, &endpoints, b, &make, p.margin, right, b.max_lines)? {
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

fn ink_extent(runs: &[Run]) -> Option<Rect> {
    runs.iter().flat_map(run_bounds).reduce(|a, b| Rect {
        left: a.left.min(b.left),
        top: a.top.min(b.top),
        right: a.right.max(b.right),
        bottom: a.bottom.max(b.bottom),
    })
}

fn prepare(b: &Block, p: &Profile, book: &FontBook) -> Result<PlannedBlock> {
    let left = p.margin;
    let right = p.width - p.margin;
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
        ensure!(fits(&runs,p.margin,right), "{}: single-line row does not fit: origin {:.3}, advance end {:.3}, ink [{:.3}, {:.3}], allowed right {:.3} pt",b.id,x as f64/GRID as f64,(x+width(&runs)) as f64/GRID as f64,runs.iter().flat_map(run_bounds).map(|b|b.left).min().unwrap_or(x) as f64/GRID as f64,runs.iter().flat_map(run_bounds).map(|b|b.right).max().unwrap_or(x) as f64/GRID as f64,right as f64/GRID as f64);
        vec![Line {
            start: 0,
            end: body_len,
            origin_x: x,
            baseline,
            runs,
        }]
    } else {
        fragments(b, book, p, x, right, size)?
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
    let line_ink: Vec<Option<Rect>> = lines.iter().map(|line| ink_extent(&line.runs)).collect();
    let mut right_runs = book.runs(&b.right, size, 0, baseline)?;
    let right_extent = ink_extent(&right_runs)
        .map(|ink| ink.right)
        .unwrap_or(0)
        .max(width(&right_runs));
    let right_x = right - p.right_inset - right_extent - 2;
    for r in &mut right_runs {
        r.x += right_x;
    }
    let right_ink = ink_extent(&right_runs);
    if !right_runs.is_empty() {
        let left_edge = lines[0]
            .runs
            .iter()
            .map(|r| r.x + r.shape.advance)
            .max()
            .unwrap_or(x);
        let ink_edge = line_ink[0].map(|ink| ink.right).unwrap_or(left_edge);
        let right_edge = right_ink
            .map(|ink| ink.left)
            .unwrap_or(right_x)
            .min(right_x);
        ensure!(
            fits(&right_runs, left, right),
            "{}: right field glyph bounds overflow",
            b.id
        );
        ensure!(left_edge.max(ink_edge)+p.row_gap<=right_edge,"{}: left/right row gap is smaller than {:.2} pt (left edge {:.2}, right field {:.2}, usable right {:.2})",b.id,p.row_gap as f64/GRID as f64,left_edge.max(ink_edge) as f64/GRID as f64,right_edge as f64/GRID as f64,right as f64/GRID as f64);
    }
    for (index, pair) in lines.windows(2).enumerate() {
        let bottom = line_ink[index]
            .map(|ink| ink.bottom)
            .unwrap_or(pair[0].baseline);
        let top = line_ink[index + 1]
            .map(|ink| ink.top)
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
        });
    }
    let extra = if b.kind == Kind::Section {
        let y = last + p.rule_offset;
        rules.push(Decoration {
            rect: Rect {
                left: p.edge_left(),
                top: y,
                right: p.edge_right(),
                bottom: y + p.rule_thickness,
            },
            circle: false,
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
    let prefix_ink = ink_extent(&prefix);
    for ink in line_ink
        .iter()
        .flatten()
        .chain(prefix_ink.iter())
        .chain(right_ink.iter())
    {
        ensure!(
            region.contains(*ink),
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
    })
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
    let mut blocks = doc
        .blocks
        .iter()
        .map(|b| prepare(b, p, book).with_context(|| format!("planning {}", b.id)))
        .collect::<Result<Vec<_>>>()?;
    let mut page = 0;
    let mut y = p.body_top(!doc.header.is_empty(), 0);
    let mut i = 0;
    while i < blocks.len() {
        let mut end = i;
        while end + 1 < blocks.len()
            && (doc.blocks[end].keep_next
                || doc.blocks[end]
                    .page_group
                    .as_ref()
                    .is_some_and(|group| doc.blocks[end + 1].page_group.as_ref() == Some(group)))
        {
            end += 1;
        }
        let height: i64 = blocks[i..=end].iter().map(|b| b.region.bottom).sum();
        if y + height > p.height - p.vmargin() {
            page += 1;
            y = p.body_top(!doc.header.is_empty(), page);
        }
        ensure!(
            y + height <= p.height - p.vmargin(),
            "{}: kept group is taller than usable page",
            blocks[i].id
        );
        ensure!(
            page < p.max_pages,
            "{}: page budget {} exceeded; no accepted layout found",
            blocks[i].id,
            p.max_pages
        );
        for block in &mut blocks[i..=end] {
            let h = block.region.bottom;
            translate(block, y, page);
            y += h;
        }
        i = end + 1;
    }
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
                let baseline = p.header_y() + line as i64 * p.header_leading;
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
                    top: p.vmargin(),
                    bottom: p.vmargin() + p.header_height,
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
                                    top: y - p.header_rule_thickness / 2,
                                    bottom: y - p.header_rule_thickness / 2
                                        + p.header_rule_thickness,
                                },
                                circle: false,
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
    let fonts = book.hashes();
    Ok(Plan {
        schema: SCHEMA,
        revision: revision(doc, p, &fonts)?,
        fonts,
        pages: page + 1,
        blocks,
        header,
    })
}
