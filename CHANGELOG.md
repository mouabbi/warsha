# Changelog

## Unreleased

- Ctrl+Shift+G shows what changed since the last commit in the Git repository of the terminal: the files,
  and the changed lines of each one. S puts old and new lines side by side, and F makes
  the panel as large as the window. Files with a check mark and a message make a commit, and P
  pushes it. The panel follows new changes by itself.
- Two arrows at the top, Ctrl+Shift+O and Ctrl+Shift+I, or the side buttons of the mouse over a
  terminal go back and forward through the terminals where you were.
- The + menu opens the other shells of the PC: PowerShell 7, Windows PowerShell, Command Prompt, Git Bash
  and the WSL distributions. They come back after a restart of Warsha, or PowerShell when they are gone.
- Splitting a terminal opens the same shell again.
- The settings have a blinking cursor, which rests after ten seconds without a move, and thicker text for
  each font.
- Questions, such as before closing, look like the rest of Warsha and no longer like a white dialog of
  Windows. Enter answers, Escape cancels, Tab goes to the other answer.
- Ctrl+Shift+Q, or the menu of a workspace, closes a workspace with all its terminals. It asks first when
  a program is running, or when there are several terminals. The header above a terminal has the menu of the terminal too.
- The settings have the font of the terminals: the common kinds of fonts on this PC whose
  letters have the same width. Any other one can be written in the settings file.
- The right mouse button opens a menu on a workspace and on a terminal in the sidebar.
- A workspace in the sidebar can hide its terminals. It then shows how many there are, and the most
  urgent mark. It stays so at the next start.
- The + button at the top opens a menu that starts Claude Code, Codex and other agents that are on this
  PC, beside the active terminal and in its folder. For the others it opens the page of their makers.
- When Warsha is not in front, Windows tells you that a terminal waits, is done or has failed, and the
  taskbar button flashes. A click on the message goes to the terminal.
- The bell at the top, or Ctrl+Shift+A, shows the terminals that wait for you, are done or have
  failed, the oldest first. "Mark all as seen" removes their marks.
- The sidebar and the header show what the program in a terminal is doing: working, waiting for you,
  done or failed. Ctrl+Shift+J goes to the terminal that waits the longest. All marks but the one
  for working go away when you look at the terminal.
- The sidebar, the header and the search show the folder of each terminal.
- F11 shows only the terminals, and everything again. Ctrl+Shift+P searches the terminals of all
  workspaces.
- Workspaces can have names: click one twice in the sidebar, or press Ctrl+Shift+U.
- Hold Ctrl and click a web address to open it in the browser, or a file to see it in Explorer. While
  Ctrl is down, Warsha shows where the link leads.
- The workspaces and their terminals come back at the next start, also after a forced stop. Shells
  start again when their workspace is shown, in the last folder that they reported. Nothing else
  runs again.
- PowerShell reports its folder, without a change to your profile. A split starts in the
  same folder, if that is on a drive.
- More than 1300 themes of the iTerm2 collection, beside the nine of Govi. The settings (Ctrl+,) find
  them by name and show only light or dark ones. The command palette finds them too.
- The window opens where it was closed, with the same size. A window at the
  edge (Win+Left) opens as it was before that. If that screen is gone, it opens on the
  main one.
- Fixed: the search could freeze the window when the output had wide letters.
- Programs that use the mouse, such as `vim` or `htop`, get clicks, drags and moves. With Shift, the
  mouse selects text there.
- Ctrl+Shift+F finds text in the output of a terminal, also far above. Enter goes further up,
  Shift+Enter down. The place that was found stays selected, ready to copy.
- Boxes and bars that programs draw have no gaps between their cells. Lines of text have 8% more room, which the
  settings change.
- A screen reader tells the row that the arrows choose in the command palette.
- Text is selected with the mouse: letters, words (two clicks), lines (three clicks), or a block
  with Alt. Ctrl+Shift+C copies, and Ctrl+C too while text is selected. A command that takes several
  rows is copied as one line.
- Terminals move with the mouse: drag the header, or the row in the sidebar, onto another terminal or onto a workspace in the sidebar. Programs keep running.
- A command palette (Ctrl+Shift+K) that finds every action, terminal and theme.
- Settings (Ctrl+,): the nine themes, the size of the text, the space around it, the cursor, and signs
  such as `!=` drawn as one. A choice is seen at once and kept. Ctrl+= and Ctrl+- change the size of
  the text too, and Ctrl+0 brings back the usual one.
- The fonts Geist and JetBrains Mono come with the program.
- Workspaces, and a sidebar that lists them with their terminals.
- Several terminals side by side: split, close, zoom, drag the line between them, and move with
  Alt and the arrows. Each has a header with its title.
- Window without the Windows title bar: round buttons at the left and our own top bar.
- The terminal is dark by default (Graphite). It was white, as Govi's first theme.
- `just bench` measures size, start, memory, idle use, typing and printing, next to Windows Terminal.
- `WARSHA_RECORD=<new file>` notes what agents report about themselves, for test files: kinds, times
  and lengths, never the text.
- The window shows one real terminal: PowerShell, or the program given after `warsha.exe`.
  Checked on GitHub's Windows machines, not yet by a person on a PC.
- Terminal engine: reads output, answers programs, and gives a picture of the screen, with
  keys, wheel and pasted text as input. No window uses it yet.
- Local shells through Microsoft's newer console host, which is now part of the download.
- Runs Git with a time limit, an output limit and cancel, and reads changed files, differences,
  branches and worktrees. No window uses it yet.
- Rules for pasted paths in PowerShell, cmd, bash and WSL. No window uses them yet.
- Rules for the status of a pane: working, needs input, done and error. No window uses them yet.
- Runs Git with a time limit, an output limit and cancel. No window uses it yet.
- Rules for remote hosts and the list of hosts in `~/.ssh/config`. No window uses them yet.
- Saving of windows, workspaces and layouts within a second, with three older versions.
  The app does not use it yet.
- Settings file with a version, safe writing and recovery. No screen for it yet.
- Reader and writer for the framed protocol of hc. The app does not connect to hc yet.
- Split layouts: split, close, resize, equalize, zoom, undo, focus by direction and docking,
  as rules without a window.
- Govi's nine themes and its interface colours. No window uses them yet.
- Status reader for OSC 7, 9, 9;4, 133, 777 and 7501. No window uses it yet.
- Cargo workspace with an empty window, checks on Windows and Linux, and a size
  check of the Windows program.
- Specification, task plan and project documents.
