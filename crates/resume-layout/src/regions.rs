//! Region-tree geometry resolution.
//!
//! The planner is a pure function of `(Document, Profile, fonts)`: it turns the
//! schema v2 `layout` tree into integer leaf frames and a column group. All
//! arithmetic is integer grid units (1/4096 pt); no floating point reaches the
//! plan or `RR1`.
//!
//! ## Rounding rule
//!
//! Column widths are relative integer weights `w_i` (not fractions). With `n`
//! columns, content width `W` and gutter `g` (between every pair), the usable
//! width is `U = W - (n - 1) * g`. Column `i` takes
//! `floor(U * w_i / sum_w)` and the **last** column takes the remainder, so the
//! columns tile `U` exactly with no lost grid units. `[32, 68]` therefore means
//! the same thing as the `[0.32, 0.68]` split in `docs/LAYOUT-PARITY.md`.
//!
//! ## Supported vertical shape
//!
//! A document is a sequence of fixed-height `bleed` bands (at most two, above
//! the flow) followed by one flow group: either a single `blocks` leaf
//! (single column, the schema v1 behaviour) or one `columns`/`row`/`grid`
//! node whose columns each hold one or more `blocks` leaves. `overlay` leaves
//! are page-absolute and do not paginate.

use anyhow::{bail, ensure, Result};
use resume_model::*;

/// A horizontal content frame in grid units.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frame {
    pub left: i64,
    pub right: i64,
}

/// One column of the flow group.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Column {
    /// Region name of the column (the nearest named ancestor, if any).
    pub name: Option<String>,
    pub left: i64,
    pub right: i64,
    /// Block ids that flow down this column, in declared order.
    pub ids: Vec<String>,
}

/// A column group: columns sharing one page flow.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub flow: Flow,
    pub columns: Vec<Column>,
}

/// Resolution of a layout tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Regions {
    /// Fixed band height above the flow (sum of all `bleed` bands).
    pub band_height: i64,
    /// Blocks laid out inside the fixed band, above the flow. Their frame
    /// spans the page margins; they do not paginate.
    pub band: Vec<Column>,
    pub group: Group,
    /// Named region frames for decorations, in declaration order.
    pub named: Vec<NamedRegion>,
}

/// A named region: its horizontal frame and whether it lives in the bleed
/// band (vertical extent `0..band_height`) or in the page flow (full page
/// height for a background fill).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NamedRegion {
    pub name: String,
    pub frame: Frame,
    pub band: bool,
}

/// Split `[left, right]` into `weights` columns separated by `gutter`.
///
/// The last column absorbs the rounding remainder, so the children tile the
/// content box exactly.
pub fn split_columns(left: i64, right: i64, weights: &[u32], gutter: i64) -> Vec<(i64, i64)> {
    let n = weights.len();
    if n == 0 {
        return vec![];
    }
    let total: u64 = weights.iter().map(|w| *w as u64).sum();
    let usable = right - left - gutter * (n as i64 - 1);
    let mut out = Vec::with_capacity(n);
    let mut x = left;
    for (i, w) in weights.iter().enumerate() {
        let width = if i + 1 == n {
            right - x
        } else {
            (usable as i128 * *w as i128 / total as i128) as i64
        };
        out.push((x, x + width));
        x += width + gutter;
    }
    let _ = usable;
    out
}

/// Equal weights for `n` columns.
pub fn equal_weights(n: usize) -> Vec<u32> {
    vec![1; n]
}

fn weights_for(node: &LayoutNode) -> Vec<u32> {
    match &node.widths {
        Some(w) => w.clone(),
        None => equal_weights(node.children.len()),
    }
}

/// Resolve the layout tree of `doc` against profile `p`.
pub fn resolve(doc: &Document, p: &Profile) -> Result<Regions> {
    let ids: Vec<String> = doc.blocks.iter().map(|b| b.id.clone()).collect();
    let root = match &doc.layout {
        Some(layout) => layout.clone(),
        None => default_root(&ids),
    };
    let mut out = Regions {
        band_height: 0,
        band: vec![],
        group: Group {
            flow: Flow::Flowing,
            columns: vec![],
        },
        named: vec![],
    };
    let root_frame = Frame {
        left: p.margin,
        right: p.width - p.margin,
    };
    let mut seen_group = false;
    if root.kind == NodeKind::Stack {
        resolve_stack(&root, root_frame, p, &mut out, &mut seen_group, true)?;
    } else {
        // A non-stack root (columns/row/grid/bleed/blocks) behaves as the sole
        // child of an implicit root stack.
        let wrapper = LayoutNode {
            kind: NodeKind::Stack,
            children: vec![root.clone()],
            ..LayoutNode::default()
        };
        resolve_stack(&wrapper, root_frame, p, &mut out, &mut seen_group, true)?;
    }
    ensure!(!out.group.columns.is_empty(), "layout has no flow columns");
    Ok(out)
}

fn resolve_stack(
    node: &LayoutNode,
    frame: Frame,
    p: &Profile,
    out: &mut Regions,
    seen_group: &mut bool,
    root: bool,
) -> Result<()> {
    for child in &node.children {
        match child.kind {
            NodeKind::Bleed => {
                ensure!(
                    root,
                    "bleed bands must be direct children of the root stack"
                );
                ensure!(!*seen_group, "bleed bands must precede the column flow");
                let height = child.height.unwrap_or(0);
                ensure!(
                    out.band_height + height <= pt(288),
                    "bleed bands exceed the 288 pt header budget"
                );
                ensure!(
                    out.band_height + height + p.vmargin() * 3 < p.height,
                    "bleed bands leave no room for body text"
                );
                out.band_height += height;
                let band_frame = Frame {
                    left: 0,
                    right: p.width,
                };
                let text_frame = Frame {
                    left: p.margin,
                    right: p.width - p.margin,
                };
                let inner = &child.children[0];
                ensure!(
                    inner.kind == NodeKind::Stack || inner.kind == NodeKind::Blocks,
                    "bleed band takes a stack or blocks leaf"
                );
                if let Some(name) = &child.name {
                    out.named.push(NamedRegion {
                        name: name.clone(),
                        frame: band_frame,
                        band: true,
                    });
                }
                // Band content does not paginate; it is laid out in the band,
                // inside the page margins.
                collect_fixed(inner, text_frame, p, out)?;
            }
            NodeKind::Columns | NodeKind::Row | NodeKind::Grid => {
                ensure!(
                    root,
                    "a column group must be at the root (directly or inside a root stack)"
                );
                ensure!(!*seen_group, "at most one column group per document");
                *seen_group = true;
                let flow = child.flow.unwrap_or(Flow::Synchronized);
                let flow = if child.kind == NodeKind::Columns {
                    flow
                } else {
                    Flow::Synchronized
                };
                let weights = weights_for(child);
                let gutter = child.gutter.unwrap_or(0);
                if let Some(name) = &child.name {
                    out.named.push(NamedRegion {
                        name: name.clone(),
                        frame,
                        band: false,
                    });
                }
                let frames = split_columns(frame.left, frame.right, &weights, gutter);
                let per_row = frames.len();
                let mut columns: Vec<Column> = frames
                    .iter()
                    .map(|(left, right)| Column {
                        name: None,
                        left: *left,
                        right: *right,
                        ids: vec![],
                    })
                    .collect();
                for (i, cell) in child.children.iter().enumerate() {
                    let slot = i % per_row;
                    let (left, right) = frames[slot];
                    let cell_frame = Frame { left, right };
                    if let Some(name) = &cell.name {
                        // A named cell is that column's region name.
                        columns[slot].name = Some(name.clone());
                        out.named.push(NamedRegion {
                            name: name.clone(),
                            frame: cell_frame,
                            band: false,
                        });
                    }
                    collect_column(cell, cell_frame, p, out, &mut columns[slot].ids)?;
                }
                out.group = Group { flow, columns };
            }
            NodeKind::Stack => {
                // A stack under a root-level stack keeps the root frame, so the
                // enclosing column group is still at root level.
                resolve_stack(child, frame, p, out, seen_group, root)?;
            }
            NodeKind::Blocks => {
                if *seen_group {
                    bail!("a blocks leaf cannot follow a column group");
                }
                *seen_group = true;
                let name = child.name.clone();
                if let Some(name) = &name {
                    out.named.push(NamedRegion {
                        name: name.clone(),
                        frame,
                        band: false,
                    });
                }
                let mut ids = vec![];
                for id in &child.ids {
                    ids.push(id.clone());
                }
                out.group = Group {
                    flow: Flow::Flowing,
                    columns: vec![Column {
                        name,
                        left: frame.left,
                        right: frame.right,
                        ids,
                    }],
                };
            }
            NodeKind::Overlay => {
                ensure!(
                    root,
                    "overlay is only supported as a direct child of the root stack"
                );
                ensure!(!*seen_group, "overlay leaves must precede the column flow");
                // Overlay leaves are page-absolute; they are resolved later by
                // the planner. Nothing to do here beyond recording names.
                for child in &child.children {
                    if let Some(name) = &child.name {
                        out.named.push(NamedRegion {
                            name: name.clone(),
                            frame,
                            band: false,
                        });
                    }
                }
                let _ = p;
            }
        }
    }
    Ok(())
}

/// Band content: blocks leaves or stacks of them, resolving to a band column
/// spanning the page margins. Band blocks are fixed above the flow and never
/// paginate.
fn collect_fixed(node: &LayoutNode, frame: Frame, p: &Profile, out: &mut Regions) -> Result<()> {
    match node.kind {
        NodeKind::Blocks => {
            let name = node.name.clone();
            if let Some(name) = &name {
                out.named.push(NamedRegion {
                    name: name.clone(),
                    frame,
                    band: true,
                });
            }
            out.band.push(Column {
                name,
                left: frame.left,
                right: frame.right,
                ids: node.ids.clone(),
            });
        }
        NodeKind::Stack => {
            for child in &node.children {
                collect_fixed(child, frame, p, out)?;
            }
        }
        NodeKind::Columns | NodeKind::Row | NodeKind::Grid => {
            let weights = weights_for(node);
            let gutter = node.gutter.unwrap_or(0);
            let frames = split_columns(frame.left, frame.right, &weights, gutter);
            let per_row = frames.len();
            for (i, child) in node.children.iter().enumerate() {
                let (left, right) = frames[i % per_row];
                collect_fixed(child, Frame { left, right }, p, out)?;
            }
        }
        NodeKind::Overlay => {
            for child in &node.children {
                collect_fixed(child, frame, p, out)?;
            }
        }
        NodeKind::Bleed => bail!("bleed cannot nest inside a bleed band"),
    }
    Ok(())
}

/// Collect the block ids of one column in declared (depth-first) order.
fn collect_column(
    node: &LayoutNode,
    frame: Frame,
    p: &Profile,
    out: &mut Regions,
    ids: &mut Vec<String>,
) -> Result<()> {
    match node.kind {
        NodeKind::Blocks => {
            if let Some(name) = &node.name {
                out.named.push(NamedRegion {
                    name: name.clone(),
                    frame,
                    band: false,
                });
            }
            ids.extend(node.ids.iter().cloned());
        }
        NodeKind::Stack => {
            for child in &node.children {
                collect_column(child, frame, p, out, ids)?;
            }
        }
        NodeKind::Row | NodeKind::Columns | NodeKind::Grid => {
            let weights = weights_for(node);
            let gutter = node.gutter.unwrap_or(0);
            let frames = split_columns(frame.left, frame.right, &weights, gutter);
            let per_row = frames.len();
            for (i, child) in node.children.iter().enumerate() {
                let (left, right) = frames[i % per_row];
                collect_column(child, Frame { left, right }, p, out, ids)?;
            }
        }
        NodeKind::Overlay => {
            for child in &node.children {
                collect_column(child, frame, p, out, ids)?;
            }
        }
        NodeKind::Bleed => {
            bail!("bleed cannot appear inside a column")
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_columns_tiles_exactly_with_the_last_column_taking_the_remainder() {
        let w = split_columns(0, 1000, &[32, 68], 10);
        assert_eq!(w[0], (0, 316));
        assert_eq!(w[1], (326, 1000));
        let w = split_columns(0, 1000, &[1, 1, 1], 0);
        assert_eq!(w[0], (0, 333));
        assert_eq!(w[1], (333, 666));
        assert_eq!(w[2], (666, 1000));
    }
}
