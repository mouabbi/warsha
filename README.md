# Warsha

[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
![Platform: Windows](https://img.shields.io/badge/platform-Windows%2010%20%7C%2011-lightgrey.svg)
![Status: early development](https://img.shields.io/badge/status-early%20development-orange.svg)

Warsha is a native Windows terminal workspace for working with coding agents,
written in Rust. It brings the interface and features of
[Govi](https://github.com/govijr/govi-terminal), a macOS terminal, to Windows,
and adds SSH sessions that keep running when you leave and file paste into
remote sessions. "Warsha" means "workshop" in Arabic.

> **Status:** early development. You can open several terminals side by side,
> move them with the mouse, group them in named workspaces, find and copy text,
> open links, start a coding agent or another shell such as Git Bash, see which
> program works or waits for you, look at the changes in a Git repository,
> commit and push them, and choose one of more than 1300 themes. The
> workspaces, their folders and shells come back at the next start. All this
> runs on GitHub's Windows machines, but nobody has tested it on a real PC or
> with a real agent yet, so there is no release.
> The features below are the plan, and [TASKS.md](TASKS.md) shows what is done.

![Warsha: a sidebar with one workspace, a PowerShell terminal, and two of Git Bash beside it](docs/images/window.png)

![The changes of a Git repository: three files with check marks, old and new lines side by side, and a field for the message of the commit](docs/images/changes.png)

![The settings beside a terminal: a gallery of themes with a search, light and dark, and the size of the text](docs/images/themes.png)

![Two workspaces: a hand marks the terminal where a program waits for an answer, a dot the one that works](docs/images/status.png)

*Warsha today, on a GitHub Windows machine.*

## What it will do

- Sidebar of workspaces, draggable split panes and floating panes
- Status and notifications for Claude Code, Codex and other agents
- List the sessions running on your servers and reopen them with their history
- Bring back your layout and last screens after a PC restart
- Paste an image or any file into a terminal, on this PC or over SSH
- A panel to check, commit and push what an agent changed
- Agents in Git worktrees, and GitHub and Linear tasks

## Speed and size

Every limit is written in [SPEC.md](SPEC.md#3-speed-and-size) and will be
checked before each milestone. So far only an empty window has been measured,
on a 2-core laptop from 2017:

| Measure | Empty window | Limit for the app |
| --- | --- | --- |
| Program file | 12 MB | 20 MB |
| Private memory | 29 MB | 60 MB with one terminal |
| Start to first drawing | about 0.4 s | 0.6 s |

## Repository layout

| Path | What it is |
| --- | --- |
| [`SPEC.md`](SPEC.md) | What Warsha must do: features, interface, architecture, limits |
| [`TASKS.md`](TASKS.md) | Milestones, tasks, tests and the review pipeline |
| [`docs/DECISIONS.md`](docs/DECISIONS.md) | Choices made, and open questions |
| `crates/` | The code: rules, terminal, sessions, Git, and the window |
| [`AGENTS.md`](AGENTS.md) | Rules for coding agents working on this project |

## Building

Install [Rust](https://rustup.rs), [just](https://just.systems),
[cargo-nextest](https://nexte.st) and
[cargo-deny](https://embarkstudios.github.io/cargo-deny/), then:

| Command | Does | Where |
| --- | --- | --- |
| `just check` | Format, lint, tests, licences | Windows, Linux |
| `just size` | Release build and size check | Windows |
| `just bench` | Speed and memory, next to Windows Terminal | Windows |

On Windows, GPUI also needs the Visual Studio C++ build tools with the Windows
SDK. The `just` commands download Microsoft's console host: `conpty.dll` and
`OpenConsole.exe` have to stay beside `warsha.exe`. On Linux only the crates without a window are built.

## Contributing

Contributions are welcome. Please read [CONTRIBUTING.md](CONTRIBUTING.md) and
follow our [Code of Conduct](CODE_OF_CONDUCT.md). To report a security problem,
see [SECURITY.md](SECURITY.md) instead of opening a public issue.

## License

Warsha is licensed under the [MIT License](LICENSE). Credits are in
[NOTICE](NOTICE).

Warsha is an independent project. It is not affiliated with or endorsed by
Govi or Ghostty.
