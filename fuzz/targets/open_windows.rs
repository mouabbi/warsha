//! Any file of open windows is refused, or read as something that is the same after saving.
#![no_main]

use std::collections::BTreeSet;

use libfuzzer_sys::fuzz_target;
use warsha_core::document::{Document, parse};
use warsha_core::layout::Rect;
use warsha_core::workspace::OpenWindows;

fuzz_target!(|file: &[u8]| {
    let Ok(open) = parse::<OpenWindows>(file) else {
        return;
    };
    let mut seen = BTreeSet::new();
    for window in &open.windows {
        // Without workspaces, a window only has its place.
        let is_empty = window.workspaces.is_empty();
        assert!(window.active < window.workspaces.len() || is_empty && window.active == 0);
        assert!(!is_empty || window.place.is_some());
        for workspace in &window.workspaces {
            let panes = workspace.layout.panes();
            assert!(panes.iter().all(|pane| seen.insert(*pane)));
            assert!(workspace.focus.is_some_and(|pane| panes.contains(&pane)));
            assert!(panes.iter().all(|pane| workspace.panes.contains_key(pane)));
            let shown = workspace.layout.visible(Rect::new(1200.0, 800.0)).len();
            assert_eq!(
                shown,
                if workspace.layout.zoomed().is_some() {
                    1
                } else {
                    panes.len()
                }
            );
        }
    }
    let mut saved = serde_json::to_value(&open).expect("it can be saved");
    saved["version"] = OpenWindows::VERSION.into();
    let saved = serde_json::to_vec(&saved).expect("it can be saved");
    assert_eq!(parse::<OpenWindows>(&saved), Ok(open));
});
