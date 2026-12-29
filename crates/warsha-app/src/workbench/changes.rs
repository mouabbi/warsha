//! What changed since the last commit, in the repository of the active terminal (F50).

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::component::live_region::LiveRegion;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, Div, FocusHandle, FontWeight, KeyUpEvent,
    ListHorizontalSizingBehavior, MouseButton, Role, ScrollStrategy, SharedString, Stateful, Task,
    UniformListScrollHandle, Window, div, px, uniform_list,
};
use warsha_core::changes::{name_and_folder, shown_line};
use warsha_services::git::{
    Change, File, GitError, LineKind, Lines, Repository, Status, side_by_side,
};
use warsha_services::process::Cancel;

use super::commit::Draft;
use super::{
    ChangesBeside, ChangesLarge, CloseChanges, CommitFiles, LeaveMessage, LinesDown, LinesUp,
    MARGIN, NextFile, PreviousFile, PushCommits, ReadAgain, ToggleAllFiles, ToggleFile, Workbench,
    WriteMessage, commit,
};
use crate::ui::{Colors, TERMINAL_FONT, floating, icon_button};

pub const CONTEXT: &str = "Changes";
/// SPEC.md, section 5.2.
const WIDTH: f32 = 820.0;
const HEIGHT: f32 = 560.0;
const FILES: f32 = 280.0;
const FILES_LARGE: f32 = 320.0;
/// Below this width of the panel, the list of files is smaller.
const NARROW: f32 = 640.0;
const FILE: f32 = 28.0;
const LINE: f32 = 19.0;
const TEXT: f32 = 12.0;
/// Of a letter of the terminal font at that size, and a little more.
const LETTER: f32 = 7.25;

const NUMBER: f32 = 52.0;
const SIGN: f32 = 16.0;

/// Between two looks at the repository while the panel is open, and more when a look takes long.
const REST: Duration = Duration::from_secs(3);
const RESTS_PER_LOOK: u32 = 10;
/// More lines than this are read again only when the list of files changed.
const MOST_WATCHED: usize = 2000;

/// How the panel looks. It stays so when the panel is opened again.
#[derive(Clone, Copy, Default)]
pub struct Look {
    /// Over all terminals, and not only a part of the window.
    is_large: bool,
    /// Old and new lines in two columns.
    is_beside: bool,
}

#[derive(Clone, Copy)]
enum Column {
    Old,
    New,
}

/// The open panel.
pub struct Changes {
    pub focus: FocusHandle,
    pub folder: PathBuf,
    pub draft: Draft,
    found: Found,
    /// The place of the file whose lines are shown.
    chosen: usize,
    lines: Shown,
    /// The path of the file that `lines` belongs to.
    lines_of: String,
    files_scroll: UniformListScrollHandle,
    lines_scroll: UniformListScrollHandle,
    /// Stop the Git commands that nobody waits for any more.
    looks: Cancel,
    reads: Cancel,
    /// Whether one of them still works.
    is_looking: bool,
    is_reading: bool,
    /// Quiet looks in a row that failed.
    failures: u32,
    /// Looks again from time to time, until the panel is closed.
    _watch: Option<Task<()>>,
}

enum Found {
    /// There are no files to show, and this is why.
    Nothing(SharedString),
    Files(Arc<Files>),
}

pub struct Files {
    pub repository: Repository,
    pub status: Status,
}

impl Files {
    fn find(folder: &Path, cancel: &Cancel) -> Result<Option<Self>, GitError> {
        let Some(repository) = Repository::find(folder, cancel)? else {
            return Ok(None);
        };
        let status = repository.status(cancel)?;
        Ok(Some(Self { repository, status }))
    }
}

#[derive(PartialEq)]
enum Shown {
    Nothing(SharedString),
    Lines {
        lines: Vec<Line>,
        widest: usize,
        /// The rows of two columns, as places in `lines`.
        beside: Vec<(Option<usize>, Option<usize>)>,
    },
}

#[derive(PartialEq)]
struct Line {
    kind: LineKind,
    old: SharedString,
    new: SharedString,
    text: SharedString,
}

impl Drop for Changes {
    fn drop(&mut self) {
        self.looks.cancel();
        self.reads.cancel();
    }
}

impl Changes {
    pub fn is_focused(&self, window: &Window, cx: &Context<Workbench>) -> bool {
        self.focus.is_focused(window) || self.draft.is_focused(window, cx)
    }

    pub fn found_files(&self) -> Option<&Arc<Files>> {
        match &self.found {
            Found::Files(files) => Some(files),
            Found::Nothing(_) => None,
        }
    }

    pub fn files(&self) -> &[File] {
        match &self.found {
            Found::Files(files) => &files.status.files,
            Found::Nothing(_) => &[],
        }
    }
}

impl Workbench {
    pub(super) fn toggle_changes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.changes.is_some() {
            return self.close_changes(window, cx);
        }
        let folder = self.active_folder(cx);
        let focus = cx.focus_handle();
        // Keys choose a file now, and do not go to the program.
        window.focus(&focus, cx);
        let nothing = "This terminal does not tell its folder.";
        let place = PathBuf::from(folder.clone().unwrap_or_default());
        let draft = self.new_draft(&place, window, cx);
        self.changes = Some(Changes {
            focus,
            found: Found::Nothing(
                if folder.is_some() {
                    "Looking…"
                } else {
                    nothing
                }
                .into(),
            ),
            folder: place,
            draft,
            chosen: 0,
            lines: Shown::Nothing("".into()),
            lines_of: String::new(),
            files_scroll: UniformListScrollHandle::new(),
            lines_scroll: UniformListScrollHandle::new(),
            looks: Cancel::default(),
            reads: Cancel::default(),
            is_looking: false,
            is_reading: false,
            failures: 0,
            _watch: folder.is_some().then(|| Self::watch(window, cx)),
        });
        if folder.is_some() {
            self.look_for_changes(cx);
        }
        cx.notify();
    }

    fn watch(window: &Window, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn_in(window, async move |this, cx| {
            let mut rest = REST;
            loop {
                cx.background_executor().timer(rest).await;
                let look = this.update_in(cx, |this, window, cx| {
                    // Nobody sees it, or the answer would be old at once.
                    if !window.is_window_active() || this.is_committing() {
                        return None;
                    }
                    this.start_look(true, cx)
                });
                match look {
                    Ok(Some(look)) => {
                        let start = Instant::now();
                        look.await;
                        rest = REST.max(start.elapsed() * RESTS_PER_LOOK);
                    }
                    Ok(None) => {}
                    Err(_) => return,
                }
            }
        })
    }

    fn close_changes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.changes = None;
        self.back_to_terminal(window, cx);
    }

    pub(super) fn look_for_changes(&mut self, cx: &mut Context<Self>) {
        if let Some(look) = self.start_look(false, cx) {
            look.detach();
        }
    }

    /// A quiet look is one that the user did not ask for.
    fn start_look(&mut self, is_quiet: bool, cx: &mut Context<Self>) -> Option<Task<()>> {
        let changes = self.changes.as_mut()?;
        if changes.folder.as_os_str().is_empty() || (is_quiet && changes.is_looking) {
            return None;
        }
        changes.looks.cancel();
        changes.is_looking = true;
        let cancel = Cancel::default();
        changes.looks = cancel.clone();
        let folder = changes.folder.clone();
        let looks = cx.background_executor().spawn({
            let cancel = cancel.clone();
            async move { Files::find(&folder, &cancel) }
        });
        Some(cx.spawn(async move |this, cx| {
            let found = looks.await;
            let _ = this.update(cx, |this, cx| {
                if !cancel.is_cancelled() {
                    this.take_changes(found, is_quiet, cx);
                }
            });
        }))
    }

    fn take_changes(
        &mut self,
        found: Result<Option<Files>, GitError>,
        is_quiet: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(changes) = &mut self.changes else {
            return;
        };
        changes.is_looking = false;
        changes.failures = if found.is_err() {
            changes.failures + 1
        } else {
            0
        };
        if is_quiet {
            let is_same = match (&found, changes.found_files()) {
                (Ok(Some(new)), Some(old)) => new.status == old.status,
                // Git can fail for a moment, while another command works.
                (Err(_), Some(_)) if changes.failures < 3 => return,
                _ => false,
            };
            if is_same {
                // A line can change without another count.
                let is_long = matches!(&changes.lines, Shown::Lines { lines, .. } if lines.len() > MOST_WATCHED);
                if !is_long && !changes.is_reading {
                    let chosen = changes.chosen;
                    self.read_file(chosen, true, cx);
                }
                return;
            }
        }
        let before = changes.files().get(changes.chosen);
        let before = before.map(|file| file.path.clone());
        changes.found = match found {
            Ok(Some(files)) => Found::Files(Arc::new(files)),
            Ok(None) => Found::Nothing("This folder is in no Git repository.".into()),
            Err(error) => Found::Nothing(shown_text(&error.to_string()).into()),
        };
        if let Some(files) = changes.found_files().cloned() {
            changes.draft.read_again(&files.status.files);
        }
        let same = changes
            .files()
            .iter()
            .position(|file| Some(&file.path) == before.as_ref());
        let last = changes.files().len().saturating_sub(1);
        let place = same.unwrap_or(changes.chosen.min(last));
        // The list stays where the user moved it.
        self.read_file(place, false, cx);
    }

    fn choose_file(&mut self, place: usize, cx: &mut Context<Self>) {
        if let Some(changes) = &self.changes {
            let scroll = &changes.files_scroll;
            scroll.scroll_to_item(place, ScrollStrategy::Nearest);
        }
        self.read_file(place, false, cx);
    }

    /// Quietly, nothing is drawn when the lines are the same.
    fn read_file(&mut self, place: usize, is_quiet: bool, cx: &mut Context<Self>) {
        let Some(changes) = &mut self.changes else {
            return;
        };
        if !is_quiet {
            cx.notify();
        }
        changes.reads.cancel();
        changes.is_reading = false;
        let cancel = Cancel::default();
        changes.reads = cancel.clone();
        changes.chosen = place;
        let Found::Files(files) = &changes.found else {
            changes.lines = Shown::Nothing("".into());
            return;
        };
        let Some(file) = files.status.files.get(place) else {
            changes.lines_of.clear();
            changes.lines = Shown::Nothing("Nothing changed since the last commit.".into());
            return;
        };
        // After reading again, the old lines of the same file stay until the new ones are here.
        if changes.lines_of != file.path {
            changes.lines_of.clone_from(&file.path);
            changes.lines = Shown::Nothing("Reading…".into());
            changes.lines_scroll = UniformListScrollHandle::new();
        }
        changes.is_reading = true;
        let files = Arc::clone(files);
        let reads = cx.background_executor().spawn({
            let cancel = cancel.clone();
            async move {
                let file = &files.status.files[place];
                let lines = files.repository.diff(&files.status, file, &cancel);
                let is_error = lines.is_err();
                let lines = match lines {
                    Ok(lines) if lines.is_empty() => Shown::Nothing(empty(file).into()),
                    Ok(lines) => {
                        let beside = side_by_side(&lines);
                        let lines: Vec<_> = lines.iter().map(Line::new).collect();
                        let longest = lines.iter().enumerate();
                        let widest = longest.max_by_key(|(_, line)| width(&line.text));
                        let widest = widest.map_or(0, |(place, _)| place);
                        Shown::Lines {
                            lines,
                            widest,
                            beside,
                        }
                    }
                    Err(error) => Shown::Nothing(shown_text(&error.to_string()).into()),
                };
                (lines, is_error)
            }
        });
        cx.spawn(async move |this, cx| {
            let (lines, is_error) = reads.await;
            let _ = this.update(cx, |this, cx| {
                if let Some(changes) = &mut this.changes
                    && !cancel.is_cancelled()
                {
                    changes.is_reading = false;
                    let had_lines = matches!(changes.lines, Shown::Lines { .. });
                    // Such as while a program writes the file.
                    let is_worse = is_error && had_lines;
                    if !is_quiet || (changes.lines != lines && !is_worse) {
                        changes.lines = lines;
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    fn step_file(&mut self, by: isize, cx: &mut Context<Self>) {
        let Some(changes) = &self.changes else {
            return;
        };
        let place = changes.chosen.saturating_add_signed(by);
        if place != changes.chosen && place < changes.files().len() {
            self.choose_file(place, cx);
        }
    }

    fn toggle_beside(&mut self, cx: &mut Context<Self>) {
        self.changes_look.is_beside = !self.changes_look.is_beside;
        let is_beside = self.changes_look.is_beside;
        cx.notify();
        let Some(changes) = &mut self.changes else {
            return;
        };
        let Shown::Lines { lines, beside, .. } = &changes.lines else {
            return;
        };
        // The view stays near the line at the top.
        let count = if is_beside { lines.len() } else { beside.len() };
        let top = {
            let scroll = changes.lines_scroll.0.borrow().base_handle.clone();
            let height = scroll.max_offset().y + scroll.bounds().size.height;
            // Without a height nothing was drawn yet.
            let part = -scroll.offset().y / height.max(px(1.0));
            (part * count as f32).round() as usize
        };
        let top = if is_beside {
            let has_top =
                |row: &(Option<usize>, Option<usize>)| row.0 == Some(top) || row.1 == Some(top);
            beside.iter().position(has_top)
        } else {
            beside.get(top).and_then(|row| row.0.or(row.1))
        };
        changes.lines_scroll = UniformListScrollHandle::new();
        let top = top.unwrap_or(0);
        changes
            .lines_scroll
            .scroll_to_item_strict(top, ScrollStrategy::Top);
    }

    fn toggle_large(&mut self, cx: &mut Context<Self>) {
        self.changes_look.is_large = !self.changes_look.is_large;
        cx.notify();
    }

    /// Moves the lines by nearly a page.
    fn page_lines(&self, by: f32, cx: &mut Context<Self>) {
        let Some(changes) = &self.changes else {
            return;
        };
        let scroll = changes.lines_scroll.0.borrow().base_handle.clone();
        let height = scroll.bounds().size.height;
        // Rows are drawn in whole points of the screen, so their height is not exactly `LINE`.
        let most = scroll.max_offset().y;
        let mut offset = scroll.offset();
        offset.y = (offset.y - height * 0.9 * by).clamp(-most, px(0.0));
        scroll.set_offset(offset);
        cx.notify();
    }

    /// Only the rows that can be seen.
    fn file_rows(&self, rows: Range<usize>, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let Some(changes) = &self.changes else {
            return Vec::new();
        };
        let colors = Colors::get(cx);
        let files = changes.files().iter().enumerate();
        let files = files.skip(rows.start).take(rows.len());
        let drawn = files.map(|(place, file)| {
            let check = self.check_box(changes, place, file, colors, cx);
            draw_file(file, place, place == changes.chosen, check, colors)
                .on_click(cx.listener(move |this, _, _, cx| this.choose_file(place, cx)))
        });
        drawn.collect()
    }

    fn line_rows(&self, rows: Range<usize>, cx: &mut Context<Self>) -> Vec<Div> {
        let Some(Changes {
            lines: Shown::Lines { lines, .. },
            ..
        }) = &self.changes
        else {
            return Vec::new();
        };
        let colors = Colors::get(cx);
        let lines = lines.iter().skip(rows.start).take(rows.len());
        lines.map(|line| draw_line(line, colors)).collect()
    }

    fn column_rows(&self, column: Column, rows: Range<usize>, cx: &mut Context<Self>) -> Vec<Div> {
        let Some(Changes {
            lines:
                Shown::Lines {
                    lines,
                    widest,
                    beside,
                },
            ..
        }) = &self.changes
        else {
            return Vec::new();
        };
        let colors = Colors::get(cx);
        // All rows of both columns are equally wide, so that they move together.
        let letters = lines.get(*widest).map_or(0, |line| width(&line.text));
        let row_width = px(NUMBER + SIGN + LETTER * letters as f32 + 24.0);
        let rows = beside.iter().skip(rows.start).take(rows.len());
        let rows = rows.map(|row| {
            let place = match column {
                Column::Old => row.0,
                Column::New => row.1,
            };
            let line = place.and_then(|place| lines.get(place));
            draw_half(line, column, colors).w(row_width)
        });
        rows.collect()
    }

    fn column(
        &self,
        column: Column,
        count: usize,
        scroll: &UniformListScrollHandle,
        cx: &mut Context<Self>,
    ) -> Div {
        let id = match column {
            Column::Old => "old lines",
            Column::New => "new lines",
        };
        let rows =
            cx.processor(move |this, rows: Range<usize>, _, cx| this.column_rows(column, rows, cx));
        let list = uniform_list(id, count, rows)
            .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
            // Both have the same one.
            .track_scroll(scroll)
            .size_full();
        div().flex_1().min_w_0().h_full().child(list)
    }

    fn draw_lines(&self, changes: &Changes, colors: Colors, cx: &mut Context<Self>) -> AnyElement {
        let scroll = &changes.lines_scroll;
        match &changes.lines {
            Shown::Nothing(text) => nothing(text, colors),
            Shown::Lines { beside, .. } if self.changes_look.is_beside => div()
                .flex()
                .size_full()
                .gap(px(6.0))
                .child(self.column(Column::Old, beside.len(), scroll, cx))
                .child(self.column(Column::New, beside.len(), scroll, cx))
                .into_any_element(),
            Shown::Lines { lines, widest, .. } => uniform_list(
                "changed lines",
                lines.len(),
                cx.processor(|this, rows: Range<usize>, _, cx| this.line_rows(rows, cx)),
            )
            .with_width_from_item(Some(*widest))
            .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
            .track_scroll(scroll)
            .size_full()
            .into_any_element(),
        }
    }

    /// Lies over everything below the top bar, so that a click beside the panel closes it.
    pub(super) fn draw_changes(
        &self,
        changes: &Changes,
        window: &Window,
        colors: Colors,
        cx: &mut Context<Self>,
    ) -> Div {
        let room = window.viewport_size();
        let look = self.changes_look;
        let mut width = room.width - px(2.0 * MARGIN);
        let mut height = room.height - px(self.top() + MARGIN);
        if !look.is_large {
            width = width.min(px(WIDTH));
            height = height.min(px(HEIGHT));
        }
        let files_width = if width < px(NARROW) {
            width * 0.36
        } else if width <= px(WIDTH) {
            px(FILES)
        } else {
            px(FILES_LARGE)
        };
        let count = changes.files().len();
        let files = uniform_list(
            "changed files",
            count,
            cx.processor(|this, rows: Range<usize>, _, cx| this.file_rows(rows, cx)),
        )
        .track_scroll(&changes.files_scroll)
        .size_full();
        let lines = self.draw_lines(changes, colors, cx);
        let content = match &changes.found {
            Found::Nothing(text) => nothing(text, colors),
            Found::Files(_) => div()
                .flex()
                .size_full()
                .child(
                    div()
                        .id("file list")
                        .role(Role::ListBox)
                        .aria_label("Changed files")
                        .flex_none()
                        .w(files_width)
                        .h_full()
                        .pr(px(8.0))
                        .border_r_1()
                        .border_color(colors.line)
                        .child(files),
                )
                .child(div().flex_1().min_w_0().h_full().pl(px(8.0)).child(lines))
                .into_any_element(),
        };
        let chosen = changes.files().get(changes.chosen);
        let chosen = chosen.map(|file| {
            // Without the counts, which change all the time while an agent works.
            let (name, kind) = (shown_line(&file.path), kind(file).1);
            format!("{name}, {kind}{}", Self::tell_box(changes, file))
        });
        let panel = floating("changes panel", colors)
            .role(Role::Dialog)
            .aria_label("Changes")
            .on_action(cx.listener(|this, _: &CloseChanges, window, cx| {
                this.close_changes(window, cx);
            }))
            .on_action(cx.listener(|this, _: &NextFile, _, cx| this.step_file(1, cx)))
            .on_action(cx.listener(|this, _: &PreviousFile, _, cx| this.step_file(-1, cx)))
            .on_action(cx.listener(|this, _: &LinesDown, _, cx| this.page_lines(1.0, cx)))
            .on_action(cx.listener(|this, _: &LinesUp, _, cx| this.page_lines(-1.0, cx)))
            .on_action(cx.listener(|this, _: &ChangesBeside, _, cx| this.toggle_beside(cx)))
            .on_action(cx.listener(|this, _: &ChangesLarge, _, cx| this.toggle_large(cx)))
            .on_key_up(cx.listener(|this, event: &KeyUpEvent, _, _| {
                if matches!(event.keystroke.key.as_str(), "enter" | "p") {
                    this.key_is_up();
                }
            }))
            .on_action(cx.listener(|this, _: &ToggleFile, _, cx| {
                if let Some(place) = this.changes.as_ref().map(|changes| changes.chosen) {
                    this.toggle_file(place, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &ToggleAllFiles, _, cx| this.toggle_all_files(cx)))
            .on_action(cx.listener(|this, _: &PushCommits, window, cx| {
                if this.is_new_press() {
                    this.push_commits(window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &WriteMessage, window, cx| {
                this.write_message(window, cx);
            }))
            .on_action(cx.listener(|this, _: &ReadAgain, _, cx| this.look_for_changes(cx)))
            .top_0()
            .left((room.width - width) / 2.0)
            .w(width)
            .h(height)
            .child(header(changes, look, colors, cx))
            // The keys count only here, as the message has letters too.
            .child(
                div()
                    .key_context(CONTEXT)
                    .track_focus(&changes.focus)
                    .flex_1()
                    .min_h_0()
                    .child(content),
            )
            .child(self.draw_commit(changes, window, colors, cx))
            // The focus stays in the panel, so a screen reader would not tell the file.
            .child(
                LiveRegion::new("changed file", chosen.unwrap_or_default())
                    .absolute()
                    .size_0()
                    .overflow_hidden(),
            );
        // The top bar stays free, to move and close the window.
        div()
            .absolute()
            .top(px(self.top()))
            .bottom_0()
            .left_0()
            .right_0()
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| this.close_changes(window, cx)),
            )
            .child(panel.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()))
    }
}

impl Line {
    fn new(line: &warsha_services::git::DiffLine) -> Self {
        let number = |number: Option<u32>| number.map(|n| n.to_string()).unwrap_or_default();
        Self {
            kind: line.kind,
            old: number(line.old).into(),
            new: number(line.new).into(),
            text: shown_line(&line.text).into(),
        }
    }
}

/// What Git says can have the name of a file in it.
pub fn shown_text(text: &str) -> String {
    let lines: Vec<_> = text.lines().map(shown_line).collect();
    lines.join("\n")
}

/// Nearly, to find the widest line: letters of Chinese and pictures need two places.
fn width(text: &str) -> usize {
    text.chars()
        .map(|c| if c < '\u{1100}' { 1 } else { 2 })
        .sum()
}

/// Why a file has no lines to show.
fn empty(file: &File) -> &'static str {
    match file.lines {
        Lines::Binary => "This is no text.",
        _ if file.old_path.is_some() => "Only the name changed.",
        _ => "There are no changed lines.",
    }
}

fn nothing(text: &SharedString, colors: Colors) -> AnyElement {
    div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .px(px(20.0))
        .text_color(colors.muted)
        .child(text.clone())
        .into_any_element()
}

fn header(changes: &Changes, look: Look, colors: Colors, cx: &Context<Workbench>) -> Div {
    let (mut place, mut warning) = (String::new(), None);
    let (mut added, mut removed) = (0, 0);
    if let Found::Files(files) = &changes.found {
        let status = &files.status;
        let name = files.repository.root.file_name();
        let name = name.map(|name| name.to_string_lossy().into_owned());
        let branch = status.branch.as_deref().unwrap_or("no branch");
        place = shown_line(&format!("{}, {branch}", name.unwrap_or_default()));
        for file in &status.files {
            if let Lines::Text {
                added: a,
                removed: r,
            } = file.lines
            {
                added += a;
                removed += r;
            }
        }
        warning = status.warning.as_deref().map(shown_text);
    }
    let count = match changes.files().len() {
        0 => String::new(),
        1 => "1 file".to_owned(),
        count => format!("{count} files"),
    };
    div()
        .flex()
        .flex_col()
        .flex_none()
        .gap(px(4.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.0))
                .child(
                    div()
                        .flex_none()
                        .text_size(px(14.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Changes"),
                )
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_color(colors.muted)
                        .child(place),
                )
                .child(div().flex_1())
                .child(div().flex_none().text_color(colors.muted).child(count))
                .when(added + removed > 0, |row| {
                    row.child(counts(added, removed, colors))
                })
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .child(
                            switch(
                                "beside",
                                "columns-2",
                                "Side by side (S)",
                                look.is_beside,
                                colors,
                            )
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_beside(cx))),
                        )
                        .child(
                            switch(
                                "large",
                                "maximize-2",
                                "Full size (F)",
                                look.is_large,
                                colors,
                            )
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_large(cx))),
                        )
                        .child(
                            icon_button(
                                "read again",
                                "refresh-cw",
                                24.0,
                                "Read again (F5)",
                                colors,
                            )
                            .on_click(cx.listener(|this, _, _, cx| this.look_for_changes(cx))),
                        )
                        .child(
                            icon_button("close changes", "x", 24.0, "Close (Escape)", colors)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.close_changes(window, cx);
                                })),
                        ),
                ),
        )
        // A short list would look complete.
        .children(warning.map(|warning| {
            div()
                .max_h(px(48.0))
                .overflow_hidden()
                .text_size(px(12.0))
                .text_color(colors.waits)
                .child(warning)
        }))
}

fn counts(added: u32, removed: u32, colors: Colors) -> Div {
    div()
        .flex()
        .flex_none()
        .gap(px(6.0))
        .text_size(px(11.0))
        .child(div().text_color(colors.done).child(format!("+{added}")))
        .child(div().text_color(colors.error).child(format!("−{removed}")))
}

/// The letter that Git and editors use, and its name.
fn kind(file: &File) -> (&'static str, &'static str) {
    if file.conflict {
        return ("!", "conflict");
    }
    if file.untracked {
        return ("U", "new");
    }
    match file.unstaged.or(file.staged) {
        Some(Change::Deleted) => ("D", "deleted"),
        // It can be changed again after it was added to the next commit.
        _ if file.staged == Some(Change::Added) => ("A", "added"),
        Some(Change::Added) => ("A", "added"),
        _ if file.old_path.is_some() => ("R", "renamed"),
        _ => ("M", "modified"),
    }
}

/// For a screen reader.
fn describe(file: &File) -> String {
    let lines = match file.lines {
        Lines::Text { added, removed } => format!(", {added} lines added, {removed} removed"),
        Lines::Binary => ", no text".to_owned(),
        Lines::Unknown => String::new(),
    };
    format!("{}, {}{lines}", shown_line(&file.path), kind(file).1)
}

fn draw_file(
    file: &File,
    place: usize,
    is_chosen: bool,
    check: Stateful<Div>,
    colors: Colors,
) -> Stateful<Div> {
    let (letter, _) = kind(file);
    let color = match letter {
        "U" | "A" => colors.done,
        "D" | "!" => colors.error,
        "R" => colors.accent,
        _ => colors.waits,
    };
    let (name, folder) = name_and_folder(&file.path);
    div()
        // With its path: when the list moves under the mouse, a click must not count for another file.
        .id(SharedString::from(format!("file {place} {}", file.path)))
        .role(Role::ListBoxOption)
        .aria_label(SharedString::from(describe(file)))
        .aria_selected(is_chosen)
        .flex()
        .w_full()
        .h(px(FILE))
        .items_center()
        .gap(px(7.0))
        .px(px(8.0))
        .rounded(px(8.0))
        .when(is_chosen, |row| row.bg(colors.accent.opacity(0.20)))
        .when(!is_chosen, |row| {
            row.hover(|style| style.bg(colors.text.opacity(0.07)))
        })
        .child(check)
        .child(
            div()
                .flex_none()
                .w(px(12.0))
                .text_size(px(11.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(color)
                .child(letter),
        )
        .child(div().min_w(px(40.0)).truncate().child(name))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(11.0))
                .text_color(colors.muted)
                .child(folder),
        )
        .when_some(
            match file.lines {
                Lines::Text { added, removed } => Some((added, removed)),
                _ => None,
            },
            |row, (added, removed)| row.child(counts(added, removed, colors)),
        )
}

/// A button that stays pressed.
fn switch(
    id: &'static str,
    icon: &str,
    label: &'static str,
    is_on: bool,
    colors: Colors,
) -> Stateful<Div> {
    icon_button(id, icon, 24.0, label, colors)
        .aria_toggled(is_on.into())
        .when(is_on, |button| button.bg(colors.accent.opacity(0.25)))
}

fn number(number: &SharedString, colors: Colors) -> Div {
    div()
        .flex_none()
        .w(px(NUMBER))
        .pr(px(6.0))
        .text_right()
        .text_color(colors.muted.opacity(0.7))
        .child(number.clone())
}

fn row(numbers: Vec<Div>, line: &Line, colors: Colors) -> Div {
    let (sign, tint) = match line.kind {
        LineKind::Added => ("+", Some(colors.done)),
        LineKind::Removed => ("−", Some(colors.error)),
        _ => ("", None),
    };
    let is_text = !matches!(line.kind, LineKind::Hunk | LineKind::Note);
    empty_row()
        .when_some(tint, |row, tint| row.bg(tint.opacity(0.13)))
        .when(!is_text, |row| row.text_color(colors.accent))
        .children(numbers)
        .child(
            div()
                .flex_none()
                .w(px(SIGN))
                .when_some(tint, |sign, tint| sign.text_color(tint))
                .child(sign),
        )
        .child(div().flex_none().pr(px(12.0)).child(line.text.clone()))
}

fn empty_row() -> Div {
    div()
        .flex()
        .flex_none()
        .min_w_full()
        .h(px(LINE))
        .items_center()
        .whitespace_nowrap()
        .font_family(TERMINAL_FONT)
        .text_size(px(TEXT))
}

fn draw_line(line: &Line, colors: Colors) -> Div {
    let numbers = vec![number(&line.old, colors), number(&line.new, colors)];
    row(numbers, line, colors)
}

/// A line in one of two columns, or the free place beside a line that the other file does not have.
fn draw_half(line: Option<&Line>, column: Column, colors: Colors) -> Div {
    let Some(line) = line else {
        return empty_row().bg(colors.text.opacity(0.03));
    };
    let its_number = match column {
        Column::Old => &line.old,
        Column::New => &line.new,
    };
    row(vec![number(its_number, colors)], line, colors)
}

/// The keys of the panel.
pub fn bind(cx: &mut App) {
    use gpui_kit::KeyBinding;
    let on = Some(CONTEXT);
    let message = format!("{} > Input", commit::CONTEXT);
    let message = Some(message.as_str());
    cx.bind_keys([
        KeyBinding::new("escape", LeaveMessage, message),
        KeyBinding::new("enter", CommitFiles, message),
        KeyBinding::new("tab", LeaveMessage, message),
        KeyBinding::new("shift-tab", LeaveMessage, message),
        KeyBinding::new("escape", CloseChanges, on),
        KeyBinding::new("up", PreviousFile, on),
        KeyBinding::new("down", NextFile, on),
        KeyBinding::new("pageup", LinesUp, on),
        KeyBinding::new("pagedown", LinesDown, on),
        KeyBinding::new("space", ToggleFile, on),
        KeyBinding::new("a", ToggleAllFiles, on),
        KeyBinding::new("c", WriteMessage, on),
        KeyBinding::new("p", PushCommits, on),
        KeyBinding::new("f5", ReadAgain, on),
        KeyBinding::new("s", ChangesBeside, on),
        KeyBinding::new("f", ChangesLarge, on),
    ]);
}
