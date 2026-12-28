//! The command palette: one search for every action, terminal and theme.

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::live_region::LiveRegion;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Context, Div, Entity, Focusable, KeyUpEvent, MouseButton, Role, ScrollHandle,
    SharedString, Subscription, Window, div, px,
};
use warsha_core::commands::{Command, search};
use warsha_core::layout::PaneId;
use warsha_core::theme::{self, Theme};

use super::sidebar::with_folder;
use super::{ClosePalette, MARGIN, PaletteDown, PaletteUp, Workbench};
use crate::ui::{Colors, floating, icon};

pub const CONTEXT: &str = "Palette";
/// From the top of the window.
const TOP: f32 = 34.0;
const ROW: f32 = 32.0;
const ROWS: f32 = 11.0;
/// More rows help nobody, and each one is drawn.
const MOST: usize = 100;

pub struct Palette {
    /// Commands and themes are left out.
    only_terminals: bool,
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
}

impl Entry {
    fn new(text: impl Into<SharedString>, note: impl Into<SharedString>, does: Does) -> Self {
        let (text, note) = (text.into(), note.into());
        Self {
            label: format!("{text}, {note}").into(),
            text,
            note,
            does,
        }
    }
}

fn placeholder(only_terminals: bool) -> &'static str {
    if only_terminals {
        "Search terminals by title, folder or workspace"
    } else {
        "Search commands, terminals and themes"
    }
}

#[derive(Clone, Copy)]
enum Does {
    Command(Command),
    Terminal(PaneId),
    Theme(&'static Theme),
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
        only_terminals: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let shown = self.palette.as_ref().map(|palette| palette.only_terminals);
        if shown == Some(only_terminals) {
            return self.close_palette(window, cx);
        }
        let input =
            cx.new(|cx| InputState::new(window, cx).placeholder(placeholder(only_terminals)));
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
        let mut entries = self.entries(cx);
        if only_terminals {
            entries.retain(|entry| matches!(entry.does, Does::Terminal(_)));
        }
        self.palette = Some(Palette {
            only_terminals,
            input,
            found: (0..entries.len().min(MOST)).collect(),
            entries,
            chosen: 0,
            scroll: ScrollHandle::new(),
            _typed: typed,
        });
        cx.notify();
    }

    fn entries(&self, cx: &Context<Self>) -> Vec<Entry> {
        let commands = Command::ALL.into_iter();
        let commands = commands
            .filter(|command| *command != Command::Palette)
            .map(|command| {
                let does = Does::Command(command);
                Entry::new(command.title(), command.shown_keys(), does)
            });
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
            Some(Entry::new(
                format!("Go to {title}"),
                note,
                Does::Terminal(pane),
            ))
        });
        let themes = theme::all().iter().map(|theme| {
            let note = if theme.dark { "Dark" } else { "Light" };
            Entry::new(format!("Theme: {}", theme.name), note, Does::Theme(theme))
        });
        commands.chain(terminals).chain(themes).collect()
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
        let Some(does) = entry.map(|entry| palette.entries[*entry].does) else {
            return;
        };
        self.close_palette(window, cx);
        match does {
            Does::Command(
                command @ (Command::CloseTerminal
                | Command::RenameWorkspace
                | Command::FindTerminal),
            ) if with_key => {
                self.on_release = Some(command);
            }
            Does::Command(command) => self.run(command, window, cx),
            // Unknown when it has closed meanwhile.
            Does::Terminal(pane) => self.focus(pane, window, cx),
            Does::Theme(theme) => self.choose_theme(theme, cx),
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
        let chosen = chosen.map_or("Nothing found".into(), |entry| {
            palette.entries[*entry].label.clone()
        });
        let size = window.viewport_size();
        let width = size.width.min(px(600.0) + px(2.0 * MARGIN)) - px(2.0 * MARGIN);
        // Room for the text field and the borders.
        let list = (size.height - px(TOP + MARGIN + 80.0)).min(px(ROWS * ROW));
        let panel = floating("palette panel", colors)
            .key_context(CONTEXT)
            .role(Role::Dialog)
            .aria_label("Command palette")
            .on_action(cx.listener(|this, _: &ClosePalette, window, cx| {
                this.close_palette(window, cx);
            }))
            .on_action(cx.listener(|this, _: &PaletteUp, _, cx| this.step_palette(-1, cx)))
            .on_action(cx.listener(|this, _: &PaletteDown, _, cx| this.step_palette(1, cx)))
            .top(px(TOP))
            .left((size.width - width) / 2.0)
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
                            .aria_label(placeholder(palette.only_terminals))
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
                        .child("Nothing found"),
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
                .flex_none()
                .text_size(px(11.0))
                .text_color(colors.muted)
                .child(entry.note.clone()),
        )
}
