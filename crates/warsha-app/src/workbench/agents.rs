//! Starts coding agents and other shells.

use std::path::{Path, PathBuf};

use gpui_kit::{Context, Window};
use warsha_core::agents::{AGENTS, folders};
use warsha_core::layout::Side;
use warsha_session::local::Program;
use warsha_session::shells::{self, Places, Shell};

use super::Workbench;

impl Workbench {
    /// Not on the main thread, as a folder of `PATH` can be in the network.
    pub(super) fn look_for_programs(cx: &Context<Self>) {
        let found = cx.background_executor().spawn(async {
            let path = std::env::var_os("PATH").unwrap_or_default();
            let home = std::env::var_os("USERPROFILE").map(PathBuf::from);
            let folders = folders(std::env::split_paths(&path), home.as_deref());
            let found = AGENTS.iter().filter_map(|agent| {
                let file = agent.find(&folders, Path::is_file)?;
                Some((agent, file))
            });
            let shells = shells::find(&Places::of_this_pc(), Path::is_file);
            (found.collect::<Vec<_>>(), shells)
        });
        cx.spawn(async move |this, cx| {
            let (agents, shells) = found.await;
            let _ = this.update(cx, |this, cx| {
                if this.agents != agents || this.shells != shells {
                    (this.agents, this.shells) = (agents, shells);
                    this.renew_palette(cx);
                }
            });
        })
        .detach();
    }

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
        let folder = self.active_folder(cx);
        self.start_beside(folder, program, window, cx);
    }

    pub(super) fn start_shell(
        &mut self,
        shell: Shell,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(file) = shell.file.to_str() else {
            return;
        };
        let folder = self.active_folder(cx);
        let mut program = Program {
            program: file.into(),
            arguments: shell.arguments,
            ..self.program.clone()
        };
        if folder.is_none() {
            program.arguments.extend(shell.at_home);
        }
        program.environment.extend(shell.environment);
        self.start_beside(folder, program, window, cx);
    }

    fn active_folder(&self, cx: &Context<Self>) -> Option<String> {
        self.spaces.active().and_then(|pane| self.folder(pane, cx))
    }

    /// Beside the active terminal, or in a new workspace when there is no room.
    fn start_beside(
        &mut self,
        folder: Option<String>,
        program: Program,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let active = self.spaces.active();
        let beside = active.and_then(|pane| self.spaces.split(pane, Side::Right, self.area));
        let pane = beside.unwrap_or_else(|| self.spaces.add());
        self.start(pane, folder, program, window, cx);
    }
}
