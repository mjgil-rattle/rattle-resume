//! Schema v2 region tree: layout nodes, column flow, and decoration presets.

use crate::*;
use anyhow::{ensure, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// The kinds of `layout` node in the region tree.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeKind {
    /// Vertical stack of children; the root default.
    #[default]
    Stack,
    /// Horizontal row of equal-width children (alias of `columns` with equal widths).
    Row,
    /// Horizontal columns with relative integer width weights and a gutter.
    Columns,
    /// Fixed grid of cells, `widths.len()` columns, children row-major.
    Grid,
    /// Children placed at absolute offsets inside the parent.
    Overlay,
    /// Full page-width band of fixed height.
    Bleed,
    /// Leaf: pulls block ids in declared reading order.
    Blocks,
}

/// Column flow semantics.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Flow {
    /// Every column paginates independently; region rectangles repeat per page.
    #[default]
    Synchronized,
    /// Column 1 fills to the page bottom, then column 2, then the next page.
    Flowing,
}

/// One node of the region tree.
///
/// `widths` are integer relative weights (not floats): the usable content
/// width is divided by the sum of the weights, the earlier columns take the
/// floor, and the last column takes the rounding remainder. `[32, 68]` is the
/// `[0.32, 0.68]` split of `docs/LAYOUT-PARITY.md`, exactly, in integers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct LayoutNode {
    pub kind: NodeKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<LayoutNode>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub widths: Option<Vec<u32>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gutter: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gap: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flow: Option<Flow>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rect: Option<Rect>,
}

impl LayoutNode {
    /// A `blocks` leaf over the given ids.
    pub fn leaf(ids: &[&str]) -> Self {
        Self {
            kind: NodeKind::Blocks,
            ids: ids.iter().map(|s| s.to_string()).collect(),
            ..Self::default()
        }
    }
    pub fn named(mut self, name: &str) -> Self {
        self.name = Some(name.into());
        self
    }
    pub fn columns(widths: &[u32], gutter: i64, children: Vec<LayoutNode>) -> Self {
        Self {
            kind: NodeKind::Columns,
            widths: Some(widths.to_vec()),
            gutter: Some(gutter),
            children,
            ..Self::default()
        }
    }
}

/// Bounds on a decoration rectangle, in grid units (1/4096 pt).
pub fn decoration_bounds() -> (i64, i64) {
    (0, 5898240)
}

fn validate_name(name: &str, node: &str) -> Result<()> {
    ensure!(
        !name.is_empty()
            && name.len() <= 64
            && name.as_bytes()[0].is_ascii_alphanumeric()
            && name
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-'),
        "{node}: invalid region name"
    );
    Ok(())
}

/// Validate the region tree against the document, returning the declared
/// reading order of block ids (depth-first, left-to-right over leaves).
pub fn validate_layout(layout: &LayoutNode, doc: &Document) -> Result<Vec<String>> {
    ensure!(layout.kind != NodeKind::Blocks, "layout root cannot be a leaf");
    let mut names = BTreeSet::new();
    let mut ids = BTreeSet::new();
    let mut order = Vec::new();
    let mut nodes = 0usize;
    walk(layout, 0, &mut names, &mut ids, &mut order, &mut nodes, doc)?;
    ensure!(nodes <= 128, "layout tree has more than 128 nodes");
    let block_ids: Vec<&str> = doc.blocks.iter().map(|b| b.id.as_str()).collect();
    ensure!(
        order.len() == block_ids.len() && order.iter().zip(&block_ids).all(|(a, b)| a == b),
        "layout leaves must list every block id exactly once in document order"
    );
    Ok(names.into_iter().collect())
}

fn walk(
    node: &LayoutNode,
    depth: usize,
    names: &mut BTreeSet<String>,
    ids: &mut BTreeSet<String>,
    order: &mut Vec<String>,
    nodes: &mut usize,
    doc: &Document,
) -> Result<()> {
    ensure!(depth <= 8, "layout tree is deeper than 8 levels");
    *nodes += 1;
    if let Some(name) = &node.name {
        validate_name(name, "layout")?;
        ensure!(names.insert(name.clone()), "duplicate region name: {name}");
    }
    let bounds = (0..=pt(144)).contains(&node.gutter.unwrap_or(0))
        && (0..=pt(144)).contains(&node.gap.unwrap_or(0));
    ensure!(bounds, "layout gutter/gap outside bounds");
    ensure!(
        !node.ids.is_empty() || node.kind != NodeKind::Blocks,
        "blocks leaf needs ids"
    );
    ensure!(
        node.ids.is_empty() || node.kind == NodeKind::Blocks,
        "only a blocks leaf carries ids"
    );
    match node.kind {
        NodeKind::Blocks => {
            ensure!(node.children.is_empty(), "blocks leaf cannot have children");
            ensure!(
                node.widths.is_none()
                    && node.flow.is_none()
                    && node.height.is_none()
                    && node.rect.is_none(),
                "blocks leaf cannot carry column/band fields"
            );
            ensure!(node.ids.len() <= 192, "blocks leaf over 192 ids");
            for id in &node.ids {
                ensure!(
                    doc.blocks.iter().any(|b| &b.id == id),
                    "layout references unknown block id: {id}"
                );
                ensure!(ids.insert(id.clone()), "block {id} appears in two leaves");
                order.push(id.clone());
            }
        }
        NodeKind::Stack => {
            ensure!(!node.children.is_empty(), "stack needs children");
            ensure!(
                node.widths.is_none()
                    && node.flow.is_none()
                    && node.height.is_none()
                    && node.rect.is_none(),
                "stack cannot carry column/band fields"
            );
        }
        NodeKind::Columns | NodeKind::Row | NodeKind::Grid => {
            ensure!(!node.children.is_empty(), "columns node needs children");
            ensure!(node.ids.is_empty(), "columns node cannot carry ids");
            ensure!(
                node.height.is_none() && node.rect.is_none(),
                "columns node cannot carry band fields"
            );
            let cells = if node.kind == NodeKind::Grid {
                match node.widths.as_ref() {
                    Some(widths) => {
                        ensure!(widths.len() >= 2, "grid needs at least two columns");
                        ensure!(
                            node.children.len() % widths.len() == 0,
                            "grid cells must fill whole rows"
                        );
                        widths.len()
                    }
                    None => {
                        ensure!(
                            node.children.len() >= 2,
                            "grid needs at least two cells"
                        );
                        node.children.len()
                    }
                }
            } else {
                node.children.len()
            };
            if let Some(widths) = &node.widths {
                ensure!(
                    widths.len() == cells,
                    "widths must match the child count"
                );
                ensure!(widths.iter().all(|w| *w > 0), "widths must be positive");
                ensure!(
                    widths.iter().map(|w| *w as u64).sum::<u64>() <= 1_000_000,
                    "width weights exceed the cap"
                );
            }
            ensure!(
                node.kind != NodeKind::Grid || node.flow.is_none(),
                "grid has no flow"
            );
            ensure!(
                node.kind != NodeKind::Row || node.flow.is_none(),
                "row has no flow"
            );
        }
        NodeKind::Overlay => {
            ensure!(!node.children.is_empty(), "overlay needs children");
            ensure!(
                node.widths.is_none()
                    && node.gutter.is_none()
                    && node.flow.is_none()
                    && node.height.is_none(),
                "overlay cannot carry column fields"
            );
        }
        NodeKind::Bleed => {
            let height = node.height.unwrap_or(0);
            ensure!(
                (pt(4)..=pt(288)).contains(&height),
                "bleed band height must be 4..288 pt"
            );
            ensure!(
                node.widths.is_none()
                    && node.flow.is_none()
                    && node.rect.is_none()
                    && node.gutter.is_none(),
                "bleed cannot carry column fields"
            );
            ensure!(!node.children.is_empty(), "bleed band needs a child");
            ensure!(
                node.children.len() == 1,
                "bleed band takes exactly one child stack"
            );
        }
    }
    if let Some(rect) = node.rect {
        let (lo, hi) = decoration_bounds();
        ensure!(
            rect.left >= lo
                && rect.top >= lo
                && rect.right <= hi
                && rect.bottom <= hi
                && rect.left < rect.right
                && rect.top < rect.bottom,
            "invalid overlay rect"
        );
    }
    if node.rect.is_some() {
        ensure!(
            node.kind == NodeKind::Blocks || node.kind == NodeKind::Overlay,
            "only overlay children and blocks leaves carry a rect"
        );
    }
    for child in &node.children {
        walk(child, depth + 1, names, ids, order, nodes, doc)?;
    }
    Ok(())
}

/// Every leaf region of a validated tree, in declared reading order.
pub fn leaf_nodes(node: &LayoutNode) -> Vec<&LayoutNode> {
    let mut out = Vec::new();
    fn visit<'a>(n: &'a LayoutNode, out: &mut Vec<&'a LayoutNode>) {
        if n.kind == NodeKind::Blocks {
            out.push(n);
        }
        for c in &n.children {
            visit(c, out);
        }
    }
    visit(node, &mut out);
    out
}

/// Find a named node.
pub fn find_region<'a>(node: &'a LayoutNode, name: &str) -> Option<&'a LayoutNode> {
    if node.name.as_deref() == Some(name) {
        return Some(node);
    }
    node.children.iter().find_map(|c| find_region(c, name))
}

/// The canonical single-column root used when a document has no `layout`.
pub fn default_root(ids: &[String]) -> LayoutNode {
    LayoutNode {
        kind: NodeKind::Stack,
        children: vec![LayoutNode {
            kind: NodeKind::Blocks,
            ids: ids.to_vec(),
            ..LayoutNode::default()
        }],
        ..LayoutNode::default()
    }
}

/// Build the two-column tree used by fixtures and tests.
///
/// `stack { columns { stack(name=sidebar) { blocks }, stack(name=main) { blocks } } }`
pub fn two_columns(
    sidebar: &[&str],
    main: &[&str],
    widths: &[u32],
    gutter: i64,
    flow: Flow,
) -> LayoutNode {
    let mut columns = LayoutNode::columns(
        widths,
        gutter,
        vec![
            LayoutNode {
                kind: NodeKind::Stack,
                children: vec![LayoutNode::leaf(sidebar)],
                ..LayoutNode::default()
            }
            .named("sidebar"),
            LayoutNode {
                kind: NodeKind::Stack,
                children: vec![LayoutNode::leaf(main)],
                ..LayoutNode::default()
            }
            .named("main"),
        ],
    );
    columns.flow = Some(flow);
    LayoutNode {
        kind: NodeKind::Stack,
        children: vec![columns],
        ..LayoutNode::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Span;

    fn doc(ids: &[&str]) -> Document {
        let mut d = Document::single(Block::bullet(ids[0], vec![Span::plain("Body")], 1));
        d.blocks.clear();
        for id in ids {
            d.blocks
                .push(Block::bullet(id, vec![Span::plain("Body")], 1));
        }
        d.schema = SCHEMA;
        d
    }

    #[test]
    fn stack_tree_validates_and_orders_ids() {
        let d = doc(&["a", "b", "c"]);
            let layout = two_columns(&["a"], &["b", "c"], &[32, 68], 14 * GRID, Flow::Synchronized);
        let names = validate_layout(&layout, &d).unwrap();
        assert!(names.contains(&"sidebar".to_string()) && names.contains(&"main".to_string()));
        assert_eq!(leaf_nodes(&layout).len(), 2);
        assert!(find_region(&layout, "sidebar").is_some());
    }
}
