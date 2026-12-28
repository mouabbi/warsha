//! What is open: windows, their workspaces and the panes in them. This is what comes back at the
//! next start.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::document::Document;
use crate::layout::{Layout, PaneId};
use crate::place::Place;

/// The largest number that a pane can have. Every JSON reader keeps it exactly.
const LARGEST_PANE: u64 = 1 << 53;

/// The file is `workspaces\open.json` (SPEC.md, section 9).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OpenWindows {
    pub windows: Vec<Window>,
    /// Values this version does not know. They are written back unchanged.
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Window {
    /// Without workspaces, only this comes back.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub place: Option<Place>,
    pub workspaces: Vec<Workspace>,
    /// The place in `workspaces` of the one shown.
    pub active: usize,
    /// Values this version does not know. They are written back unchanged.
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Workspace {
    /// Its name until the user gives one is "Workspace" and this number.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub number: Option<u64>,
    /// The name given by the user.
    pub name: Option<String>,
    pub layout: Layout,
    pub focus: Option<PaneId>,
    pub panes: BTreeMap<PaneId, Pane>,
    /// The sidebar shows only its name.
    pub collapsed: bool,
    /// Values this version does not know. They are written back unchanged.
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pane {
    /// The name given by the user.
    pub name: Option<String>,
    /// The last known folder. It may no longer exist. Programs report it as text, so a name that
    /// is no valid Unicode is not known here.
    pub folder: Option<String>,
    /// The name of its shell, when it is not the usual one.
    pub shell: Option<String>,
    /// Values this version does not know. They are written back unchanged.
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

impl OpenWindows {
    /// A number that no pane has.
    pub fn next_pane(&self) -> PaneId {
        let used: BTreeSet<_> = (self.windows.iter())
            .flat_map(|window| &window.workspaces)
            .flat_map(|workspace| workspace.layout.panes())
            .collect();
        let next = used.last().map_or(1, |pane| pane.0 + 1);
        if next <= LARGEST_PANE {
            return PaneId(next);
        }
        let free = (1..).map(PaneId).find(|pane| !used.contains(pane));
        free.expect("a file has far fewer panes than numbers")
    }
}

impl Document for OpenWindows {
    const VERSION: u32 = 1;

    fn tidy(&mut self) -> Result<(), String> {
        let mut seen = BTreeSet::new();
        for window in &mut self.windows {
            for workspace in &mut window.workspaces {
                let panes = workspace.layout.panes();
                if panes.iter().any(|pane| pane.0 > LARGEST_PANE) {
                    return Err("a pane number is too large".into());
                }
                if let Some(twice) = panes.iter().find(|p| !seen.insert(**p)) {
                    return Err(format!("pane {} is in two workspaces", twice.0));
                }
                workspace.panes.retain(|pane, _| panes.contains(pane));
                for pane in &panes {
                    workspace.panes.entry(*pane).or_default();
                }
                let focus = workspace.focus.filter(|pane| panes.contains(pane));
                workspace.focus = focus.or(panes.first().copied());
            }
            window.place = window.place.take().filter(Place::makes_sense);
            // What is shown changes when workspaces in front of it disappear.
            let shown = window.active;
            let empty_before = window
                .workspaces
                .iter()
                .take(shown)
                .filter(|w| w.layout.is_empty())
                .count();
            window.workspaces.retain(|w| !w.layout.is_empty());
            window.active = (shown - empty_before).min(window.workspaces.len().saturating_sub(1));
        }
        self.windows
            .retain(|w| !w.workspaces.is_empty() || w.place.is_some());
        Ok(())
    }
}
