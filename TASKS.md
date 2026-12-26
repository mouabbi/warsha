# Warsha: tasks for AI agents

Read [SPEC.md](SPEC.md) first. It says **what** to build. This file says **in which order**, and how each piece is tested and reviewed.

## 1. Rules for every agent

1. Take the first unchecked task whose dependencies are done. Work on one task at a time.
2. One task = one branch = one pull request. Branch name: `t12-short-name`.
3. Do the microtasks in order. Commit after each one, with its number: `T12.3 parse split OSC sequences`.
4. Write the test before the code whenever the result can be tested.
5. Never claim something works without running it. Paste the command and its result in the pull request.
6. If the spec is wrong or unclear, stop and write the question in `docs/DECISIONS.md`. Do not invent a feature.
7. Do not weaken a test, a limit or a lint to make a change pass. Limits P1 to P10 are provisional until T06; only the maintainer changes them there.
8. Do not add a dependency without giving its licence, its size cost and the reason.
9. Do not copy GPL code. When porting Govi or Ghostty code, keep the MIT notice in `NOTICE`.
10. Tick the box here only after the pull request is merged.

**Without Windows:** a task that needs a real Windows screen, a speed measurement on the reference laptop or a PC restart can be prepared on Linux and compiled in CI, but its box stays unticked until a person has run it on Windows. Tasks whose code does not depend on milestone 0 may be done before it: T10.2 to T10.5, T20.1, T20.2, T22.1, T22.2, T23.1, T26.1, T27.1, T30.1, T30.2, T30.5, T32.1, T40.4, T51.1, T51.2, T52.1 and T52.2.

## 2. Pipeline for each task

```text
 plan -> tests -> build -> self-check -> review by a new agent -> fix -> CI -> merge
                              ^                                    |
                              +------------------------------------+
```

| Step | Who | Must produce |
|---|---|---|
| Plan | Builder | 5 to 15 lines in the pull request: files, risks, tests |
| Tests | Builder | Tests that fail for the right reason |
| Build | Builder | Smallest change that passes |
| Self-check | Builder | Output of `just check`, plus a screenshot for interface work |
| Review | **A different agent that did not see the builder's reasoning** | Findings with file, line, failure case and severity |
| Fix | Builder | Every blocking finding fixed, or answered with proof |
| CI | GitHub Actions | All jobs green |
| Merge | Maintainer | Squash merge, then the box is ticked |

After 2 failed review rounds on the same problem, stop and ask the maintainer.

### Review checklist

- [ ] Matches the feature IDs named in the task, with nothing extra
- [ ] Tests would fail if the feature were broken
- [ ] No blocking work on the interface thread, and no drawing while idle
- [ ] Errors are shown to the user or logged, never ignored
- [ ] Untrusted input is limited and validated: terminal output, file names, hosts, JSON
- [ ] No secret, terminal text or clipboard data in logs
- [ ] Works with AZERTY, 100% and 150% scaling, light and dark themes
- [ ] Names, comments and documentation are clear to a new contributor

### Commands

| Command | Does |
|---|---|
| `just check` | Format check, clippy with warnings as errors, unit tests, licence check |
| `just e2e` | Whole-program tests on this PC |
| `just e2e-ssh` | The same against a Linux server in a container or WSL |
| `just bench` | Limits P1 to P10; writes `bench/results/<date>.json` |
| `just shots` | Takes interface screenshots and compares them with the approved ones |

### Test levels

| Level | Tool | Runs |
|---|---|---|
| Unit | `cargo nextest` | Every pull request |
| Random input | `proptest`, and `cargo fuzz` for the status reader and layout files | Every pull request (short), weekly (long) |
| Interface | GPUI headless tests and screenshots | Every pull request |
| Whole program | Real shells and a fake agent program that sends known signals | Every pull request |
| SSH | Linux container with OpenSSH, hc and tmux | Linux job on every pull request; from Windows before release |
| Speed | `just bench` on the reference laptop | Before each milestone; size check on every pull request |
| Real agents | Manual list in `docs/MANUAL-TESTS.md` | Before each milestone |

CI never uses real accounts, keys or paid agent calls.

### A task is done when

All microtasks are ticked, its "Done when" line is proven, `just check` passes, the review has no blocking finding, limits still pass, and `CHANGELOG.md` is updated.

## 3. Milestones

| Milestone | Result | Tasks |
|---|---|---|
| 0.0 Proof | The risky points work, or the plan changes | T00 to T06 |
| 0.1 Terminal | A good daily terminal | T10 to T15 |
| 0.2 Interface | Looks and moves like Govi | T20 to T27 |
| 0.3 Sessions and SSH | Remote work survives everything | T30 to T36 |
| 0.4 Media | Paste any file, local or remote | T40 to T43 |
| 0.5 Agents and Git | Full agent workflow | T50 to T55 |
| 0.6 Tools | Remaining Govi features | T60 to T68 |
| 0.7 Mods and Windows | Extensions and system integration | T70 to T72 |
| 1.0 Release | Public, documented, installable | T80 to T83 |

---

## Milestone 0.0: Proof

Code here may be rough and lives in `spikes/`. The result is an answer with numbers, written in `docs/DECISIONS.md`.

### T00 Project start
Depends on: nothing
- [ ] T00.1 Maintainer confirms the name; check GitHub, crates.io, winget, domain and trademark search
- [x] T00.2 Create the Cargo workspace from SPEC 6.2 with empty crates
- [x] T00.3 Pin the Rust version, `gpui-kit`, `alacritty_terminal`; commit `Cargo.lock`
- [x] T00.4 Add `justfile`, `rustfmt.toml`, clippy settings and `deny.toml`
- [x] T00.5 Add `LICENSE` (MIT), `NOTICE` (Govi, Ghostty, fonts, icons, themes), `README.md`, `AGENTS.md` with section 1 of this file, and `CLAUDE.md` pointing to it
- [x] T00.6 Clone `https://github.com/govijr/govi-terminal` at commit `83e3f9c` into `reference/govi/`, ignored by Git, and extract still images from `web/public/govi-terminal-v3.mp4` into `reference/shots/`
- [x] T00.7 Add CI on `windows-latest`: format, clippy, tests, licences, release size

**Done when:** a clean clone passes `just check` locally and in CI.

### T01 One real terminal (R1)
Depends on: T00
- [ ] T01.1 Start PowerShell through `alacritty_terminal` with the redistributable ConPTY beside the program
- [ ] T01.2 Draw the grid with GPUI: cached glyphs, background rectangles, cursor
- [ ] T01.3 Send keys, resize, and mouse wheel
- [ ] T01.4 Merge output per frame, and stop drawing when nothing changes
- [ ] T01.5 Check Claude Code by eye: colours, box lines, accents, emoji, resize

**Done when:** Claude Code is usable for 15 minutes with no visible defect.

### T02 Speed test tool
Depends on: T01
- [ ] T02.1 Measure size, start time, private memory and idle processor use
- [ ] T02.2 Measure 100 MB output time and longest frame
- [ ] T02.3 Measure keypress to frame inside the app
- [ ] T02.4 Run the same output test in Windows Terminal, 5 runs each, and report the median
- [ ] T02.5 Find why an empty GPUI window uses 0.495% of the processor when idle, and fix or report it
- [ ] T02.6 Write results as JSON and as a table

**Done when:** `just bench` gives results within 10% between two runs, and R1 is answered.

### T03 Agent status through ConPTY (R2)
Depends on: T01
- [ ] T03.1 Read the program status protocol (OSC 7501) from its published specification
- [ ] T03.2 Answer its support question and log the reports of the installed Claude Code
- [ ] T03.3 Repeat with Windows' built-in ConPTY and record the difference
- [ ] T03.4 Record working, permission request, done and error as test files, without private text

**Done when:** R2 is answered with the recorded files.

### T04 hc on this PC and over SSH (R3, R4)
Depends on: T01
- [ ] T04.1 Install hc on the PC and on a test Linux server; note versions, size and memory
- [ ] T04.2 Connect to its named pipe, call `hello`, list and attach to a terminal
- [ ] T04.3 Close the test program, open it again and reattach; compare the screens
- [ ] T04.4 Repeat with a server terminal through `hc machine add`
- [ ] T04.5 Cut the network for 60 s during output, then reconnect
- [ ] T04.6 **Restart the PC while Claude works on the server; reattach afterwards**
- [ ] T04.7 Upload a 5 MB file while typing in the same terminal
- [ ] T04.8 Subscribe to status events for local and remote agents

**Done when:** R3 and R4 are answered, each step with its result.

### T05 Pasted image path (R5)
Depends on: T01
- [ ] T05.1 Paste a Windows image path into local Claude Code; ask it to describe the image
- [ ] T05.2 Repeat with a path on the server
- [ ] T05.3 Repeat with spaces, accents and quotes in the name
- [ ] T05.4 Record which path form works for each installed agent

**Done when:** R5 is answered with a table of agents and path forms.

### T06 Browser, keyboard and decision (R6, R7)
Depends on: T01 to T05
- [ ] T06.1 Put a WebView2 page in a split; test focus, resize, scaling and an open menu
- [ ] T06.2 Measure memory and speed with DirectComposition on and off
- [ ] T06.3 Type every AltGr character and dead key on AZERTY; test Arabic input and the emoji panel
- [ ] T06.4 Write one decision per risk R1 to R7, propose final limits P1 to P10, and update SPEC.md

**Done when:** the maintainer approves "continue with GPUI" or "use the fallback".

---

## Milestone 0.1: Terminal

### T10 Engine and status reader
Depends on: T06. Features: F01, F42
- [ ] T10.1 Define the engine trait and wrap `alacritty_terminal`
- [x] T10.2 Write the status reader for OSC 7, 9, 9;4, 133, 777 and 7501
- [x] T10.3 Test every sequence cut at every byte position
- [x] T10.4 Enforce the 8 KB limit and test invalid input with random data
- [x] T10.5 Write the 7501 reply, and prove other bytes pass unchanged

**Done when:** recorded Claude files give the right events and 10 minutes of fuzzing finds no crash.

### T11 Text drawing
Depends on: T10. Features: F01
- [ ] T11.1 Glyph cache with a memory limit
- [ ] T11.2 Bold, italic, underline styles, strikethrough, dim, inverse
- [ ] T11.3 Wide characters, emoji, combining marks, font fallback
- [ ] T11.4 Draw box and block characters as shapes, with no gaps
- [ ] T11.5 Cursor shapes, selection, scaling from 100% to 200%
- [ ] T11.6 Redraw only changed rows

**Done when:** approved screenshots match, and P6, P8 and P9 pass.

### T12 Input
Depends on: T10. Features: F06
- [ ] T12.1 Key encoding, including the Kitty keyboard protocol and win32 input mode
- [ ] T12.2 AltGr, dead keys and layout changes
- [ ] T12.3 Input method composition shown at the cursor
- [ ] T12.4 Mouse reporting, with Shift to select instead

**Done when:** the key table test passes for US, French and Arabic layouts.

### T13 Shells
Depends on: T10. Features: F02
- [ ] T13.1 Find PowerShell 5 and 7, cmd, Git Bash and WSL distributions
- [ ] T13.2 Start in a chosen folder, with a clean environment
- [ ] T13.3 Shell integration for folder and prompt marks, without editing user files
- [ ] T13.4 End the whole process tree on close

**Done when:** each shell starts, reports its folder and leaves no process behind.

### T14 Selection, copy, search and links
Depends on: T11, T12. Features: F03, F04, F05
- [ ] T14.1 Select by character, word, line and block; scroll while selecting
- [ ] T14.2 Copy without false line breaks; paste with bracketed mode
- [ ] T14.3 Warn before pasting several lines into a plain shell
- [ ] T14.4 Find in output with next and previous
- [ ] T14.5 Detect links and `file:line:column`; open with Ctrl+Click

**Done when:** a wrapped 300-character command copies back as one line.

### T15 Compact history
Depends on: T11
- [ ] T15.1 Measure real memory for 10,000 lines
- [ ] T15.2 Compact old rows if P4 fails
- [ ] T15.3 Test 20 terminals of 10,000 lines

**Done when:** P3 and P4 pass. **Release 0.1.**

---

## Milestone 0.2: Interface

For every task here, compare with Govi's source and the demo video at the same window size, in Paper and Graphite.

### T20 Colours, themes and fonts
Depends on: T11. Features: F07, F08
- [x] T20.1 Port the interface colour formula and test it against Govi's values
- [x] T20.2 Add the 9 presets exactly
- [ ] T20.3 Pack the iTerm2 themes into one compressed file, loaded on demand
- [ ] T20.4 Test contrast on every theme
- [ ] T20.5 Bundle Geist and JetBrains Mono; list installed monospace fonts

**Done when:** all themes pass the contrast test and P1 still passes.

### T21 Window frame and top bar
Depends on: T20
- [ ] T21.1 Window without system title bar; drag, double-click, resize, snap
- [ ] T21.2 Round window buttons at the left, and the Windows style option
- [ ] T21.3 Button groups, tooltips and keyboard focus
- [ ] T21.4 Save size and position; handle a removed monitor

**Done when:** the frame matches the approved image and Windows snapping works.

### T22 Split layout
Depends on: T21. Features: F10
- [x] T22.1 Layout tree in `warsha-core`: split, close, resize, equalize, zoom, undo
- [x] T22.2 Random operation test: no pane lost or duplicated
- [ ] T22.3 Pane header with title, folder and hover buttons
- [ ] T22.4 Move focus by direction

**Done when:** 100,000 random operations keep a valid layout.

### T23 Drag and dock
Depends on: T22. Features: F11
- [x] T23.1 Port Govi's drop zone rule and its tests
- [ ] T23.2 Drag from the pane header and from the sidebar
- [ ] T23.3 Preview, drop, Escape, and move between workspaces and windows

**Done when:** a running program keeps its process ID after every kind of move.

### T24 Sidebar
Depends on: T22. Features: F13, F14
- [ ] T24.1 Sections, rows, icons and resize handle with the exact values
- [ ] T24.2 Group by project, agent, machine and status; filter
- [ ] T24.3 Saved projects and saved commands. A saved command fills the prompt without Enter
- [ ] T24.4 Row menu, rename, collapsed counts
- [ ] T24.5 Full keyboard use and screen reader names

**Done when:** 200 rows scroll without a frame over 17 ms.

### T25 Palette, search, navigation and focus mode
Depends on: T24. Features: F15, F16
- [ ] T25.1 One list of actions used by menus, palette and shortcuts
- [ ] T25.2 Palette and terminal search
- [ ] T25.3 Back and forward history, focus mode
- [ ] T25.4 Shortcut recorder with conflict and reserved key checks

**Done when:** every action is reachable by keyboard.

### T26 Settings
Depends on: T25. Features: F07, F08, F16
- [x] T26.1 Settings file with version, migration and safe writing
- [ ] T26.2 Settings screen with Govi's sections and live changes
- [ ] T26.3 Theme gallery with search and filter

**Done when:** a damaged settings file is kept as a copy and the app still starts.

### T27 Restore layouts
Depends on: T22, T26. Features: F17
- [x] T27.1 Save the layout within 1 s of a change, keeping 3 older versions
- [ ] T27.2 Restore windows, panes, folders and names, and run nothing
- [ ] T27.3 Test a kill during saving, missing folders and removed drives

**Done when:** 100 forced stops at random moments always restore a valid layout. **Release 0.2.**

---

## Milestone 0.3: Sessions and SSH

### T30 hc connection
Depends on: T27. Features: F24
- [x] T30.1 Framed protocol reader and writer, tested with recorded traffic
- [x] T30.2 Feature negotiation, credit flow and repaint after falling behind
- [ ] T30.3 List, start, attach, end and events
- [ ] T30.4 Guided installation with consent and SHA-256 check
- [x] T30.5 Fake hc server for tests

**Done when:** heavy output in one session does not slow another.

### T31 Persistent local sessions
Depends on: T30. Features: F24
- [ ] T31.1 Use hc for agents, and for shells when the setting is on
- [ ] T31.2 Reattach on start; "Running in background" section
- [ ] T31.3 Keep running, End or Cancel when closing

**Done when:** a program keeps its process ID after the app is killed and reopened.

### T32 Hosts
Depends on: T30. Features: F20
- [x] T32.1 Port host validation and `~/.ssh/config` reading, with their tests
- [ ] T32.2 Remote hosts screen: add, edit, delete, test
- [ ] T32.3 Tailscale devices with online status
- [ ] T32.4 First connection: show the host key; guide key setup; block a changed key

**Done when:** host names such as `-oProxyCommand=x` are refused by tests.

### T33 Remote session list and reopening
Depends on: T31, T32. Features: F21, F22
- [ ] T33.1 Connect a host through hc; offer installation there with consent
- [ ] T33.2 Show its sessions in the sidebar with status, folder and activity
- [ ] T33.3 Open, open in split, rename, end
- [ ] T33.4 Restore remote panes when the app starts
- [ ] T33.5 Show the lingering command when a server stops programs at logout

**Done when:** after a full PC restart, a remote Claude session reopens with its history in 2 clicks or fewer.

### T34 Reconnection
Depends on: T33. Features: F23
- [ ] T34.1 Detect a lost connection and dim the pane
- [ ] T34.2 Retry schedule, network events, wake from sleep
- [ ] T34.3 Decide what happens to keys typed while offline: refuse them and show it
- [ ] T34.4 Test loss for 5 s, 60 s and 10 minutes, during heavy output

**Done when:** no duplicated or missing input in 50 automatic cut tests.

### T35 Resume after a restart
Depends on: T31. Features: F25
- [ ] T35.1 Start Claude Code with a saved session ID, locally and remotely
- [ ] T35.2 Update the ID when the user changes session inside Claude, if a hook reports it
- [ ] T35.3 Save the last screen with DPAPI; show it above the new shell
- [ ] T35.4 "Resume Claude session" bar, and Codex resume
- [ ] T35.5 Test normal restart, forced restart and server restart

**Done when:** one click resumes the right conversation in the right folder.

### T36 Hosts without hc
Depends on: T33. Features: F26
- [ ] T36.1 Plain SSH pane with a clear mark
- [ ] T36.2 List, open and create tmux sessions
- [ ] T36.3 Test with hc, tmux and neither

**Done when:** all three host types work in `just e2e-ssh`. **Release 0.3.**

---

## Milestone 0.4: Media

### T40 Clipboard and drop
Depends on: T14. Features: F30, F32
- [ ] T40.1 Read text, bitmap, PNG and file lists from the clipboard
- [ ] T40.2 Save bitmaps as PNG away from the interface thread
- [ ] T40.3 Accept dropped files, without confusing them with dragged panes
- [x] T40.4 Quote paths for PowerShell, cmd, bash and WSL; clean file names
- [ ] T40.5 Delete old copies after 7 days

**Done when:** names with spaces, quotes, accents, Arabic and emoji all paste correctly, and Enter is never sent.

### T41 Upload to a host
Depends on: T33, T40. Features: F31, F32
- [ ] T41.1 Upload through hc in small pieces, with progress and cancel
- [ ] T41.2 `sftp` upload for hosts without hc
- [ ] T41.3 Paste the remote path in the pane where the paste started, even if focus moved
- [ ] T41.4 Handle full disk, lost connection and refused access

**Done when:** a 20 MB file uploads while typing stays smooth, and a cut upload pastes nothing.

### T42 Media card
Depends on: T41. Features: F33
- [ ] T42.1 Thumbnail, name, size, progress, cancel, retry
- [ ] T42.2 Several files at once; question above the size limit

**Done when:** approved screenshots match for one file, five files and an error.

### T43 Real agent check
Depends on: T42
- [ ] T43.1 Paste a screenshot into Claude Code: PowerShell, WSL, SSH with hc, SSH with tmux
- [ ] T43.2 Repeat with PDF, text, video and archive; write what each agent accepts

**Done when:** Claude describes the screenshot correctly in all four places. **Release 0.4.**

---

## Milestone 0.5: Agents and Git

### T50 Agent launcher
Depends on: T35. Features: F40, F45
- [ ] T50.1 Find agents on the PC and on hosts; allow a chosen path
- [ ] T50.2 `+` menu with the content of SPEC 5.2
- [ ] T50.3 Setup help for missing agents
- [ ] T50.4 Start on this PC or on a chosen host

**Done when:** each installed agent starts in the right folder with safe arguments.

### T51 Status and notifications
Depends on: T10, T30. Features: F42, F43
- [x] T51.1 Port Govi's status rules as a pure state machine with tests
- [x] T51.2 Combine sources in the order of SPEC 6.4
- [ ] T51.3 Notifications menu, jump to next, mark as seen
- [ ] T51.4 Windows notifications and taskbar badge
- [ ] T51.5 Optional Claude Code hooks through a small program, without changing user settings

**Done when:** the waiting agent among 5 is reached with one shortcut, including on a host.

### T52 Git service
Depends on: T27
- [x] T52.1 Run Git with an argument list, time limit, output limit and cancel
- [ ] T52.2 Read status, diff, branches and worktrees from machine-readable output
- [ ] T52.3 Watch files and refresh only visible repositories
- [ ] T52.4 Read remote repositories through the host connection

**Done when:** tests cover renames, conflicts, binary files, long paths and a repository with 50,000 files.

### T53 Agents in worktrees
Depends on: T50, T52. Features: F41
- [ ] T53.1 Create branch `<agent>/<MMdd-HHmm>` in `<repo>.worktrees/`
- [ ] T53.2 Remove a worktree only after showing uncommitted work

**Done when:** three agents work in three worktrees, and no uncommitted work can be lost silently.

### T54 Changes panel
Depends on: T52. Features: F50
- [ ] T54.1 File tree and diff, unified and side by side, for large files
- [ ] T54.2 Choose files, commit and push
- [ ] T54.3 Floating and full size

**Done when:** a 20,000-line diff scrolls within P9.

### T55 Bottom dock
Depends on: T54. Features: F51
- [ ] T55.1 Diff count, branch and worktree menu, minimised panes

**Done when:** it matches the approved image. **Release 0.5: first version for daily agent work.**

---

## Milestone 0.6: Tools

### T60 GitHub tasks
Depends on: T53. Features: F52
- [ ] T60.1 Issues and pull requests through `gh`, with fixtures for tests
- [ ] T60.2 Editable brief that starts an agent in a worktree
- [ ] T60.3 Checks, reviews, comments and pull request creation
- [ ] T60.4 Never repeat a write request automatically

**Done when:** an issue goes to a draft pull request inside the app.

### T61 Linear
Depends on: T60. Features: F53
- [ ] T61.1 Key in Credential Manager, verified before saving
- [ ] T61.2 Issues, comments and status

**Done when:** partial and failed answers are tested.

### T62 Browser pane
Depends on: T22. Features: F54
- [ ] T62.1 WebView2 pane, created on demand and freed on close
- [ ] T62.2 Address bar, local server chip, element picker
- [ ] T62.3 Hide the page while a menu covers it

**Done when:** closing the last browser pane ends all WebView2 processes.

### T63 Editor pane and preview
Depends on: T22. Features: F55, F34
- [ ] T63.1 File tree, native editor, safe saving, changed-on-disk warning
- [ ] T63.2 Open from a clicked path at the right line
- [ ] T63.3 Preview of images, PDF and text
- [ ] T63.4 Open and save files on a host

**Done when:** unsaved work is never lost on close, quit or crash.

### T64 Command line and MCP
Depends on: T33. Features: F56
- [ ] T64.1 Named pipe limited to the current user
- [ ] T64.2 Port Govi's commands: panes, terminal, browser
- [ ] T64.3 `warsha mcp` with the same commands
- [ ] T64.4 Make it available inside remote sessions only if the user allows it

**Done when:** another Windows user cannot connect, and each command has a test.

### T65 Templates and floating panes
Depends on: T27. Features: F18, F12
- [ ] T65.1 Save, edit and open templates with new session IDs
- [ ] T65.2 Detach, move, minimise and dock panes

**Done when:** a template never attaches to the original session.

### T66 Usage rings
Depends on: T50. Features: F44
- [ ] T66.1 Claude Code and Codex first, from documented sources only
- [ ] T66.2 Old values marked, server waiting times respected

**Done when:** a failed reading never shows as a current value.

### T67 Inline suggestions
Depends on: T13. Features: F09, F60
- [ ] T67.1 PowerShell through PSReadLine, with an offer to update old versions
- [ ] T67.2 Port Govi's zsh suggestions for WSL and hosts
- [ ] T67.3 Optional Jev ranking: key in Credential Manager, off by default, local order kept on any error

**Done when:** Tab still completes normally when no suggestion is visible.

### T68 Backgrounds and launch animation
Depends on: T26. Features: F19
- [ ] T68.1 Quiet, Aurora and Image with blur and tint
- [ ] T68.2 Launch animation with our own logo, off by default

**Done when:** P7 passes with every background. **Release 0.6.**

---

## Milestone 0.7: Mods and Windows

### T70 Mods
Depends on: T62, T64. Features: F57
- [ ] T70.1 Read and check `mod.json`, compatible with Govi's format where possible
- [ ] T70.2 Web and terminal panes, commands, shortcuts, events, links, service
- [ ] T70.3 Enable with a clear warning; reload on change; stop everything when disabled

**Done when:** a sample mod works, and a broken one cannot stop the app.

### T71 Emulator and WSL panes
Depends on: T70. Features: F58
- [ ] T71.1 Port Govi's Android emulator mod
- [ ] T71.2 WSL pane from the `+` menu

**Done when:** both open from the `+` menu, or explain what is missing.

### T72 Windows integration
Depends on: T27. Features: F59
- [ ] T72.1 "Open in Warsha" in Explorer, and taskbar jump list
- [ ] T72.2 Clean uninstall that keeps user data unless asked

**Done when:** installing and uninstalling leaves no registry entry. **Release 0.7.**

---

## Milestone 1.0: Release

### T80 Hardening
Depends on: T72
- [ ] T80.1 Security review of pipe, SSH, paste, mods and updates
- [ ] T80.2 Accessibility: keyboard, Narrator, high contrast
- [ ] T80.3 24-hour run with 20 terminals: memory growth under 5%
- [ ] T80.4 Test Windows 10 and 11, 100% to 200% scaling, two monitors

**Done when:** no blocking finding is open.

### T81 Packaging
Depends on: T80
- [ ] T81.1 Per-user installer and portable zip
- [ ] T81.2 Release workflow with checksums and build provenance
- [ ] T81.3 Code signing, or a clear note about the Windows warning
- [ ] T81.4 Update check that asks before installing; winget package

**Done when:** a clean Windows 10 and 11 can install, update and uninstall.

### T82 Open source files
Depends on: T81
- [ ] T82.1 README with real screenshots, features, install and honest speed table
- [ ] T82.2 `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md`, `SECURITY.md`, `PRIVACY.md`, templates
- [ ] T82.3 Credits to Govi, Ghostty, hc, GPUI, Alacritty and theme authors
- [ ] T82.4 Statement that the project is independent from Govi and Ghostty

**Done when:** a new contributor builds and tests the app using only the README.

### T83 Version 1.0
Depends on: T82
- [ ] T83.1 Run every item of SPEC section 12 and record the proof
- [ ] T83.2 Publish release notes and the final speed table

**Done when:** the maintainer publishes 1.0.

---

## 4. First message to give the agent

```text
Read SPEC.md and TASKS.md completely. Follow the rules in TASKS.md section 1.
Start with T00. The working name is Warsha; keep it in one constant.
Then do T01 to T06 in order. Stop after T06 and show me the decision table
for risks R1 to R7 with measured results. Do not start milestone 0.1 before
I approve it.
```
