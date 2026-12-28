//! The coding agents that Warsha can start, and where to find them.

use std::path::{Path, PathBuf};

#[derive(Debug, PartialEq, Eq)]
pub struct Agent {
    pub name: &'static str,
    /// The file name without its ending.
    command: &'static str,
    /// The page of its makers that tells how to install it.
    pub setup: &'static str,
}

pub static AGENTS: [Agent; 6] = [
    Agent {
        name: "Claude Code",
        command: "claude",
        setup: "https://code.claude.com/docs/en/setup",
    },
    Agent {
        name: "Codex",
        command: "codex",
        setup: "https://developers.openai.com/codex/cli/",
    },
    Agent {
        name: "Cursor",
        command: "cursor-agent",
        setup: "https://cursor.com/docs/cli/installation",
    },
    Agent {
        name: "OpenCode",
        command: "opencode",
        setup: "https://opencode.ai/docs/",
    },
    Agent {
        name: "Grok",
        command: "grok",
        setup: "https://github.com/xai-org/grok-build",
    },
    Agent {
        name: "Pi",
        command: "pi",
        setup: "https://github.com/earendil-works/pi",
    },
];

/// Below the folder of the user. Installers use them, and a program that runs already does not see
/// a new `PATH`.
const USUAL: [&str; 4] = [
    r".local\bin",
    r"AppData\Roaming\npm",
    r"AppData\Local\Microsoft\WinGet\Links",
    r".bun\bin",
];

/// The folders to look in: those of `PATH`, then the usual ones. A folder that depends on where
/// one is could hold a program of a stranger, so it is left out.
pub fn folders(path: impl Iterator<Item = PathBuf>, home: Option<&Path>) -> Vec<PathBuf> {
    let usual = home
        .into_iter()
        .flat_map(|home| USUAL.iter().map(move |folder| home.join(folder)));
    path.filter(|folder| folder.is_absolute())
        .chain(usual)
        .collect()
}

impl Agent {
    /// The first file in these folders that starts the agent.
    pub fn find(&self, folders: &[PathBuf], is_file: impl Fn(&Path) -> bool) -> Option<PathBuf> {
        let files = folders.iter().flat_map(|folder| {
            // `npm` also writes a `.ps1`, which many PCs refuse to run.
            ["exe", "cmd"].map(|ending| folder.join(format!("{}.{ending}", self.command)))
        });
        files.into_iter().find(|file| is_file(file))
    }
}
