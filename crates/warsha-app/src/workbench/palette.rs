//! The command palette: one search for every action, terminal and theme. The search for terminals
//! and the menu of what waits for the user are the same with fewer rows.

use std::path::PathBuf;

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::live_region::LiveRegion;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Context, Div, Entity, Focusable, KeyUpEvent, MouseButton, Role, ScrollHandle,
    SharedString, Subscription, Window, div, px, relative,
};
use warsha_core::activity::State;
use warsha_core::agents::AGENTS;
use warsha_core::commands::{Command, search};
use warsha_core::layout::PaneId;
use warsha_core::theme::{self, Theme};
use warsha_session::shells::Shell;

use super::sidebar::{mark, state_name, with_folder};
use super::{ClosePalette, MARGIN, PaletteDown, PaletteUp, TOP_BAR, Workbench};
use crate::ui::{Colors, floating, icon};

pub const CONTEXT: &str = "Palette";
/// From the top of the window.
const TOP: f32 = 34.0;
const ROW: f32 = 32.0;
const ROWS: f32 = 11.0;
/// More rows help nobody, and each one is drawn.
const MOST: usize = 100;

/// What is in the list.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Shows {
    Everything,
    Terminals,
    /// Terminals that wait for the user, the longest first.
    Waiting,
    /// What the `+` button offers.
    New,
}

impl Shows {
    fn name(self) -> &'static str {
        match self {
            Self::Everything => "Command palette",
            Self::Terminals => "Search for terminals",
            Self::Waiting => "Notifications",
            Self::New => "Start something new",
        }
    }

    fn placeholder(self) -> &'static str {
        match self {
            Self::Everything => "Search commands, terminals and themes",
            Self::Terminals => "Search terminals by title, folder or workspace",
            Self::Waiting => "Search terminals that wait for you",
            Self::New => "Search what to start",
        }
    }
}

pub struct Palette {
    shows: Shows,
    input: Entity<InputState>,
    entries: Vec<Entry>,
    /// The places in `entries` that fit the typed text.
    found: Vec<usize>,
    /// The place in `found`.
    chosen: usize,
    scroll: ScrollHandle,
    _typed: Subscription,
}

struct Entry {
    text: SharedString,
    /// At the right: the keys, or what kind of thing it is.
    note: SharedString,
    /// Both, for the search and for a screen reader.
    label: SharedString,
    does: Does,
    state: State,
}

impl Entry {
    fn new(text: impl Into<SharedString>, note: impl Into<SharedString>, does: Does) -> Self {
        let (text, note) = (text.into(), note.into());
        Self {
            label: format!("{text}, {note}").into(),
            text,
            note,
            does,
            state: State::Idle,
        }
    }
}

#[derive(Clone)]
enum Does {
    Command(Command),
    Terminal(PaneId),
    Theme(&'static Theme),
    Start(PathBuf),
    Shell(Shell),
    /// Opens the page that tells how to install an agent.
    SetUp(&'static str),
}

impl AsRef<str> for Entry {
    fn as_ref(&self) -> &str {
        &self.label
    }
}

impl Palette {
    pub fn is_focused(&self, window: &Window, cx: &Context<Workbench>) -> bool {
        self.input.read(cx).focus_handle(cx).is_focused(window)
    }

    fn step(&mut self, by: isize) {
        let count = self.found.len() as isize;
        if count > 0 {
            self.chosen = (self.chosen as isize + by).rem_euclid(count) as usize;
            self.scroll.scroll_to_item(self.chosen);
        }
    }

    fn type_text(&mut self, typed: &str) {
        self.found = search(typed, &self.entries);
        self.found.truncate(MOST);
        self.chosen = 0;
        self.scroll.scroll_to_item(0);
    }
}

impl Workbench {
    pub(super) fn toggle_palette(
        &mut self,
        shows: Shows,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let shown = self.palette.as_ref().map(|palette| palette.shows);
        if shown == Some(shows) {
            return self.close_palette(window, cx);
        }
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(shows.placeholder()));
        let typed = cx.subscribe_in(
            &input,
            window,
            |this, input, event, window, cx| match event {
                InputEvent::Change => {
                    let text = input.read(cx).value();
                    if let Some(palette) = &mut this.palette {
                        palette.type_text(&text);
                        cx.notify();
                    }
                }
                InputEvent::PressEnter { .. } => this.choose(true, window, cx),
                InputEvent::Focus | InputEvent::Blur => {}
            },
        );
        input.update(cx, |input, cx| input.focus(window, cx));
        // A new agent or shell is in the list a moment later.
        Self::look_for_programs(cx);
        let entries = self.entries_of(shows, cx);
        self.palette = Some(Palette {
            shows,
            input,
            found: (0..entries.len().min(MOST)).collect(),
            entries,
            chosen: 0,
            scroll: ScrollHandle::new(),
            _typed: typed,
        });
        cx.notify();
    }

    fn entries_of(&self, shows: Shows, cx: &Context<Self>) -> Vec<Entry> {
        match shows {
            Shows::Everything => self.entries(cx),
            Shows::Terminals => self.terminal_entries(cx),
            Shows::Waiting => self.waiting_entries(cx),
            Shows::New => {
                let new = [
                    Command::NewWorkspace,
                    Command::SplitRight,
                    Command::SplitBelow,
                ];
                let new = new.map(command_entry).into_iter();
                new.chain(self.program_entries()).collect()
            }
        }
    }

    /// The agents and shells that are here, then help for the other agents.
    fn program_entries(&self) -> impl Iterator<Item = Entry> {
        let here = self.agents.iter().map(|(agent, file)| {
            let does = Does::Start(file.clone());
            Entry::new(format!("Start {}", agent.name), "In this folder", does)
        });
        let missing = AGENTS
            .iter()
            .filter(|agent| self.agents.iter().all(|(other, _)| other != agent))
            .map(|agent| {
                let does = Does::SetUp(agent.setup);
                Entry::new(format!("Set up {}", agent.name), "Opens its web page", does)
            });
        let shells = self.shells.iter().map(|shell| {
            let does = Does::Shell(shell.clone());
            Entry::new(format!("Open {}", shell.name), "In this folder", does)
        });
        here.chain(shells).chain(missing)
    }

    /// The agents and shells on this PC are known now.
    pub(super) fn renew_palette(&mut self, cx: &mut Context<Self>) {
        let Some(shows) = self.palette.as_ref().map(|palette| palette.shows) else {
            return;
        };
        if !matches!(shows, Shows::Everything | Shows::New) {
            return;
        }
        let entries = self.entries_of(shows, cx);
        let Some(palette) = &mut self.palette else {
            return;
        };
        let chosen = palette.found.get(palette.chosen);
        let chosen = chosen.map(|entry| palette.entries[*entry].label.clone());
        let is_there = |label: &SharedString| entries.iter().any(|entry| entry.label == *label);
        if !chosen.as_ref().is_none_or(is_there) {
            // Enter would do something else than what the user sees now. The next time it is new.
            return;
        }
        palette.entries = entries;
        let typed = palette.input.read(cx).value();
        palette.type_text(&typed);
        let mut found = palette.found.iter();
        let place = found.position(|entry| Some(&palette.entries[*entry].label) == chosen.as_ref());
        palette.chosen = place.unwrap_or(0);
        palette.scroll.scroll_to_item(palette.chosen);
        cx.notify();
    }

    fn entries(&self, cx: &Context<Self>) -> Vec<Entry> {
        let commands = Command::ALL.into_iter();
        let commands = commands
            .filter(|command| *command != Command::Palette)
            .map(command_entry);
        let themes = theme::all().iter().map(|theme| {
            let note = if theme.dark { "Dark" } else { "Light" };
            Entry::new(format!("Theme: {}", theme.name), note, Does::Theme(theme))
        });
        let terminals = self.terminal_entries(cx);
        let commands = commands.chain(self.program_entries());
        commands.chain(terminals).chain(themes).collect()
    }

    /// With what each one waits for in place of where it goes.
    fn waiting_entries(&self, cx: &Context<Self>) -> Vec<Entry> {
        let entries = self.terminal_entries(cx).into_iter();
        let mut waiting: Vec<_> = entries
            .filter_map(|entry| {
                let Does::Terminal(pane) = entry.does else {
                    return None;
                };
                let since = self.terminals.get(&pane)?.read(cx).waits_since()?;
                let ago = ago(since.elapsed());
                let entry = Entry {
                    label: format!("{}, {ago}", entry.label).into(),
                    note: format!("{}, {ago}", entry.note).into(),
                    ..entry
                };
                Some((since, entry))
            })
            .collect();
        waiting.sort_by_key(|(since, _)| *since);
        waiting.into_iter().map(|(_, entry)| entry).collect()
    }

    fn mark_all_as_seen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Only those in the list. Another one can have a question since it opened.
        let entries = self.palette.iter().flat_map(|palette| &palette.entries);
        for entry in entries {
            if let Does::Terminal(pane) = entry.does
                && let Some(terminal) = self.terminals.get(&pane)
            {
                terminal.update(cx, |terminal, cx| terminal.mark_as_seen(cx));
            }
        }
        self.close_palette(window, cx);
    }

    fn terminal_entries(&self, cx: &Context<Self>) -> Vec<Entry> {
        let panes = self.spaces.list().iter().flat_map(|space| {
            let panes = space.layout.panes();
            let is_split = panes.len() > 1;
            // Terminals often have the same title.
            let notes = (1..).map(move |place| {
                let name = space.title();
                if is_split {
                    format!("{name}, terminal {place}")
                } else {
                    name
                }
            });
            panes.into_iter().zip(notes)
        });
        let terminals = panes.filter_map(|(pane, note)| {
            let terminal = self.terminals.get(&pane)?.read(cx);
            let title = with_folder(&terminal.title(), terminal.folder_name().as_deref());
            let state = terminal.state();
            let entry = Entry::new(format!("Go to {title}"), note, Does::Terminal(pane));
            Some(match state_name(state) {
                Some(name) => Entry {
                    label: format!("{}, {name}", entry.label).into(),
                    state,
                    ..entry
                },
                None => entry,
            })
        });
        terminals.collect()
    }

    /// The focus goes back to the terminal.
    fn close_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.palette = None;
        self.back_to_terminal(window, cx);
    }

    fn choose(&mut self, with_key: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(palette) = &self.palette else {
            return;
        };
        let entry = palette.found.get(palette.chosen);
        // Without a result, the palette stays open.
        let Some(does) = entry.map(|entry| palette.entries[*entry].does.clone()) else {
            return;
        };
        self.close_palette(window, cx);
        match does {
            Does::Command(
                command @ (Command::CloseTerminal
                | Command::CloseWorkspace
                | Command::RenameWorkspace
                | Command::FindTerminal
                | Command::Notifications),
            ) if with_key => {
                self.on_release = Some(command);
            }
            Does::Command(command) => self.run(command, window, cx),
            // Unknown when it has closed meanwhile.
            Does::Terminal(pane) => self.focus(pane, window, cx),
            Does::Theme(theme) => self.choose_theme(theme, cx),
            Does::Start(file) => self.start_agent(&file, window, cx),
            Does::Shell(shell) => self.start_shell(shell, window, cx),
            Does::SetUp(page) => cx.open_url(page),
        }
        // It can be another terminal now.
        self.skip_held_key(cx);
    }

    /// Enter that chose something in the palette is up again.
    pub(super) fn key_up(
        &mut self,
        event: &KeyUpEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.keystroke.key == "enter"
            && let Some(command) = self.on_release.take()
        {
            self.run(command, window, cx);
        }
    }

    fn step_palette(&mut self, by: isize, cx: &mut Context<Self>) {
        if let Some(palette) = &mut self.palette {
            palette.step(by);
            cx.notify();
        }
    }

    pub(super) fn draw_palette(
        &self,
        palette: &Palette,
        window: &Window,
        colors: Colors,
        cx: &mut Context<Self>,
    ) -> [AnyElement; 2] {
        let rows: Vec<AnyElement> = palette
            .found
            .iter()
            .enumerate()
            .map(|(place, entry)| {
                let is_chosen = place == palette.chosen;
                draw_row(&palette.entries[*entry], place, is_chosen, colors)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if let Some(palette) = &mut this.palette {
                            palette.chosen = place;
                        }
                        this.choose(false, window, cx);
                    }))
                    .into_any_element()
            })
            .collect();
        let is_empty = rows.is_empty();
        // The focus stays in the text field, so a screen reader would not tell the chosen row.
        let chosen = palette.found.get(palette.chosen);
        let nothing = if palette.shows == Shows::Waiting && palette.entries.is_empty() {
            "No terminal waits for you"
        } else {
            "Nothing found"
        };
        let chosen = chosen.map_or(nothing.into(), |entry| {
            palette.entries[*entry].label.clone()
        });
        let size = window.viewport_size();
        let most = size.width - px(2.0 * MARGIN);
        // The menu is below its button.
        let (top, left, width) = if matches!(palette.shows, Shows::Waiting | Shows::New) {
            let width = most.min(px(380.0));
            (self.top(), size.width - px(MARGIN) - width, width)
        } else {
            let width = most.min(px(600.0));
            (TOP, (size.width - width) / 2.0, width)
        };
        // Room for the text field and the borders.
        let list = (size.height - px(TOP_BAR + MARGIN + 110.0)).min(px(ROWS * ROW));
        let panel = floating("palette panel", colors)
            .key_context(CONTEXT)
            .role(Role::Dialog)
            .aria_label(palette.shows.name())
            .on_action(cx.listener(|this, _: &ClosePalette, window, cx| {
                this.close_palette(window, cx);
            }))
            .on_action(cx.listener(|this, _: &PaletteUp, _, cx| this.step_palette(-1, cx)))
            .on_action(cx.listener(|this, _: &PaletteDown, _, cx| this.step_palette(1, cx)))
            .top(px(top))
            .left(left)
            .w(width)
            .p(px(8.0))
            .gap(px(6.0))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .px(px(8.0))
                    .border_b_1()
                    .border_color(colors.line)
                    .child(icon("search", 15.0, colors.muted))
                    .child(
                        Input::new(&palette.input)
                            .aria_label(palette.shows.placeholder())
                            .appearance(false)
                            .flex_1(),
                    ),
            )
            .child(
                div()
                    .id("palette rows")
                    .role(Role::ListBox)
                    .flex()
                    .flex_col()
                    .max_h(list)
                    .overflow_y_scroll()
                    .track_scroll(&palette.scroll)
                    .children(rows),
            )
            .child(
                LiveRegion::new("palette choice", chosen)
                    .absolute()
                    .size_0()
                    .overflow_hidden(),
            )
            .when(is_empty, |panel| {
                panel.child(
                    div()
                        .px(px(10.0))
                        .pb(px(8.0))
                        .text_color(colors.muted)
                        .child(nothing),
                )
            })
            .when(palette.shows == Shows::Waiting && !is_empty, |panel| {
                panel.child(
                    div()
                        .id("mark all as seen")
                        .role(Role::Button)
                        .aria_label("Mark all as seen")
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .h(px(ROW))
                        .rounded(px(9.0))
                        .text_color(colors.muted)
                        .hover(|style| style.bg(colors.text.opacity(0.09)))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.mark_all_as_seen(window, cx);
                        }))
                        .child("Mark all as seen"),
                )
            });
        // A click beside the palette closes it. The top bar stays free, to move and close the window.
        let beside = div()
            .absolute()
            .top(px(self.top()))
            .bottom_0()
            .left_0()
            .right_0()
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| this.close_palette(window, cx)),
            );
        [beside.into_any_element(), panel.into_any_element()]
    }
}

fn command_entry(command: Command) -> Entry {
    let does = Does::Command(command);
    Entry::new(command.title(), command.shown_keys(), does)
}

fn ago(time: std::time::Duration) -> String {
    match time.as_secs() / 60 {
        0 => "now".to_owned(),
        minutes @ 1..60 => format!("{minutes} min"),
        minutes => format!("{} h", minutes / 60),
    }
}

fn draw_row(
    entry: &Entry,
    place: usize,
    is_chosen: bool,
    colors: Colors,
) -> gpui_kit::Stateful<Div> {
    let sign = match entry.does {
        Does::Command(_) => icon("chevron-right", 15.0, colors.muted),
        Does::Terminal(_) => icon("square-terminal", 15.0, colors.shell),
        Does::Theme(_) => icon("palette", 15.0, colors.folder),
        Does::Shell(_) => icon("square-terminal", 15.0, colors.accent),
        Does::Start(_) => icon("play", 15.0, colors.accent),
        Does::SetUp(_) => icon("external-link", 15.0, colors.muted),
    };
    div()
        .id(("palette row", place))
        .role(Role::ListBoxOption)
        .aria_label(entry.label.clone())
        .aria_selected(is_chosen)
        .flex()
        .flex_none()
        .items_center()
        .gap(px(10.0))
        .h(px(ROW))
        .px(px(10.0))
        .rounded(px(9.0))
        .when(is_chosen, |row| row.bg(colors.accent.opacity(0.20)))
        .when(!is_chosen, |row| {
            row.hover(|style| style.bg(colors.text.opacity(0.09)))
        })
        .child(sign)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .child(entry.text.clone()),
        )
        .child(
            div()
                .min_w_0()
                .max_w(relative(0.5))
                .truncate()
                .text_size(px(11.0))
                .text_color(colors.muted)
                .child(entry.note.clone()),
        )
        .children(mark(entry.state, colors))
}
