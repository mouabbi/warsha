//! The inside of the window: the top bar, the sidebar, and the terminals side by side.

mod agents;
mod changes;
mod commit;
mod drag;
mod find;
mod menus;
pub mod messages;
mod names;
mod palette;
mod sidebar;
mod text;
mod themes;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::Instant;

use gpui_kit::component::menu::ContextMenuExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{
    AccessibleAction, AnyElement, App, Context, Div, DragMoveEvent, Empty, Entity, Focusable,
    FontWeight, Hsla, KeyBinding, MouseButton, MouseDownEvent, NavigationDirection, PromptLevel,
    Render, Role, SharedString, Window, WindowControlArea, black, div, px, rgb,
};
use warsha_core::APP_NAME;
use warsha_core::agents::Agent;
use warsha_core::commands::Command;
use warsha_core::history::{History, Way};
use warsha_core::layout::{Axis, Divider, DividerId, PaneId, Rect, Side};
use warsha_core::settings;
use warsha_core::spaces::{Closed, Space, Spaces, sidebar_width};
use warsha_session::program::Program;
use warsha_session::shells::Shell;

use self::changes::{Changes, Look};
use self::commit::Commits;
use self::drag::{Chip, DraggedPane, Target};
use self::find::Find;
use self::names::Naming;
use self::palette::{Palette, Shows};
use self::themes::Gallery;
use crate::open;
use crate::terminal::{Terminal, Wanted};
use crate::ui::{Colors, button_group, icon, icon_button};

const TOP_BAR: f32 = 48.0;
/// In focus mode, the only thing beside the terminals: the way back.
const FOCUS_BAR: f32 = 24.0;
/// Around the terminals.
const MARGIN: f32 = 12.0;
const HEADER: f32 = 30.0;
const CONTEXT: &str = "Workbench";

/// One of the actions that have a shortcut.
#[derive(Clone, PartialEq, gpui_kit::Action)]
#[action(namespace = warsha, no_json)]
struct Run(Command);

// Keys that only mean something while a panel is open.
gpui_kit::actions!(
    warsha,
    [
        CloseThemes,
        TakeTheme,
        PreviousTheme,
        NextTheme,
        ThemeAbove,
        ThemeBelow,
        ClosePalette,
        PaletteUp,
        PaletteDown,
        CloseFind,
        FindOlder,
        FindNewer,
        TakeName,
        CancelName,
        CloseChanges,
        ChangesBeside,
        ChangesLarge,
        PreviousFile,
        NextFile,
        LinesUp,
        LinesDown,
        ReadAgain,
        ToggleFile,
        ToggleAllFiles,
        WriteMessage,
        LeaveMessage,
        CommitFiles,
        PushCommits,
    ]
);

pub fn init(cx: &mut App) {
    changes::bind(cx);
    let on = Some(CONTEXT);
    cx.bind_keys(Command::ALL.into_iter().flat_map(|command| {
        let keys = command.more_keys().iter().copied().chain([command.keys()]);
        keys.map(move |keys| KeyBinding::new(keys, Run(command), on))
    }));
    // As deep as the keys of the text field itself, which come earlier and so do not count.
    let field = format!("{} > Input", palette::CONTEXT);
    let field = Some(field.as_str());
    let themes = format!("{} > Input", themes::CONTEXT);
    let themes = Some(themes.as_str());
    let find = format!("{} > Input", find::CONTEXT);
    let find = Some(find.as_str());
    let name = format!("{} > Input", names::CONTEXT);
    let name = Some(name.as_str());
    cx.bind_keys([
        KeyBinding::new("escape", CancelName, name),
        KeyBinding::new("enter", TakeName, name),
        KeyBinding::new("escape", CloseThemes, themes),
        KeyBinding::new("enter", TakeTheme, themes),
        KeyBinding::new("left", PreviousTheme, themes),
        KeyBinding::new("right", NextTheme, themes),
        KeyBinding::new("up", ThemeAbove, themes),
        KeyBinding::new("down", ThemeBelow, themes),
        KeyBinding::new("escape", ClosePalette, field),
        KeyBinding::new("up", PaletteUp, field),
        KeyBinding::new("down", PaletteDown, field),
        KeyBinding::new("escape", CloseFind, find),
        KeyBinding::new("enter", FindOlder, find),
        KeyBinding::new("up", FindOlder, find),
        KeyBinding::new("shift-enter", FindNewer, find),
        KeyBinding::new("down", FindNewer, find),
    ]);
}

pub struct Workbench {
    /// What a new terminal runs.
    program: Program,
    spaces: Spaces,
    /// Each pane of `spaces` has one.
    terminals: HashMap<PaneId, Entity<Terminal>>,
    /// Those with a message of Windows on the screen or in its list.
    told: HashSet<PaneId>,
    last_message: HashMap<PaneId, Instant>,
    /// Those that wait for the end of the pause between two messages.
    told_later: HashSet<PaneId>,
    has_sidebar: bool,
    /// Only the terminals are shown.
    is_focus_mode: bool,
    sidebar_width: f32,
    gallery: Option<Gallery>,
    changes: Option<Changes>,
    changes_look: Look,
    commits: Commits,
    palette: Option<Palette>,
    /// The agents on this PC, with their files.
    agents: Vec<(&'static Agent, PathBuf)>,
    /// The shells on this PC.
    shells: Vec<Shell>,
    find: Option<Find>,
    naming: Option<Naming>,
    /// Chosen with Enter, which is still down and would answer what comes next.
    on_release: Option<Command>,
    /// The terminals that the user was in.
    history: History,
    /// Where a terminal that is being dragged would go.
    target: Option<Target>,
    /// The size of the place for the terminals in the last picture.
    area: Rect,
}

impl Workbench {
    /// With `first`, one terminal runs it. Without, the terminals of the last time come back.
    /// `program` runs in all others.
    pub fn new(
        first: Option<Program>,
        program: Program,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let this = cx.entity().downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            // `true` when the window has no content any more.
            let answer = this.update(cx, |this, cx| this.may_close_window(window, cx));
            answer.unwrap_or(true)
        });
        cx.observe_window_bounds(window, |_, window, cx| open::keep_place(window, cx))
            .detach();
        // GPUI tells the new screen only after the move.
        cx.observe_window_display(window, |_, window, cx| open::keep_place(window, cx))
            .detach();
        // A window that is minimized gets no pictures, so this cannot wait for one.
        cx.observe_window_activation(window, |this, window, cx| {
            this.look_at_terminals(window, cx);
            cx.notify();
        })
        .detach();
        Self::listen_to_messages(window, cx);
        Self::look_for_programs(cx);
        let spaces = open::spaces(cx);
        let panes = spaces.list().iter().flat_map(|space| space.layout.panes());
        // A program starts when its terminal is first shown, so the other workspaces cost nothing.
        let mut terminals = HashMap::new();
        for pane in panes {
            let known = open::pane(pane, cx);
            let shell = known.shell.map(Wanted::Named);
            let program = first.clone().unwrap_or_else(|| program.clone());
            let terminal = cx.new(|cx| Terminal::again(program, known.folder, shell, window, cx));
            Self::listen_to(pane, &terminal, window, cx);
            terminals.insert(pane, terminal);
        }
        if let Some(terminal) = spaces.active().and_then(|pane| terminals.get(&pane)) {
            let focus = terminal.read(cx).focus_handle(cx);
            window.focus(&focus, cx);
        }
        Self {
            program,
            terminals,
            told: HashSet::new(),
            last_message: HashMap::new(),
            told_later: HashSet::new(),
            spaces,
            has_sidebar: true,
            is_focus_mode: false,
            sidebar_width: sidebar::WIDTH,
            gallery: None,
            changes: None,
            changes_look: Look::default(),
            commits: Commits::default(),
            palette: None,
            agents: Vec::new(),
            shells: Vec::new(),
            find: None,
            naming: None,
            on_release: None,
            history: History::default(),
            target: None,
            area: Rect::new(0.0, 0.0),
        }
    }

    /// Where the terminals begin.
    fn top(&self) -> f32 {
        if self.is_focus_mode {
            FOCUS_BAR
        } else {
            TOP_BAR
        }
    }

    fn run(&mut self, command: Command, window: &mut Window, cx: &mut Context<Self>) {
        // After another action, Enter that goes up belongs to that one.
        self.on_release = None;
        match command {
            Command::NewWorkspace => self.new_workspace(window, cx),
            Command::RenameWorkspace => self.begin_naming(window, cx),
            Command::SplitRight => self.split_active(Side::Right, window, cx),
            Command::SplitBelow => self.split_active(Side::Bottom, window, cx),
            Command::CloseTerminal => {
                if let Some(pane) = self.spaces.active() {
                    self.ask_to_close(pane, window, cx);
                }
            }
            Command::CloseWorkspace => self.ask_to_close_workspace(window, cx),
            Command::ZoomTerminal => {
                if let Some(pane) = self.spaces.active() {
                    self.zoom(pane, window, cx);
                }
            }
            Command::FocusLeft => self.move_focus(Side::Left, window, cx),
            Command::FocusRight => self.move_focus(Side::Right, window, cx),
            Command::FocusUp => self.move_focus(Side::Top, window, cx),
            Command::FocusDown => self.move_focus(Side::Bottom, window, cx),
            Command::Back => self.go(Way::Back, window, cx),
            Command::Forward => self.go(Way::Forward, window, cx),
            Command::NextWaiting => self.go_to_waiting(window, cx),
            Command::ToggleSidebar => self.toggle_sidebar(cx),
            Command::Find => self.open_find(window, cx),
            Command::Changes => self.toggle_changes(window, cx),
            Command::LargerText => self.step_text(1, cx),
            Command::SmallerText => self.step_text(-1, cx),
            Command::UsualText => {
                let usual = settings::Terminal::default().font_size;
                self.change_terminals(move |terminal| terminal.font_size = usual, cx);
            }
            Command::Settings => self.toggle_themes(window, cx),
            Command::Palette => self.toggle_palette(Shows::Everything, window, cx),
            Command::FindTerminal => self.toggle_palette(Shows::Terminals, window, cx),
            Command::Notifications => self.toggle_palette(Shows::Waiting, window, cx),
            Command::FocusMode => {
                self.is_focus_mode = !self.is_focus_mode;
                cx.notify();
            }
        }
    }

    fn go(&mut self, way: Way, window: &mut Window, cx: &mut Context<Self>) {
        let terminals = &self.terminals;
        let next = self.history.step(way, |pane| terminals.contains_key(&pane));
        if let Some(pane) = next {
            self.focus(pane, window, cx);
        }
    }

    /// Goes to the terminal that waits for the user the longest.
    fn go_to_waiting(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let waiting = self.terminals.iter().filter_map(|(pane, terminal)| {
            let since = terminal.read(cx).waits_since()?;
            Some((since, *pane))
        });
        if let Some((_, pane)) = waiting.min() {
            self.focus(pane, window, cx);
        }
    }

    /// Starts the terminal of a new pane, in this folder or the usual one. It takes the focus.
    fn start(
        &mut self,
        pane: PaneId,
        folder: Option<String>,
        shell: Option<Wanted>,
        program: Program,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let terminal = cx.new(|cx| Terminal::again(program, folder, shell, window, cx));
        Self::listen_to(pane, &terminal, window, cx);
        self.terminals.insert(pane, terminal);
        cx.notify();
    }

    fn new_workspace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pane = self.spaces.add();
        self.start(pane, None, None, self.program.clone(), window, cx);
    }

    fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        // In focus mode it is hidden, so this shows it.
        self.has_sidebar = self.is_focus_mode || !self.has_sidebar;
        self.is_focus_mode = false;
        cx.notify();
    }

    fn split(&mut self, pane: PaneId, side: Side, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(new) = self.spaces.split(pane, side, self.area) {
            // Beside a terminal, one works on the same thing.
            let folder = self.folder(pane, cx);
            let shell = self.shell(pane, cx);
            self.start(new, folder, shell, self.program.clone(), window, cx);
        }
    }

    /// `None` is the usual one.
    fn shell(&self, pane: PaneId, cx: &Context<Self>) -> Option<Wanted> {
        let name = self.terminals.get(&pane)?.read(cx).to_keep().shell?;
        let known = self.shells.iter().find(|shell| shell.name == name);
        Some(known.map_or(Wanted::Named(name), |shell| Wanted::Known(shell.clone())))
    }

    fn folder(&self, pane: PaneId, cx: &Context<Self>) -> Option<String> {
        self.terminals.get(&pane)?.read(cx).folder()
    }

    fn split_active(&mut self, side: Side, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(pane) = self.spaces.active() {
            self.split(pane, side, window, cx);
        }
    }

    /// Whether the window can close now. When programs would end, it asks, and closes later.
    fn may_close_window(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let terminals = self.terminals.values();
        let running = terminals.filter(|t| t.read(cx).is_running()).count();
        if running == 0 {
            return true;
        }
        // A window that is minimized would hide the question.
        if !window.is_window_active() {
            window.activate_window();
        }
        if window.has_active_prompt() {
            return false;
        }
        let question = if running == 1 {
            format!("Close {APP_NAME}? 1 terminal is running.")
        } else {
            format!("Close {APP_NAME}? {running} terminals are running.")
        };
        let answer = window.prompt(
            PromptLevel::Warning,
            &question,
            Some("Everything that runs in them ends."),
            &["Close", "Cancel"],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let is_yes = matches!(answer.await, Ok(0));
            let _ = this.update_in(cx, |this, window, cx| {
                if is_yes {
                    window.remove_window();
                } else {
                    this.back_to_terminal(window, cx);
                }
            });
        })
        .detach();
        false
    }

    fn ask_to_close(&mut self, pane: PaneId, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(terminal) = self.terminals.get(&pane) {
            let title = terminal.read(cx).title();
            let detail = "Everything that runs in this terminal ends.";
            self.ask_to_close_all(vec![pane], &title, detail, window, cx);
        }
    }

    /// The workspace shown.
    fn ask_to_close_workspace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(space) = self.spaces.shown() {
            let (panes, title) = (space.layout.panes(), space.title());
            let detail = "Everything that runs in its terminals ends.";
            self.ask_to_close_all(panes, &title, detail, window, cx);
        }
    }

    /// Asks first when a program would end, or when the arrangement of several terminals is lost.
    fn ask_to_close_all(
        &mut self,
        panes: Vec<PaneId>,
        title: &str,
        detail: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Another question would take the place of the first one.
        if window.has_active_prompt() {
            return;
        }
        let mut terminals = panes.iter().filter_map(|pane| self.terminals.get(pane));
        let is_running = terminals.any(|terminal| terminal.read(cx).is_running());
        if !is_running && panes.len() < 2 {
            return self.close_all(&panes, window, cx);
        }
        let answer = window.prompt(
            PromptLevel::Warning,
            &format!("Close \"{title}\"?"),
            Some(detail),
            &["Close", "Cancel"],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let is_yes = matches!(answer.await, Ok(0));
            let _ = this.update_in(cx, |this, window, cx| {
                if is_yes {
                    this.close_all(&panes, window, cx);
                }
                // The panel that had the focus before can be gone.
                this.back_to_terminal(window, cx);
            });
        })
        .detach();
    }

    fn close_all(&mut self, panes: &[PaneId], window: &mut Window, cx: &mut Context<Self>) {
        for pane in panes {
            self.close(*pane, window, cx);
        }
    }

    fn close(&mut self, pane: PaneId, window: &mut Window, cx: &mut Context<Self>) {
        let closed = self.spaces.close(pane);
        if closed == Closed::Unknown {
            return;
        }
        self.terminals.remove(&pane);
        self.find = self.find.take().filter(|find| find.pane != pane);
        match closed {
            Closed::Focus(next) => self.focus(next, window, cx),
            Closed::Last => {
                // The next start begins anew.
                open::keep_spaces(&self.spaces, |_| None, cx);
                window.remove_window();
            }
            Closed::Beside | Closed::Unknown => {}
        }
        cx.notify();
    }

    /// Shows the workspace of this terminal too.
    fn focus(&mut self, pane: PaneId, window: &mut Window, cx: &mut Context<Self>) {
        // The keys belong to the question until it has its answer.
        if !window.has_active_prompt()
            && self.spaces.focus(pane)
            && let Some(terminal) = self.terminals.get(&pane)
        {
            let focus = terminal.read(cx).focus_handle(cx);
            window.focus(&focus, cx);
            cx.notify();
        }
    }

    /// After a panel closed.
    fn back_to_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(pane) = self.spaces.active() {
            self.focus(pane, window, cx);
        }
        self.skip_held_key(cx);
        cx.notify();
    }

    /// The key that closed a panel can still be down, and must not go on in the terminal.
    fn skip_held_key(&self, cx: &mut Context<Self>) {
        let active = self.spaces.active();
        if let Some(terminal) = active.and_then(|pane| self.terminals.get(&pane)) {
            terminal.update(cx, |terminal, _| terminal.skip_held_key());
        }
    }

    fn zoom(&mut self, pane: PaneId, window: &mut Window, cx: &mut Context<Self>) {
        self.spaces.zoom(pane);
        self.focus(pane, window, cx);
    }

    /// Without a terminal on that side, the key goes to the program.
    fn move_focus(&mut self, side: Side, window: &mut Window, cx: &mut Context<Self>) {
        match self.spaces.neighbour(side) {
            Some(next) => self.focus(next, window, cx),
            None => cx.propagate(),
        }
    }

    fn drag_divider(
        &mut self,
        event: &DragMoveEvent<DividerId>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = *event.drag(cx);
        let place = event.event.position - event.bounds.origin;
        let Some(divider) = self.spaces.divider(id, self.area) else {
            return;
        };
        let position = match divider.axis {
            Axis::Horizontal => place.x,
            Axis::Vertical => place.y,
        };
        let position = f64::from(f32::from(position));
        self.spaces.drag_divider(id, position, self.area);
        cx.notify();
    }

    fn panes(&self, space: &Space, colors: Colors, cx: &mut Context<Self>) -> Div {
        let layout = &space.layout;
        let mut panes = Vec::new();
        for (pane, area) in layout.visible(self.area) {
            panes.push(place(area).child(self.pane(pane, space, colors, cx)));
        }
        let dividers = layout.dividers(self.area).into_iter();
        let is_dragging = cx.has_active_drag();
        div()
            .relative()
            .size_full()
            .overflow_hidden()
            .on_drag_move(cx.listener(Self::drag_divider))
            .on_drag_move(cx.listener(Self::drag_pane))
            .on_drop(cx.listener(Self::drop_pane))
            .children(panes)
            .children(dividers.map(|divider| draw_divider(&divider, is_dragging, colors)))
            .children(self.draw_target(colors, cx))
    }

    fn pane(
        &self,
        pane: PaneId,
        space: &Space,
        colors: Colors,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(terminal) = self.terminals.get(&pane) else {
            return Empty.into_any_element();
        };
        let title = SharedString::from(terminal.read(cx).title());
        let folder = terminal.read(cx).folder_name();
        let state = terminal.read(cx).state();
        let dragged = DraggedPane {
            pane,
            title: title.clone(),
        };
        let is_active = pane == space.active;
        let is_split = space.layout.panes().len() > 1;
        let is_zoomed = space.layout.zoomed() == Some(pane);
        let (zoom_icon, zoom_label) = if is_zoomed {
            ("minimize-2", "Show all terminals")
        } else {
            ("maximize-2", "Fill the window")
        };
        let zoom_label = format!("{zoom_label} ({})", Command::ZoomTerminal.shown_keys());
        let group = format!("pane {}", pane.0);
        let button = |id: &'static str, name, label: String| {
            icon_button((id, pane.0), name, 22.0, label, colors)
        };
        let buttons =
            div()
                .flex()
                .flex_none()
                .when(!is_active, |buttons| {
                    let hovered = group.clone();
                    buttons
                        .invisible()
                        .group_hover(hovered, |style| style.visible())
                })
                .child(
                    button("right", "columns-2", label(Command::SplitRight)).on_click(cx.listener(
                        move |this, _, window, cx| this.split(pane, Side::Right, window, cx),
                    )),
                )
                .child(
                    button("below", "rows-2", label(Command::SplitBelow)).on_click(cx.listener(
                        move |this, _, window, cx| this.split(pane, Side::Bottom, window, cx),
                    )),
                )
                .when(is_split, |buttons| {
                    buttons.child(button("zoom", zoom_icon, zoom_label).on_click(
                        cx.listener(move |this, _, window, cx| this.zoom(pane, window, cx)),
                    ))
                })
                .child(
                    button("close", "x", label(Command::CloseTerminal)).on_click(
                        cx.listener(move |this, _, window, cx| this.ask_to_close(pane, window, cx)),
                    ),
                );
        div()
            .group(group)
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .id(("header", pane.0))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(7.0))
                    .h(px(HEADER))
                    .pl(px(12.0))
                    .pr(px(6.0))
                    .text_size(px(12.0))
                    .when(is_split && is_active, |header| {
                        // Over the header, so that its text stays in line with the others.
                        let line = div().absolute().top_0().left_0().w_full().h(px(1.0));
                        header.relative().child(line.bg(colors.accent))
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, window, cx| this.focus(pane, window, cx)),
                    )
                    .on_drag(dragged, |dragged, offset, _, cx| {
                        cx.new(|_| Chip::new(dragged, offset))
                    })
                    .child(icon("square-terminal", 14.0, colors.shell))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(if is_active { colors.text } else { colors.muted })
                            .child(title),
                    )
                    .children(folder.map(|folder| sidebar::folder_name(folder, colors)))
                    .children(sidebar::mark(state, colors))
                    .child(div().flex_1())
                    .child(
                        // They do not begin a drag of the header.
                        buttons.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()),
                    )
                    .context_menu(Self::pane_menu(pane, is_split, cx)),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(terminal.clone())
                    .children(self.draw_find(pane, colors, cx)),
            )
            .into_any_element()
    }
}

impl Render for Workbench {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = Colors::get(cx);
        let size = window.viewport_size();
        let length = |all: gpui_kit::Pixels, less: f32| f64::from((f32::from(all) - less).max(1.0));
        let sidebar_width = sidebar_width(self.sidebar_width, size.width.into());
        let has_sidebar = self.has_sidebar && !self.is_focus_mode;
        let beside = if has_sidebar {
            sidebar_width + sidebar::GAP
        } else {
            0.0
        };
        self.area = Rect::new(
            length(size.width, 2.0 * MARGIN + beside),
            length(size.height, self.top() + MARGIN),
        );
        // A click can have moved the focus.
        let panes = self.spaces.shown().map(|space| space.layout.panes());
        let focused = panes.unwrap_or_default().into_iter().find(|pane| {
            let terminal = self.terminals.get(pane);
            terminal.is_some_and(|terminal| terminal.read(cx).focus_handle(cx).is_focused(window))
        });
        // The text field over a terminal belongs to it.
        let finds = self.find.as_ref();
        let finds = finds.filter(|find| find.is_focused(window, cx));
        if let Some(focused) = focused.or(finds.map(|find| find.pane)) {
            self.spaces.focus(focused);
        }
        if let Some(active) = self.spaces.active() {
            self.history.visit(active);
        }
        self.look_at_terminals(window, cx);
        let terminals = &self.terminals;
        let known: HashMap<_, _> = terminals
            .iter()
            .map(|(pane, terminal)| (*pane, terminal.read(cx).to_keep()))
            .collect();
        open::keep_spaces(&self.spaces, |pane| known.get(&pane).cloned(), cx);
        // Another shortcut or a button gave the focus to a terminal. Keys go there now.
        let gallery = self.gallery.as_ref();
        if gallery.is_some_and(|gallery| !gallery.is_focused(window, cx)) {
            self.gallery = None;
        }
        if (self.changes.as_ref()).is_some_and(|changes| !changes.is_focused(window, cx)) {
            self.changes = None;
        }
        if self
            .palette
            .as_ref()
            .is_some_and(|palette| !palette.is_focused(window, cx))
        {
            self.palette = None;
        }
        div()
            .key_context(CONTEXT)
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(colors.canvas)
            .text_color(colors.text)
            .text_size(px(13.0))
            .capture_key_down(cx.listener(Self::key_down))
            .capture_key_up(cx.listener(Self::key_up))
            // What a drag before left behind is not for the next one.
            .capture_any_mouse_down(cx.listener(|this, event: &MouseDownEvent, window, cx| {
                this.target = None;
                // The buttons at the side of a mouse, as in a browser.
                if let MouseButton::Navigate(direction) = event.button
                    && !cx.has_active_drag()
                    && !window.has_active_prompt()
                {
                    let command = match direction {
                        NavigationDirection::Back => Command::Back,
                        NavigationDirection::Forward => Command::Forward,
                    };
                    // After the terminal below the mouse, which takes the focus.
                    cx.defer_in(window, move |this, window, cx| {
                        this.run(command, window, cx)
                    });
                }
            }))
            .on_action(cx.listener(|this, Run(command): &Run, window, cx| {
                // A drag ends first, with the mouse or with Escape.
                if !cx.has_active_drag() {
                    this.run(*command, window, cx);
                }
            }))
            .child(if self.is_focus_mode {
                focus_bar(colors, cx)
            } else {
                self.top_bar(sidebar_width, window, colors, cx)
            })
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .px(px(MARGIN))
                    .pb(px(MARGIN))
                    .on_drag_move(cx.listener(Self::drag_edge))
                    .when(has_sidebar, |row| {
                        row.child(self.sidebar(sidebar_width, colors, cx))
                            .child(self.sidebar_edge(colors))
                    })
                    .children(
                        self.spaces
                            .shown()
                            .map(|space| self.panes(space, colors, cx).flex_1().min_w_0()),
                    ),
            )
            .children(
                (self.gallery.as_ref()).map(|gallery| self.themes(gallery, window, colors, cx)),
            )
            .children(
                (self.changes.as_ref())
                    .map(|changes| self.draw_changes(changes, window, colors, cx)),
            )
            // It must not lie over the place where a terminal is dropped.
            .when(!cx.has_active_drag(), |all| {
                all.children(Self::notice(colors, cx))
            })
            .children(
                self.palette
                    .as_ref()
                    .map(|palette| self.draw_palette(palette, window, colors, cx))
                    .into_iter()
                    .flatten(),
            )
    }
}

impl Workbench {
    fn top_bar(
        &self,
        sidebar_width: f32,
        window: &Window,
        colors: Colors,
        cx: &mut Context<Self>,
    ) -> Div {
        let button = |command: Command, name| {
            icon_button(command.title(), name, 28.0, label(command), colors)
                .on_click(cx.listener(move |this, _, window, cx| this.run(command, window, cx)))
        };
        let terminals = self.terminals.values();
        let waiting = terminals.filter(|terminal| terminal.read(cx).state().wants_attention());
        let waiting = waiting.count();
        let bell = button(Command::Notifications, "bell")
            .relative()
            .when(waiting > 0, |bell| {
                let text = format!("{}, {waiting} now", label(Command::Notifications));
                bell.aria_label(text).child(
                    div()
                        .absolute()
                        .top(px(5.0))
                        .right(px(5.0))
                        .size(px(7.0))
                        .rounded_full()
                        .bg(colors.waits),
                )
            });
        let step = |command, name, way| {
            let next = self
                .history
                .next(way, |pane| self.terminals.contains_key(&pane));
            button(command, name).when(next.is_none(), |button| button.opacity(0.4))
        };
        let plus = icon_button("new", "plus", 28.0, "Start something new", colors).on_click(
            cx.listener(|this, _, window, cx| this.toggle_palette(Shows::New, window, cx)),
        );
        div()
            .relative()
            .flex_none()
            .h(px(TOP_BAR))
            // Behind the buttons, which cover it. Windows moves and snaps the window from here,
            // and a double click makes it large.
            .child(
                div()
                    .absolute()
                    .size_full()
                    .window_control_area(WindowControlArea::Drag),
            )
            .child(
                div()
                    .relative()
                    .size_full()
                    .flex()
                    .items_center()
                    .pl(px(12.0))
                    .pr(px(MARGIN))
                    .child(
                        // Ends in line with the sidebar, when that has room for it.
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .when(self.has_sidebar, |left| left.min_w(px(sidebar_width)))
                            .child(window_buttons(window, colors, cx))
                            .child(
                                div()
                                    .flex_none()
                                    .pl(px(8.0))
                                    .pr(px(14.0))
                                    .text_size(px(14.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(APP_NAME),
                            )
                            .child(div().flex_1())
                            .child(
                                button_group(colors)
                                    .child(button(Command::ToggleSidebar, "panel-left"))
                                    .child(button(Command::Palette, "search")),
                            ),
                    )
                    .child(
                        button_group(colors)
                            .ml(px(10.0))
                            .child(step(Command::Back, "chevron-left", Way::Back))
                            .child(step(Command::Forward, "chevron-right", Way::Forward)),
                    )
                    .child(div().flex_1())
                    .child(
                        button_group(colors)
                            .child(button(Command::SplitRight, "columns-2"))
                            .child(button(Command::SplitBelow, "rows-2"))
                            .child(button(Command::Changes, "file-diff"))
                            .child(plus)
                            .child(bell)
                            .child(button(Command::Settings, "palette")),
                    ),
            )
    }
}

/// The name of a button, with its shortcut.
fn label(command: Command) -> String {
    format!("{} ({})", command.title(), command.shown_keys())
}

/// The window can still be moved, and nobody is left without a way back.
fn focus_bar(colors: Colors, cx: &mut Context<Workbench>) -> Div {
    div()
        .relative()
        .flex_none()
        .h(px(FOCUS_BAR))
        .flex()
        .justify_center()
        .child(
            div()
                .absolute()
                .size_full()
                .window_control_area(WindowControlArea::Drag),
        )
        .child(
            div()
                .id("leave focus mode")
                .role(Role::Button)
                .aria_label("Leave focus mode")
                // Otherwise Windows takes the click to move the window.
                .occlude()
                .relative()
                .flex()
                .items_center()
                .h_full()
                .px(px(10.0))
                .rounded(px(6.0))
                .text_size(px(11.0))
                .text_color(colors.muted)
                .hover(|style| style.bg(colors.text.opacity(0.06)))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.run(Command::FocusMode, window, cx);
                }))
                .child(format!(
                    "{} shows everything again",
                    Command::FocusMode.shown_keys()
                )),
        )
}

fn place(area: Rect) -> Div {
    div()
        .absolute()
        .left(px(area.left as f32))
        .top(px(area.top as f32))
        .w(px(area.width() as f32))
        .h(px(area.height() as f32))
}

/// A thin line, with room around it for the pointer.
fn draw_divider(divider: &Divider, is_dragging: bool, colors: Colors) -> impl IntoElement + use<> {
    const ROOM: f64 = 4.0;
    let (at, area) = (divider.position, divider.area);
    let is_beside = divider.axis == Axis::Horizontal;
    let area = if is_beside {
        Rect {
            left: at - ROOM,
            right: at + ROOM,
            ..area
        }
    } else {
        Rect {
            top: at - ROOM,
            bottom: at + ROOM,
            ..area
        }
    };
    let [first, second] = divider.id.panes();
    let line = div().bg(colors.line);
    place(area)
        .id(format!("divider {} {}", first.0, second.0))
        // A terminal can be dropped here too.
        .when(!is_dragging, |line| line.occlude())
        .flex()
        .items_center()
        .justify_center()
        .hover(|style| style.bg(colors.accent.opacity(0.25)))
        .map(|room| {
            if is_beside {
                room.cursor_col_resize().child(line.w(px(1.0)).h_full())
            } else {
                room.cursor_row_resize().child(line.h(px(1.0)).w_full())
            }
        })
        .on_drag(divider.id, |_, _, _, cx| cx.new(|_| Empty))
}

/// The three round buttons at the left. Windows itself does the work, as for its own buttons.
fn window_buttons(window: &Window, colors: Colors, cx: &Context<Workbench>) -> Div {
    let this = cx.entity().downgrade();
    let resting = (!window.is_window_active()).then(|| colors.text.opacity(0.2));
    let button = |id: &'static str, label, color: u32, sign, area| {
        let color: Hsla = rgb(color).into();
        let this = this.clone();
        div()
            .id(id)
            .role(Role::Button)
            .aria_label(label)
            .window_control_area(area)
            // A screen reader does not use the pointer, so Windows would not see it.
            .on_a11y_action(AccessibleAction::Click, move |_, window, cx| match area {
                WindowControlArea::Min => window.minimize_window(),
                WindowControlArea::Max => window.zoom_window(),
                WindowControlArea::Close => {
                    let answer = this.update(cx, |this, cx| this.may_close_window(window, cx));
                    if answer.unwrap_or(true) {
                        window.remove_window();
                    }
                }
                WindowControlArea::Drag => {}
            })
            .flex()
            .items_center()
            .justify_center()
            .w(px(21.0))
            .h(px(34.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(13.0))
                    .rounded_full()
                    .bg(resting.unwrap_or(color))
                    .group_hover(BUTTONS, move |style| style.bg(color))
                    .child(
                        div()
                            .invisible()
                            .group_hover(BUTTONS, |style| style.visible())
                            .child(icon(sign, 9.0, black().opacity(0.6))),
                    ),
            )
    };
    let large = if window.is_maximized() {
        "Restore"
    } else {
        "Maximize"
    };
    div()
        .group(BUTTONS)
        .occlude()
        .flex()
        .items_center()
        .child(button(
            "close",
            "Close",
            0xff5f57,
            "x",
            WindowControlArea::Close,
        ))
        .child(button(
            "minimize",
            "Minimize",
            0xfebc2e,
            "minus",
            WindowControlArea::Min,
        ))
        .child(button(
            "maximize",
            large,
            0x28c840,
            "maximize-2",
            WindowControlArea::Max,
        ))
}

const BUTTONS: &str = "window buttons";
