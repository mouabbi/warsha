# Decisions

Choices made while building, newest last. A choice marked **open** waits for
the maintainer.

## Open

| Date | Subject | Question | Recommendation |
|---|---|---|---|
| 2026-12-26 | Name (T00.1) | Is "Warsha" the final name? See the check below | Keep it as the working name and decide before 0.1 |

### Name check, 2026-12-26

| Place | Result |
|---|---|
| crates.io | `warsha` is free |
| GitHub | The user name `warsha` is taken; this repository is not affected |
| winget | No package found |
| Domains | `warsha.com`, `.dev` and `.app` are registered; no record found for `.io` and `.sh`; `.org` not checked |
| Other products | An App Store app for home maintenance is called "ورشة Warsha" |
| Trademarks | Not checked in any official register. A person must do this |

## Made

| Date | Subject | Decision | Reason |
|---|---|---|---|
| 2026-12-26 | Rust | 1.101.0, pinned in `rust-toolchain.toml` | Current stable; the same compiler everywhere |
| 2026-12-26 | GPUI | `gpui-kit` 1.1.0 with its `gpui-pre`, `component` and `assets` features. It brings `gpui` 0.3.0 | The versions named in SPEC 6.1, with only one copy of GPUI |
| 2026-12-26 | GPUI on Linux | Not built. It is a Windows-only dependency of `warsha-app` | The other crates stay quick to build and test on Linux |
| 2026-12-26 | Licences | Permissive licences and MPL-2.0 are accepted; GPL, LGPL and AGPL are not. `self_cell` offers Apache-2.0 or GPL-2.0, and is used under Apache-2.0 | `deny.toml` checks this on every pull request |
| 2026-12-26 | Limit P1 | 20 MB means 20,000,000 bytes | The stricter reading |
| 2026-12-26 | Task boxes | Boxes are ticked in the first commit of the next branch | A box may only be ticked after its pull request is merged |
| 2026-12-26 | Rules for agents | `AGENTS.md` links to section 1 of `TASKS.md` instead of copying it | One place to change |
| 2026-12-26 | Status protocol | OSC 7501 follows [revision 0.4](https://www.superlogical.com/rex/docs/build/program-status), including its limits. Its 4,096 byte limit applies to 7501; the 8 KB limit of SPEC 6.4 applies to the others | herdr-core reads the same protocol |
| 2026-12-26 | Full reset | The status reader also reports `ESC c`, which SPEC 6.4 does not list | OSC 7501 says a full reset removes every status record |
| 2026-12-26 | OSC 9;9 | Read as the current folder | It is how PowerShell and cmd report their folder in Windows Terminal; shown as a message it would be wrong |
| 2026-12-26 | Fuzzing | Runs on GitHub: 10 minutes each week, and when the status reader changes | It needs a nightly compiler, which the project does not use elsewhere |
| 2026-12-26 | OSC 9 with a ConEmu number | Never shown as a message, even when incomplete, such as `9;4` | Govi shows incomplete ones; on Windows they are commands, not texts |
| 2026-12-26 | Undo of a layout | Undo never ends a program by itself: it returns the old layout, and the app asks before it closes a pane that is missing there. 50 steps are kept | Govi ends such a program after 5 s, but SPEC goal 4 says nothing important is lost |
| 2026-12-26 | Narrow splits | Dragging a divider with less than 240 px for both sides gives each half | Govi has no rule for this, and its result depends on the order of its limits |
| 2026-12-26 | Pasted paths | A path that a shell cannot take safely is refused with a message: one with control characters, and in cmd one with two `%` | cmd replaces `%NAME%` even between quotes |
| 2026-12-26 | Status of a pane | When a program reports with OSC 7501, only its root record counts, or a part that needs input before the root reports. The other sources count again when the program ends, not only after a full reset | Same as hc, so that panes here and on a host agree. In a shell, the next program may not report |
| 2026-12-26 | Remote hosts | Govi's rules, and each jump host is checked by itself. Names in `~/.ssh/config` that these rules refuse, such as names with spaces, are not listed | `a,-oX` passed Govi's check of the whole list. `$` in a user name is refused, as by newer versions of OpenSSH |
| 2026-12-26 | Terminal padding | 8 by default, not the 14 of SPEC 5.1 | Govi's settings set 8, and SPEC 5 says that its source wins. To compare with the reference images in T26.2 |
| 2026-12-26 | Settings file | A damaged file is copied to `settings.json.damaged-1` and defaults are used. A file from a newer version is never written to. Values the app does not know are kept, except inside a layout | SPEC 9 |
| 2026-12-26 | File of open windows | `workspaces\open.json`, with `open.json.older-1` to `-3`. A layout is written as a flat list, because JSON readers refuse deep trees | SPEC 7 and 9 |
| 2026-12-26 | Settings file | A damaged file is copied to `settings.json.damaged-1` and defaults are used. A file from a newer version is never written to. A file that appears after the start is copied to `settings.json.found-1` before it is replaced. Values the app does not know are kept | SPEC 9 |
| 2026-12-26 | Reading output | Our own code reads the output and gives it to `alacritty_terminal`'s `Term`; its `EventLoop` is not used | Status codes must be read before the engine, and hc gives bytes, not a console |
| 2026-12-26 | Half characters | Kept back until the rest arrives | `vte` 0.15 loses the letter after a character that comes in two pieces |
| 2026-12-26 | Clipboard codes | OSC 52 is off, for reading and writing | SPEC section 10 |
| 2026-12-26 | Shift+Enter | Sends Alt+Enter (`ESC CR`) | Agents take it as a new line; to be checked with real agents in T05 |
| 2026-12-26 | Engine trait (T10.1) | A type, `Engine`, instead of a trait. Only `Engine` and its painter use `alacritty_terminal` | One engine exists; another one can take its place behind the same functions |
| 2026-12-26 | Console host | Microsoft's package `Microsoft.Windows.Console.ConPTY` 1.25.261218001, fixed by its SHA-256. A local shell does not start when `conpty.dll` is not beside the program | Without it, Windows would look for a file of that name in other folders |
| 2026-12-26 | Reading a local shell | One thread of our own drives `alacritty_terminal`'s console, which needs `unsafe` in one place to register it | The other choice is a second console crate |
| 2026-12-26 | Idle use (T02.5) | GPUI marks every window for repainting at each refresh of the screen, also when nothing changed (`begin_vsync_thread` in `gpui_platform_windows` 0.3.0). | Found by reading; probably the 0.495% of idle use. `just bench` reports the time of each thread, to confirm it on the reference laptop before we patch or report it. |
| 2026-12-26 | Limits of `alacritty_terminal` 0.26 on Windows | Two faults stay until several terminals run at once (T13): a closed terminal leaves one waiting thread and its buffer, and a console that refuses a size ends the app. We need a patch or a console part of our own then | One terminal, as in T01, is hardly touched by them |
| 2026-12-26 | Text that has nearly the colour of its background | The theme's 16 colours and its text colour are moved to a contrast of 3:1 when they have less. Exact colours, lines and blocks stay | PowerShell writes numbers in bright white, which was invisible on the default theme. Windows Terminal does the same |
| 2026-12-26 | A reported Done and OSC 7501 `clear` | A program that clears its own record, or a full reset, also removes a Done that nobody has seen. Only a result that Warsha found by itself stays | The protocol says so, and hc does the same. The notification was already shown |
| 2026-12-26 | Running Git | `core.fsmonitor` is off for Git commands of the app, because a repository can name any program there. More output than the limit is an error | Govi cuts the output, and a cut list looks complete |
| 2026-12-27 | Connection to hc | Through the input and output of `hc connect`, also on this PC, not through its named pipe | It starts hc when needed and knows the name of the pipe. Over SSH it is the same code |
| 2026-12-26 | Filters of a repository | Only filters of the user's own Git settings run while reading, such as LFS. Those that the repository's settings name do not, so its files can show as changed | Opening a folder must not run its programs (SPEC 10) |
| 2026-12-26 | Submodules | Shown when their commit changes, not for changed files inside | Git would use the settings of the submodule to look |
| 2026-12-26 | Programs of a repository | Looking at a repository runs no hook and no filter, also not Git LFS of the user. A large file can then look modified until Git itself has looked again. Not solved: `include.path` and `core.worktree` can name a place on another computer, which every Git command then opens | Git LFS starts programs that the repository's settings name, and reviews found three ways around finer rules |
| 2026-12-27 | Renamed files | The differences of a renamed file compare exactly its old and its new content. The counts use the same comparison, for at most 50 renamed files with changes. Copies are not looked for | Git looks for renames again in each command, and could show the lines of another file |
| 2026-12-27 | Warnings of Git | Status, branches and worktrees carry what Git said about things it left out. The interface has to show it | A short list would look complete |
| 2026-12-27 | Memory of Git | Not limited, only its time. The two settings with which a repository could name a file without an end are off | A real limit needs a job object of Windows. Open |
| 2026-12-27 | Folder of the main worktree | Seen from another worktree, Git guesses it from the place of its own folder. When that is the Git folder itself, the app says that it does not know. A Git folder with the name `.git` in a strange place cannot be told apart | Git does not store where the files are |
| 2026-12-27 | Web page beside GPUI (R6), provisional | Works on GitHub's Windows machine, the same with DirectComposition on and off, so it stays on. The page covers our menus, so the page is hidden while a menu is over it; its place is then white, which needs something better, such as a still picture. Keys such as F2 go only to the page while it has the focus, so Warsha has to take its shortcuts from there. In one run a simple page took 6 processes with 89 MB of private memory, besides the app; none was left after closing the app | `spikes/webview` tests this. Scaling and a real graphics card still need the reference laptop, and speed, closing only the page, and opening a menu from the page were not tested |
| 2026-12-27 | C runtime | Built into the program (`crt-static`), and the size check refuses a program that needs `vcruntime140.dll` | A new Windows does not have that file, so the program would not start |
| 2026-12-27 | hc through SSH (R4), provisional | Works on GitHub's Linux machine with hc 0.1.23 and an SSH server on the same machine: list, attach, output, a status event, and 5 MB in pieces while typing. The program went on while the SSH server was stopped for 60 s, and also after the connection was cut. `Connection` needs nothing new for it, only `ssh … hc connect` as its command | Tests in `hc_connection.rs`, run by the workflow `hc`. Not tested: `hc machine add`, starting hc through SSH, a real server, a slow network and a restart of the PC |
| 2026-12-27 | A silent SSH connection | An attached terminal alone gives no error in 60 s of silence. T34.1 can use the heartbeat that hc sends every 15 s to those who subscribe to its events, and `ServerAliveInterval` of SSH | Tested with a stopped SSH server and without typing. The heartbeat was only read in hc's source. A connection that is cut is noticed at once |
| 2026-12-27 | Status codes through the console host (R2), provisional | Warsha keeps bringing Microsoft's newer host. With it, every OSC code we tested and the bell pass, and our answer to the support question of OSC 7501 reaches the program. The host of Windows (builds 20348 and 26100) passes them too, but drops our answer when it is sent as plain bytes, so a program that asks first may never report | `spikes/conpty` tests this, with a program that reads its input as codes. Sending the answer as key records of the win32 input mode was not tried. What Claude Code really reports needs a PC |
| 2026-12-28 | Default theme | Graphite (dark) in place of Govi's Paper (white) | Asked by the maintainer. Paper stays one of the nine themes |
| 2026-12-28 | Fonts | Geist 1.10.0 and JetBrains Mono 2.304, seven unchanged files in the program, about 1.5 MB | SPEC 5.1 and 5.7. Ligatures are off, so that each sign keeps its place |
| 2026-12-28 | Closing a terminal or the window | Always asks while a program runs, also for a shell that only waits | The app cannot see yet whether something runs in the shell (T13.4). Losing the work of an agent is worse than one more click |
| 2026-12-28 | Theme panel | `Ctrl+,` opens a floating panel with the nine themes, without search or filter | All settings (T26.2) and the iTerm2 themes (T20.3) come later. Then the themes move into the settings inside the terminal area (SPEC 5.2), with search and filter (F08) |
| 2026-12-28 | Mistakes in `settings.json` while the app runs | The next change in the app saves the settings from before, keeps the changed file as a copy, and tells the user | Falling back to the defaults would lose every other setting |
| 2026-12-28 | Moving terminals with the mouse | A drag starts after 2 px, not 4. The blue area shows a part of the target as it is now, also when the terminal comes from the same workspace and both get more room | GPUI fixes the 2 px. The preview follows SPEC 5.4 |
| 2026-12-28 | Settings for text | `Ctrl+=`, `Ctrl+-` and `Ctrl+0` change the size in all terminals. The cursor is a bar at first, until a program chooses another. Thicker text, blinking and other fonts are in the file, but do nothing yet | Keys as in Windows Terminal, and for French keyboards |
| 2026-12-28 | Lines and blocks in terminals | U+2500 to U+259F are drawn as shapes, not by the font, except the three slanted lines and those with a line under or through them | No gaps between rows and cells, also with more line height, which is 8% as in SPEC 5.1 |
| 2026-12-28 | Selecting text | Two clicks take a word with its colons, so all of `C:\work\main.rs:12` or a web address. Copying ends the selection, and the next Ctrl+C goes to the program. Copied lines end as in Windows. When a program wants the mouse, Shift selects | Paths are what people copy from agents, so a word is more than in Windows Terminal. Ending the selection after a copy is as there |
| 2026-12-28 | Place of the window | In `open.json`, measured from the corner of its screen, and the window is brought back into view. Several copies of the app share the file, and the last one that moved wins | Screens have different scales and change places |
| 2026-12-28 | Theme collection | One text file in the program, 165 KB, written by `scripts/themes.py` from a fixed version of iTerm2-Color-Schemes. Three themes with a name of ours get "(iTerm2)". Their own cursor and selection colours are not used yet. The command palette shows at most 100 results. The file is read in the background after each start, not when the settings first open as SPEC 3 says: it takes too long for a click | SPEC F08 asks for the full collection |
| 2026-12-28 | Finding text | The search begins at the newest place, and Enter goes up. Large letters count only when one is typed. It counts at most 1000 places, and counts again at each step, not while output comes. The search is our own: the one of alacritty_terminal can miss its end near wide letters, and then never stops | The newest output is what people look for |
| 2026-12-28 | What comes back | Only a start without a program brings the workspaces back, and saves them. `warsha.exe <program>` and a second copy of the app begin with one new terminal, and save nothing, also not the place of the window. Closing the last terminal forgets the layout, closing the window does not. Folders such as `\\server\share` are not opened again by themselves, those on a drive are, also when it is in the network | Two copies would write over each other, and Windows would tell the other computer who asks |
| 2026-12-28 | How PowerShell reports its folder | Warsha starts it with `-NoExit -Command` and a prompt that calls the prompt of the profile and adds OSC 9;9. A split starts in the last folder with a drive letter that the terminal beside it reported, a new workspace in the home folder | No file of the user changes, and it works when scripts are not allowed. An encoded command would look suspicious to virus scanners |
| 2026-12-28 | What Ctrl+Click opens | Only `http` and `https` addresses open, in the browser, and not those with a name before the host (`https://bank.com@other.com`). A file or folder is shown in Explorer when it exists on a drive, also a mapped one, without its line. A link that a program hid behind another text shows its real target | Anybody can write into the output. Opening a file could start a program, and looking in the network tells the other side who asks. Opening an editor at the line can come later as a setting |
| 2026-12-28 | Focus mode | `F11` hides the sidebar and the top bar, also the buttons of the window. A thin bar says how to come back, and moves the window. The size of the window stays | Govi hides its sidebar and lower bar; Warsha has no lower bar. Programs in a terminal no longer get `F11` |
