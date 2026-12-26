//! The form of a layout in a file: a flat list, as deep JSON cannot be read back.
//!
//! Unknown values are not kept here. A new one needs a new version of the file.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use super::tree::{Node, Split};
use super::{Axis, Layout, MAX_PANES, PaneId};

#[derive(Serialize, Deserialize)]
pub(super) struct SavedLayout {
    /// Each split comes before its first part, and the first part before the second.
    tree: Vec<Item>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    zoomed: Option<PaneId>,
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum Item {
    Split { split: Axis, ratio: f64 },
    Pane { pane: PaneId },
}

impl From<Layout> for SavedLayout {
    fn from(layout: Layout) -> Self {
        fn add(node: Node, tree: &mut Vec<Item>) {
            match node {
                Node::Pane(pane) => tree.push(Item::Pane { pane }),
                Node::Split(split) => {
                    tree.push(Item::Split {
                        split: split.axis,
                        ratio: split.ratio,
                    });
                    add(split.first, tree);
                    add(split.second, tree);
                }
            }
        }
        let mut tree = Vec::new();
        if let Some(root) = layout.root {
            add(root, &mut tree);
        }
        Self {
            tree,
            zoomed: layout.zoomed,
        }
    }
}

impl TryFrom<SavedLayout> for Layout {
    type Error = &'static str;

    fn try_from(saved: SavedLayout) -> Result<Self, Self::Error> {
        // Each step into a tree needs stack, so a very deep one would end the app.
        if saved.tree.len() >= 2 * MAX_PANES {
            return Err("a layout has too many panes");
        }
        // From the end, both parts of a split are ready when the split itself comes.
        let mut parts = Vec::new();
        let mut panes = BTreeSet::new();
        for item in saved.tree.into_iter().rev() {
            let node = match item {
                Item::Pane { pane } if panes.insert(pane) => Node::Pane(pane),
                Item::Pane { .. } => return Err("a pane is twice in a layout"),
                Item::Split { ratio, .. } if !(ratio > 0.0 && ratio < 1.0) => {
                    return Err("a split leaves no room for one side");
                }
                Item::Split { split: axis, ratio } => {
                    let (Some(first), Some(second)) = (parts.pop(), parts.pop()) else {
                        return Err("a split misses a part");
                    };
                    Node::Split(Box::new(Split {
                        axis,
                        ratio,
                        first,
                        second,
                    }))
                }
            };
            parts.push(node);
        }
        let root = parts.pop();
        if !parts.is_empty() {
            return Err("a layout has parts outside of its splits");
        }
        let single = panes.len() < 2;
        let zoomed = saved.zoomed.filter(|pane| panes.contains(pane) && !single);
        Ok(Self { root, zoomed })
    }
}
