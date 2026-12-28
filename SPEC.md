# Warsha: specification

A fast, light, native Windows terminal for running coding agents, on this PC and on SSH servers. It reproduces the interface and features of [Govi](https://github.com/govijr/govi-terminal) (macOS), written from scratch in Rust, and adds remote sessions that survive disconnection and media paste over SSH.

- **Working name:** Warsha ("workshop" in Arabic). The final name is decided in task T00.
- **Licence:** MIT, open source on GitHub.
- **Written:** 2026-12-26.
- **Companion file:** [TASKS.md](TASKS.md) has the work plan, microtasks, tests and review pipeline.

## 1. Goals

1. **Same interface as Govi.** Same layout, sizes, colours, menus and behaviour, adapted only where Windows requires it.
2. **Same features as Govi.** Section 4 lists every one. Features tied to macOS get a Windows equivalent.
3. **SSH sessions that stay alive.** Connect to a server, see the sessions already running there, and reopen them.
4. **Nothing important is lost.** Closing the app, losing the network or shutting down the PC never stops remote work, and local work comes back as far as Windows allows.
5. **Paste any file into a terminal,** including into an agent running on a server.
6. **Very fast and very light,** measured by the budgets in section 3.

### Not in version 1

- macOS or Linux desktop builds. Linux matters only as a remote server.
- Hosted accounts, cloud sync or telemetry.
- A plugin store. Mods are folders, as in Govi.

## 2. Words used here

| Word | Meaning |
|---|---|
| Pane | One rectangle in a window: terminal, browser, editor or mod |
| Workspace | A layout of panes, shown as one group in the sidebar |
| Session | A running program and its screen, which can exist without a visible pane |
| Host | A machine reached over SSH |
| hc | [herdr-core](https://github.com/herdrdev/herdr-core), the background program that owns sessions |
| Agent | A command-line coding assistant: Claude Code, Codex, Cursor, Pi, Grok, OpenCode |

## 3. Speed and size

### What "1000 times faster, 100 times smaller" means here

The wish is: feel instant, and use almost nothing. The literal ratio is not physically possible. Govi's app is about 21 MB, so 100 times smaller would be 0.2 MB, less than one font. A 60 Hz screen shows a new image only every 16.7 ms, so no terminal can look 1000 times faster than another good one.

The project therefore uses hard limits that a machine checks on every change. A change that breaks a limit is not merged.

### Measured on the reference laptop, 2026-12-26

Core i7-7600U (2 cores), Intel HD 620, 16 GB memory, Windows 10 build 19045, 60 Hz.

| Measure | Empty GPUI window (release build) | Windows Terminal |
|---|---|---|
| Program size | 12 MB | 18.5 MB installed |
| Private memory | 29 to 31 MB | 28 MB, one reading, with its console host |
| Start to first drawing | 0.38 to 0.50 s, and 0.96 s on the very first run | Not measured |
| Idle processor use over 60 s | 0.495% of the whole processor | Not measured |

This proves the base is light. It does not include a terminal, fonts or features yet. Idle use is already at the P7 limit with nothing changing on screen, so milestone 0 must find the cause.

### Limits

These values are provisional until the end of milestone 0. The maintainer then confirms or corrects them once, and after that they can only become stricter.

| ID | Measure | Limit | Stretch goal |
|---|---|---|---|
| P1 | Program file | 20 MB | 15 MB |
| P2 | Installer, without hc | 12 MB | 8 MB |
| P3 | Private memory, one terminal | 60 MB | 45 MB |
| P4 | Extra private memory per terminal, 10,000 lines of history | 12 MB | 6 MB |
| P5 | Warm start to window drawn | 600 ms | 400 ms |
| P6 | Keypress to screen, added by the app | 1 frame at 60 Hz | Half a frame |
| P7 | Idle processor use, window visible, nothing changing | 0.5% | 0.1% |
| P8 | Printing a 100 MB text file | As fast as Windows Terminal | Twice as fast |
| P9 | Window response during P8 | No frame over 33 ms | No frame over 17 ms |
| P10 | Switching workspace | 1 frame | 1 frame |

Memory for shells, agents, hc and WebView2 is reported separately, never hidden.

### Rules that keep it fast

- No work on the interface thread longer than 4 ms. Files, Git, network and parsing run elsewhere.
- Draw only when something changed. No timer draws an unchanged screen.
- Merge all output received during a frame into one drawing.
- Hidden terminals keep reading output but never draw.
- Store history compactly: plain rows do not carry per-cell colour data.
- Load browser, editor, themes list and task panel only when first opened.
- Every new dependency states its size cost in the pull request.

## 4. Features

**Kind:** `Same` = as Govi. `Adapted` = Windows equivalent. `New` = not in Govi.
**Version:** `0.x` numbers match the milestones in TASKS.md.

### Terminal

| ID | Feature | Kind | Version |
|---|---|---|---|
| F01 | GPU text, true colour, Unicode, emoji, font fallback, optional ligatures | Same | 0.1 |
| F02 | PowerShell, cmd, Git Bash and WSL detected automatically | Adapted | 0.1 |
| F03 | Selection, copy, paste, bracketed paste, warning before pasting several lines into a plain shell | Same | 0.1 |
| F04 | History, find in output | Same | 0.1 |
| F05 | Mouse support, links, `Ctrl+Click` on web addresses and file paths | Same | 0.1 |
| F06 | Input methods and all keyboard layouts, including French AZERTY and Arabic | Adapted | 0.1 |
| F07 | Font, size 10 to 28, spacing, padding, line height, weight, cursor shape and blinking | Same | 0.2 |
| F08 | 9 Govi presets and the full iTerm2 theme collection, with search and light/dark filter | Same | 0.2 |
| F09 | Inline suggestions: dimmed text accepted with Tab | Adapted | 0.6 |
| F60 | Optional ranking of suggestions by Jev with the user's own key, off by default | Same | 0.6 |

### Workspaces and layout

| ID | Feature | Kind | Version |
|---|---|---|---|
| F10 | Split right and below, resize, zoom, equalize, close, undo a layout change | Same | 0.2 |
| F11 | Drag a pane to an edge to split, or to the centre to swap, also between workspaces | Same | 0.2 |
| F12 | Floating panes that can be minimised | Same | 0.6 |
| F13 | Sidebar: open projects, saved projects, remote hosts, background sessions, saved commands | Same | 0.2 |
| F14 | Sidebar grouping by project, agent, machine or status, with filter | Same | 0.2 |
| F15 | Command palette, terminal search, back and forward history, focus mode | Same | 0.2 |
| F16 | Editable shortcuts with conflict checks | Same | 0.2 |
| F17 | Layout, names and folders restored at start | Same | 0.2 |
| F18 | Project templates | Same | 0.6 |
| F19 | Backgrounds: Quiet, Aurora, Image, with blur and tint. Launch animation, off by default | Same | 0.6 |

### Sessions and SSH

| ID | Feature | Kind | Version |
|---|---|---|---|
| F20 | Saved hosts, aliases from `~/.ssh/config`, Tailscale devices with online status | Same | 0.3 |
| F21 | **List of sessions running on each host, with status, folder and last activity** | New | 0.3 |
| F22 | **Reopen any remote session with its screen and history** | New | 0.3 |
| F23 | **Automatic reconnection after network loss or sleep** | New | 0.3 |
| F24 | Local programs keep running after the app closes | Same | 0.3 |
| F25 | **After a PC restart: layout, last screen and one-click agent resume** | New | 0.3 |
| F26 | Existing `tmux` sessions on a host can be listed and opened | New | 0.3 |

### Media

| ID | Feature | Kind | Version |
|---|---|---|---|
| F30 | **Paste an image from the clipboard into a local agent** | New | 0.4 |
| F31 | **Paste an image into an agent running over SSH** | New | 0.4 |
| F32 | **Paste or drop any file type, one or several** | New | 0.4 |
| F33 | Preview card with name, size, progress and cancel | New | 0.4 |
| F34 | Preview of a linked image, PDF or text file | Adapted from Quick Look | 0.6 |
| F35 | Images drawn inside terminal output (Kitty graphics, Sixel). `alacritty_terminal` has no support, so this needs an engine change | New | After 1.0 |

### Agents

| ID | Feature | Kind | Version |
|---|---|---|---|
| F40 | Launcher that finds installed agents, with setup help for missing ones | Same | 0.5 |
| F41 | Start an agent in a new Git worktree | Same | 0.5 |
| F42 | Status: working, needs input, done, error | Same | 0.5 |
| F43 | Notifications menu, Windows notifications, taskbar badge, jump to the next waiting agent | Adapted | 0.5 |
| F44 | Remaining usage rings per agent | Same | 0.6 |
| F45 | Start and resume agents on a host as easily as on the PC | New | 0.5 |

### Git, tasks and tools

| ID | Feature | Kind | Version |
|---|---|---|---|
| F50 | Changes panel: file tree, unified and side-by-side diff, stage, commit, push | Same | 0.5 |
| F51 | Branch and worktree menu in the bottom dock | Same | 0.5 |
| F52 | GitHub issues to agent briefs, pull request checks, reviews, comments, creation | Same | 0.6 |
| F53 | Linear issues, comments and status | Same | 0.6 |
| F54 | Browser pane with element picker and local server detection | Same, with WebView2 | 0.6 |
| F55 | Editor pane with file tree | Same, native editor | 0.6 |
| F56 | Command line `warsha` and MCP server to control panes, terminals and browser | Same | 0.6 |
| F57 | Mods: panes, commands, shortcuts, events, link handlers, background service | Same | 0.7 |
| F58 | Android emulator and WSL panes | Replaces iPhone simulator and virtual Mac | 0.7 |
| F59 | "Open in Warsha" in the Explorer menu | Replaces the Finder service | 0.7 |

### Left out

| Govi feature | Reason |
|---|---|
| VS Code and browser running inside a terminal split | Replaced by the native editor (F55) and browser (F54) panes |
| iPhone simulator and virtual Mac | Exist only on macOS; replaced by F58 |
| macOS secure keyboard entry | No Windows equivalent |

## 5. Interface

The reference is Govi's source at commit `83e3f9c`, folder `app/macos/Sources/Features/Terminal/`. Sizes below are Govi's points, used as Windows logical pixels at 100% scaling. When this section and the source disagree, the source wins, except for the changes in 5.7. Task T00 downloads this source and takes reference images from its demo video. An image becomes "approved" when the maintainer accepts Warsha's own screenshot beside it.

### 5.1 Main window

```text
+--------------------------------------------------------------------------+
| (o)(o)(o) logo   [sidebar|palette] [<|>]        [tasks bell + focus set] |  48 high
|+----------------+ -------------------------------------------------------|
|| Workspaces ☰+ +| | + PowerShell ~        | + Claude Code ~  [▯▯][▭][x] ||  pane header 30
|| Open projects  | |                       |                             ||
|| v Home         | |  terminal             |  terminal                   ||
||   > PowerShell | |                       |                             ||
||   * Claude     | |                       |                             ||
|| Saved projects | |                       |                             ||
|| Remote         | |                       |                             ||
|| Background     | |                       |                             ||
|| ______________ | |                       |                             ||
|| Saved commands | |                       |          [git|tree|usage o o]||  dock 42
|+----------------+--------------------------------------------------------|
+--------------------------------------------------------------------------+
```

| Part | Values |
|---|---|
| Top bar | 48 high, 12 margin at the right, 16 at the left |
| Button groups | 34 high capsules, 3 horizontal padding, icons 13.5 in an 18 box |
| Sidebar | 228 wide by default, resizable, at most 28% of the window or 170, whichever is larger; 14 bottom margin |
| Sidebar title | "Workspaces", 14 semibold, row 46 high |
| Section label | 11 semibold, 22 high, muted at 70% |
| Sidebar row | 28 minimum height, 6 inner padding, 16 indent per level, 16 icon, 12.5 text, 10.5 second line |
| Selected row | Accent at 20%, radius 8, border accent at 28% and 0.5 wide |
| Hovered row | Text colour at 6% |
| Pane header | 30 high, 12 text, 12 left and 6 right padding; buttons appear on hover or when active |
| Active split pane | 1 line at the top in the separator colour |
| Terminal padding | 14 on each side, text 14 JetBrains Mono, line height +8% |
| Bottom dock | 42 high row, aligned right |
| Window at first start | 140 columns by 38 rows |

### 5.2 Menus and panels

| Part | Values |
|---|---|
| Floating panel | Radius 16, thin light rim, shadow black 28%, blur 24, offset 12 |
| Menu row | 32 high, 10 side padding, 18 icon column, hover radius 9 at 9% |
| `+` menu | 290 wide, 46 from the top, 12 from the right |
| Notifications menu | 380 wide, rows 68 high, list up to 360 high |
| Search panel | 600 wide, 34 from the top |
| Git panel | 820 by 560 floating, or full terminal area; file tree 280 or 320 |
| Settings | Inside the terminal area; left column 185. Sections: Appearance, Background, Terminal, Suggestions, Agents, Browser, Editor, Connections, Mods, Shortcuts |

The `+` menu contains, in order: New workspace, Project templates, Start an agent (task label, worktree switch, branch name, agent list), Connect to a remote host, Browser, Editor, Remote hosts, Add project.

### 5.3 Colours

- Interface colours are computed from the terminal theme with Govi's `GoviChromePalette` formula (`GoviAppearance.swift`, between `BEGIN CHROME MATH` and `END CHROME MATH`). Port it exactly and test it on every theme.
- Text contrast is at least 4.5:1, or 7:1 in high contrast mode.
- Default theme: Graphite (dark). Paper is the default light theme. Ship all 9 presets with Govi's exact values.

| State | Mark | Colour |
|---|---|---|
| Working | 6 px dot | Accent |
| Needs input | Raised hand | Orange |
| Done | Check in a circle | Green |
| Error | Warning triangle | Red |

### 5.4 Docking

Drop zones come from the pointer position inside the target pane. Within 25% of an edge means split on that side; anywhere else means swap. The preview is inset by 3, radius 5, accent at 14% with a 1.5 border at 85%. Dragging starts after 4 px. Escape cancels. Programs are never restarted by a move.

### 5.5 Motion

Menus 0.12 s, sidebar and focus mode 0.16 s, pane buttons 0.12 s. No motion when Windows animations are off. The "working" dot changes opacity in at most 4 steps per second, so idle use stays within P7.

### 5.6 New interface for remote sessions

- **Remote section in the sidebar:** each host shows a dot (green connected, grey offline, orange needs login). Opening it lists its running sessions with agent icon, name, folder and status. Sessions already open in a pane are marked.
- **Click a session** to reopen it. The menu offers Open in split, Rename, Copy address and End session. Ending always asks first.
- **Connection lost:** the pane keeps its last screen, slightly dimmed, with "Reconnecting to box" in its header. No dialog.
- **After a PC restart:** a one-line bar in the pane: "This program ended when the PC stopped." with **Resume Claude session** and **Dismiss**.
- **Media card:** above the bottom edge of the pane; 48 thumbnail, name, size, progress and cancel.

### 5.7 Allowed differences from Govi

| Subject | Decision |
|---|---|
| Name and logo | Own name, logo and icon. Never use Govi's wordmark or the Ghostty name |
| Window buttons | Three round buttons at the left, as Govi. A setting switches to Windows buttons at the right |
| Icons | Apple's SF Symbols cannot be used on Windows. Use Lucide icons of the same shape, and redraw Govi's own sidebar icons |
| Default theme | Graphite (dark) in place of Paper |
| Interface font | Geist, under its open font licence |
| Glass effect | Solid tinted panel by default. Windows 11 blur is optional, because it costs graphics time |
| Agent logos | Use only where the owner's brand rules allow it; otherwise a neutral icon |

### 5.8 Shortcuts

`Ctrl+letter` belongs to the shell. `Ctrl+Alt` is avoided because it equals `AltGr` on French keyboards. `Alt+Shift` is avoided because Windows uses it to change keyboard layout.

| Action | Govi | Warsha |
|---|---|---|
| New workspace | Cmd+T | Ctrl+Shift+T |
| Rename workspace | None | Ctrl+Shift+U |
| New window | Cmd+N | Ctrl+Shift+N |
| Close terminal | Cmd+W | Ctrl+Shift+W |
| Close workspace | None | Ctrl+Shift+Q |
| Split right | Cmd+D | Ctrl+Shift+D |
| Split below | Cmd+Shift+D | Ctrl+Shift+S |
| Zoom pane | Cmd+Shift+Enter | Ctrl+Shift+Enter |
| Move focus | Cmd+Option+arrows | Alt+arrows |
| Command palette | Cmd+K | Ctrl+Shift+K |
| Find in output | Cmd+F | Ctrl+Shift+F |
| Changes | None | Ctrl+Shift+G |
| Search terminals | Cmd+P | Ctrl+Shift+P |
| Back and forward | None | Ctrl+Shift+O and Ctrl+Shift+I |
| Settings | Cmd+, | Ctrl+, |
| Focus mode | Cmd+Shift+F | F11 |
| Sidebar | Cmd+Option+S | Ctrl+Shift+L |
| Notifications | Cmd+Shift+A | Ctrl+Shift+A |
| Next waiting agent | Cmd+Option+J | Ctrl+Shift+J |
| Templates | Cmd+Option+T | Ctrl+Shift+M |
| Remote hosts | Cmd+Shift+R | Ctrl+Shift+R |
| Browser pane | Cmd+Shift+B | Ctrl+Shift+B |
| Editor pane | Cmd+Shift+E | Ctrl+Shift+E |
| Preview links | Cmd+Y | Ctrl+Shift+Y |
| Copy | Cmd+C | Ctrl+Shift+C, or Ctrl+C when text is selected |
| Paste text, image or file | Cmd+V | Ctrl+V |
| Paste as plain text only | None | Ctrl+Shift+V |

## 6. Architecture

```text
 Warsha.exe (Rust, one process)
 +---------------------------------------------------------------+
 | app: windows, sidebar, panes, menus (GPUI, DirectX 11)        |
 +-------------------+--------------------+----------------------+
 | term              | core               | services             |
 | status reader     | layouts, projects  | git, github, linear  |
 | alacritty_terminal| agent status       | media, agents, usage |
 | text drawing      | restore, settings  | control, mcp, mods   |
 +---------+---------+--------------------+----------------------+
           | session backend (one Rust trait)
   +-------+----------+---------------------------+
   | ConPTY           | hc on this PC (named pipe)|
   | quick local shell|     |                     |
   +------------------+     +-- SSH --> hc on the server
                                        keeps programs alive
```

### 6.1 Technology

| Part | Choice | Reason |
|---|---|---|
| Language | Rust, stable | Speed, safety, single program file |
| Interface | GPUI 0.3 through `gpui-kit` 1.1, exact versions pinned | Measured 12 MB and 29 MB; has docks, lists and an editor |
| Terminal engine | `alacritty_terminal` 0.26, behind our own trait | Mature, builds without extra tools |
| Local shells | ConPTY with Microsoft's redistributable `conpty.dll` and `OpenConsole.exe` | Needed for status replies on Windows 10; the engine loads it when present |
| Persistent sessions | hc as a separate program | Sessions, SSH, status events and file upload in one place |
| Browser | WebView2 through `gpui-webview` | Already part of Windows; nothing to ship |
| GitHub | The user's `gh` program | No token handling |
| Fallback | Tauri 2 with xterm.js | Only if milestone 0 fails |

Do not copy code from Zed's `terminal` or `terminal_view` crates: they are GPL-3.0. Govi and Ghostty code is MIT and may be ported if its copyright notice is kept in `NOTICE`.

### 6.2 Code layout

```text
crates/
  warsha-app/       windows and views only
  warsha-term/      engine trait, status reader, text drawing, input encoding
  warsha-session/   SessionBackend trait, ConPTY backend, hc backend
  warsha-core/      layouts, projects, status rules, restore, settings, themes
  warsha-services/  git, github, linear, agents, usage, media
  warsha-control/   named pipe server, command line, MCP
tests/e2e/          whole-program tests
bench/              speed and memory tests
```

`warsha-core` has no dependency on GPUI, so its rules are testable without a window.

### 6.3 Session backend

```rust
pub trait SessionBackend: Send + Sync {
    async fn list(&self) -> Result<Vec<SessionInfo>>;
    async fn start(&self, spec: StartSpec) -> Result<SessionId>;
    async fn attach(&self, id: &SessionId, size: GridSize) -> Result<SessionStream>;
    async fn end(&self, id: &SessionId) -> Result<()>;
    async fn put_file(&self, id: &SessionId, file: LocalFile, progress: Progress) -> Result<String>;
    fn events(&self) -> EventStream;
}
```

- The hc backend speaks hc's documented API in framed mode: `terminal.list`, `terminal.attach`, `events.subscribe` and the `terminal.put_*` methods. It does not run `hc attach` inside another terminal.
- hc's API is marked preview. Check `hello.features` before using an option, and pin a minimum tested version.
- hc is not bundled in the first releases. Setup explains it, asks, downloads it from its official address and checks its SHA-256.

### 6.4 Status reader

`alacritty_terminal` reports only titles and the bell. A small reader sees the output first and picks out OSC 7, 9, 9;4, 133, 777 and 7501, then passes every byte on unchanged. It must accept sequences cut at any byte, limit each sequence to 8 KB, and never fail on invalid input.

Status source order: OSC 7501 or hc status events, then OSC 9;4 and notifications, then title changes, then the bell. Govi's timing rules apply: work shorter than 3 s gives no "Done", 3 title changes in 4 s count as working, and progress without a program expires after 15 s. Screen text is never used to guess.

## 7. Sessions that survive

### What happens in each case

| Event | Program on a server | Program on this PC |
|---|---|---|
| A pane is closed | User chooses Keep running or End | Same |
| The app is closed or crashes | Keeps running | Keeps running with hc |
| Network lost, or PC asleep | Keeps running; the pane reconnects | Pauses with the PC, then continues |
| **PC shut down or restarted** | **Keeps running; open it again from the list** | Ends, because Windows stops every program. Layout, last screen and agent resume come back |
| Power cut | Keeps running | Ends. The last saved state comes back |
| Server restarted | Ends. A fresh shell and agent resume are offered | Not affected |

### Rules

- Agents and remote terminals are persistent by default. A plain local shell uses ConPTY unless "Keep new terminals running" is on.
- Claude Code starts with `--session-id <uuid>` and the ID is saved with the pane. Resume runs `claude --resume <uuid>` in the same folder and on the same host. If the ID is unknown, `claude --resume` opens Claude's own list.
- Codex resume uses `codex resume`. Other agents get a fresh shell until their resume command is confirmed.
- Nothing is re-run without a click.
- The layout is saved within 1 s of a change, by writing a temporary file and renaming it. The previous 3 versions are kept.
- The last screen of a local pane, up to 500 lines, is saved at most every 30 s when changed, encrypted for the Windows user with DPAPI. A setting turns this off.
- Host connections retry after 1, 2, 5, 10 and 30 s, then every 30 s, and at once when Windows reports the network is back.
- On Linux hosts hc asks systemd to keep programs after logout. If the server refuses, show the exact command to run.

### Hosts without hc

| Host has | Result |
|---|---|
| hc | All features |
| `tmux` only | List, open and create tmux sessions; upload by `sftp`; status may be limited |
| Neither | Plain SSH, with a clear "will not survive disconnection" mark and an offer to install hc |

### SSH security

- Use Windows' own `ssh.exe` and the user's configuration, keys and agent. Never store passwords or private keys.
- hc on Windows needs a key or SSH agent. For password-only hosts, offer guided key setup or plain SSH.
- Never disable host key checking. An unknown key is shown to the user; a changed key blocks the connection.
- Validate hosts, users, ports and folders as Govi does in `GoviRemoteModels.swift`. Pass arguments as a list, never as shell text.

## 8. Media paste

Claude Code on a server cannot see the PC's clipboard. Warsha sends the file to the server and pastes its path, which the agent can open.

```text
Ctrl+V -> clipboard has text?  yes -> normal text paste
                |no
       image or files -> save image as PNG
                |
       local pane -------------> paste local path
       WSL pane ---------------> paste /mnt/c/... path
       remote pane -> upload --> paste path on the server
```

- Accept bitmap, PNG and file lists from the clipboard, and files dropped on a pane. Any file type is accepted.
- If the clipboard has both text and an image, paste the text. The palette offers "Paste image".
- Paths are quoted for the shell in use and sent as bracketed paste. **Enter is never sent.**
- Uploads use the pane's own connection through hc. Typing continues during an upload.
- Uploads over 25 MB ask first. The limit is a setting.
- File names keep their extension; control characters, path separators and reserved Windows names are removed. A folder is refused with a message.
- Local copies live in `%LOCALAPPDATA%\Warsha\paste` and are deleted after 7 days. Remote copies follow the same rule where hc allows it.
- A failed upload pastes nothing and offers Retry.
- Images are readable by agents that support them. Video, audio and archives arrive as files; what the agent does with them depends on the agent.

## 9. Files and settings

| Content | Place |
|---|---|
| Settings, shortcuts, hosts, projects | `%APPDATA%\Warsha\settings.json` |
| Layouts and templates | `%APPDATA%\Warsha\workspaces\` |
| Saved screens, paste files, logs | `%LOCALAPPDATA%\Warsha\` |
| Linear key | Windows Credential Manager |
| Mods | `%APPDATA%\Warsha\Mods\` |

Every file has a `version` number. Older versions are migrated; newer ones are left untouched and reported. Logs never contain terminal text, commands or clipboard data.

## 10. Security

- Terminal output is untrusted. It cannot open files, run programs or write to the clipboard without a setting or a click.
- The control pipe accepts only the same Windows user. Clients get the same power as the user's shell, and the documentation says so.
- Mods are off until enabled, and run with the user's rights. Say this clearly.
- Web panes have no access to Warsha's functions. Mod pages get them only for local addresses.
- `cargo deny` checks licences and known vulnerabilities on every pull request.
- No telemetry. Any network call is listed in `PRIVACY.md`.

## 11. Must be proven first

These points are not verified yet. Milestone 0 tests them before other work.

| ID | Question | If the answer is no |
|---|---|---|
| R1 | Does our text drawing stay within P3 to P9 with a real terminal? | Improve once, then use the Tauri fallback |
| R2 | Does Claude Code's status arrive through the newer ConPTY? | Use Claude Code hooks |
| R3 | Does hc on Windows run an agent, survive closing the app, and reattach correctly? | Remote hc only; local uses ConPTY and resume |
| R4 | Does hc through SSH give list, attach, status and upload together? | `ssh.exe` with tmux and `sftp` |
| R5 | Does Claude Code open an image from a pasted path, on Windows and on a server? | Paste an explicit file mention |
| R6 | Does WebView2 work beside GPUI? It covers menus, and its example turns off DirectComposition | Browser opens in its own window |
| R7 | Does the AZERTY keyboard work fully, including `@ # { [ \| \ ~`? | Fix before milestone 1 |

## 12. Version 1.0 is done when

- Every feature in section 4 up to 0.7 passes its tests.
- All limits P1 to P10 pass on the reference laptop.
- A Claude session started on a server is reopened with its history after the PC is shut down and started again.
- A screenshot pasted into that remote session is read by Claude.
- Screens match the approved reference images for Paper and Graphite.
- A new user can install the app and open a first session without reading documentation.
