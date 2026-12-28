//! Starts coding agents.

use std::path::{Path, PathBuf};

use gpui_kit::{Context, Window};
use warsha_core::agents::{AGENTS, folders};
use warsha_core::layout::Side;
use warsha_session::local::Program;
use warsha_session::shells;

use super::Workbench;

impl Workbench {
    /// Not on the main thread, as a folder of `PATH` can be in the network.
    pub(super) fn look_for_agents(cx: &Context<Self>) {
        let found = cx.background_executor().spawn(async {
            let path = std::env::var_os("PATH").unwrap_or_default();
            let home = std::env::var_os("USERPROFILE").map(PathBuf::from);
            let folders = folders(std::env::split_paths(&path), home.as_deref());
            let found = AGENTS.iter().filter_map(|agent| {
                let file = agent.find(&folders, Path::is_file)?;
                Some((agent, file))
            });
            found.collect::<Vec<_>>()
        });
        cx.spawn(async move |this, cx| {
            let found = found.await;
            let _ = this.update(cx, |this, cx| {
                if this.agents != found {
                    this.agents = found;
                    this.renew_palette(cx);
                }
            });
        })
        .detach();
    }

    /// Beside the active terminal and in its folder, or in a new workspace when there is no room.
    pub(super) fn start_agent(&mut self, file: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let Some(file) = file.to_str() else {
            return;
        };
        let mut program = Program {
            arguments: shells::powershell_with(file),
            ..self.program.clone()
        };
        // The files that `npm` makes run `node` by its name, and Windows would look for it in the
        // current folder first, which can be the repository of a stranger.
        let name = "NoDefaultCurrentDirectoryInExePath";
        program.environment.insert(name.into(), "1".into());
        let active = self.spaces.active();
        let folder = active.and_then(|pane| self.folder(pane, cx));
        let beside = active.and_then(|pane| self.spaces.split(pane, Side::Right, self.area));
        let pane = beside.unwrap_or_else(|| self.spaces.add());
        self.start(pane, folder, program, window, cx);
    }
}
