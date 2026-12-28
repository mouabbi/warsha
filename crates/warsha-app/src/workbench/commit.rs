//! The lower part of the changes panel: which files are in the commit, and its message.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{
    Context, Div, ElementId, Entity, Focusable, FontWeight, Role, SharedString, Stateful,
    Subscription, Toggled, Window, div, px,
};
use warsha_core::changes::shown_line;
use warsha_services::git::{File, GitError};

use super::changes::{Changes, shown_text};
use super::{CommitFiles, LeaveMessage, Workbench};
use crate::ui::{Colors, icon};

pub const CONTEXT: &str = "CommitMessage";

/// What stays when the panel is closed.
#[derive(Default)]
pub struct Commits {
    /// By the folder of the panel.
    messages: HashMap<PathBuf, String>,
    is_running: bool,
    last: Option<Outcome>,
}

struct Outcome {
    folder: PathBuf,
    is_error: bool,
    text: SharedString,
}

/// The next commit, as the open panel has it.
pub struct Draft {
    input: Entity<InputState>,
    /// The paths of files that are not in it. Places change when the files are read again.
    left_out: BTreeSet<String>,
    _typed: Subscription,
}

impl Draft {
    pub fn is_focused(&self, window: &Window, cx: &Context<Workbench>) -> bool {
        self.input.read(cx).focus_handle(cx).is_focused(window)
    }

    fn has(&self, file: &File) -> bool {
        file.not_for_commit().is_none() && !self.left_out.contains(&file.path)
    }
}

impl Workbench {
    pub(super) fn new_draft(
        &self,
        folder: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Draft {
        let message = self.commits.messages.get(folder).cloned();
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Message of the commit (C)")
                .default_value(message.unwrap_or_default())
        });
        let typed = cx.subscribe_in(&input, window, |this, input, event, _, cx| {
            if matches!(event, InputEvent::Change)
                && let Some(changes) = &this.changes
            {
                let text = input.read(cx).value().to_string();
                this.commits.messages.insert(changes.folder.clone(), text);
                cx.notify();
            }
        });
        Draft {
            input,
            left_out: BTreeSet::new(),
            _typed: typed,
        }
    }

    pub(super) fn write_message(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(changes) = &self.changes
            && !changes.files().is_empty()
        {
            let input = changes.draft.input.clone();
            input.update(cx, |input, cx| input.focus(window, cx));
            cx.notify();
        }
    }

    fn leave_message(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(changes) = &self.changes {
            window.focus(&changes.focus, cx);
            cx.notify();
        }
    }

    /// Takes a file into the commit, or leaves it out.
    pub(super) fn toggle_file(&mut self, place: usize, cx: &mut Context<Self>) {
        let Some(changes) = &mut self.changes else {
            return;
        };
        let Some(file) = changes.files().get(place) else {
            return;
        };
        let path = file.path.clone();
        if !changes.draft.left_out.remove(&path) {
            changes.draft.left_out.insert(path);
        }
        cx.notify();
    }

    pub(super) fn toggle_all_files(&mut self, cx: &mut Context<Self>) {
        let Some(changes) = &mut self.changes else {
            return;
        };
        if changes.draft.left_out.is_empty() {
            let paths = changes.files().iter().map(|file| file.path.clone());
            changes.draft.left_out = paths.collect();
        } else {
            changes.draft.left_out.clear();
        }
        cx.notify();
    }

    fn commit_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(changes) = &self.changes else {
            return;
        };
        let Some(files) = changes.found_files().cloned() else {
            return;
        };
        let message = changes.draft.input.read(cx).value().trim().to_owned();
        let all = files.status.files.iter().enumerate();
        let places: Vec<_> = all
            .filter(|(_, file)| changes.draft.has(file))
            .map(|(place, _)| place)
            .collect();
        if self.commits.is_running || message.is_empty() || places.is_empty() {
            return;
        }
        let folder = changes.folder.clone();
        let count = places.len();
        self.commits.is_running = true;
        self.commits.last = None;
        cx.notify();
        // It goes on when the panel is closed.
        let commit = cx.background_executor().spawn(async move {
            let chosen = places
                .iter()
                .filter_map(|place| files.status.files.get(*place));
            let chosen: Vec<_> = chosen.collect();
            files.repository.commit(&chosen, &message)
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = commit.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.after_commit(folder, count, result, window, cx);
            });
        })
        .detach();
    }

    fn after_commit(
        &mut self,
        folder: PathBuf,
        count: usize,
        result: Result<(), GitError>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.commits.is_running = false;
        let is_there = matches!(result, Ok(()) | Err(GitError::IndexIsOld { .. }));
        let text = match &result {
            Ok(()) if count == 1 => "Committed 1 file.".to_owned(),
            Ok(()) => format!("Committed {count} files."),
            Err(error) => shown_text(&error.to_string()),
        };
        if is_there {
            self.commits.messages.remove(&folder);
        }
        if let Some(changes) = &self.changes
            && changes.folder == folder
        {
            if is_there {
                let was_typing = changes.draft.is_focused(window, cx);
                let (input, focus) = (changes.draft.input.clone(), changes.focus.clone());
                input.update(cx, |input, cx| input.set_value("", window, cx));
                if was_typing {
                    window.focus(&focus, cx);
                }
            }
            self.look_for_changes(cx);
        }
        self.commits.last = Some(Outcome {
            folder,
            is_error: result.is_err(),
            text: text.into(),
        });
        cx.notify();
    }

    /// The box before the name of a file, or its free place.
    pub(super) fn check_box(
        &self,
        changes: &Changes,
        place: usize,
        file: &File,
        colors: Colors,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let id = ("in the commit", place);
        if file.not_for_commit().is_some() {
            return div().id(id).flex_none().size(px(16.0));
        }
        let name = format!("{} in the commit", shown_line(&file.path));
        draw_box(id, name, Some(changes.draft.has(file)), colors).on_click(cx.listener(
            move |this, _, _, cx| {
                cx.stop_propagation();
                this.toggle_file(place, cx);
            },
        ))
    }

    pub(super) fn draw_commit(
        &self,
        changes: &Changes,
        colors: Colors,
        cx: &mut Context<Self>,
    ) -> Div {
        let last = self.commits.last.as_ref();
        let last = last.filter(|last| last.folder == changes.folder);
        let files = changes.files();
        let count = files.iter().filter(|file| changes.draft.has(file)).count();
        let is_running = self.commits.is_running;
        let has_message = !changes.draft.input.read(cx).value().trim().is_empty();
        let is_ready = !is_running && has_message && count > 0;
        let text = if is_running {
            "Committing…".to_owned()
        } else if count == files.len() {
            "Commit all".to_owned()
        } else {
            format!("Commit {count}")
        };
        let all = match count {
            0 => Some(false),
            count if count == files.len() => Some(true),
            _ => None,
        };
        let row = div()
            .flex()
            .items_center()
            .gap(px(10.0))
            .child(
                div().pl(px(8.0)).child(
                    draw_box(
                        "all files",
                        "All files in the commit (A)".into(),
                        all,
                        colors,
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_all_files(cx))),
                ),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .h(px(32.0))
                    .items_center()
                    .rounded(px(9.0))
                    .border_1()
                    .border_color(colors.text.opacity(0.16))
                    .bg(colors.canvas)
                    .child(
                        Input::new(&changes.draft.input)
                            .aria_label("Message of the commit")
                            .appearance(false),
                    ),
            )
            .child(
                div()
                    .id("commit")
                    .role(Role::Button)
                    .aria_label(SharedString::from(text.clone()))
                    .flex()
                    .flex_none()
                    .h(px(32.0))
                    .items_center()
                    .px(px(14.0))
                    .rounded_full()
                    .font_weight(FontWeight::MEDIUM)
                    .bg(colors.accent.opacity(if is_ready { 0.35 } else { 0.12 }))
                    .when(!is_ready, |button| button.text_color(colors.muted))
                    .when(is_ready, |button| {
                        button.hover(|style| style.bg(colors.accent.opacity(0.45)))
                    })
                    .child(text)
                    .on_click(cx.listener(|this, _, window, cx| this.commit_files(window, cx))),
            );
        div()
            .key_context(CONTEXT)
            .on_action(cx.listener(|this, _: &CommitFiles, window, cx| {
                this.commit_files(window, cx);
            }))
            .on_action(cx.listener(|this, _: &LeaveMessage, window, cx| {
                this.leave_message(window, cx);
            }))
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(8.0))
            .children(last.map(|last| {
                div()
                    .id("last commit")
                    .role(Role::Status)
                    .aria_label(last.text.clone())
                    .max_h(px(76.0))
                    .overflow_y_scroll()
                    .text_size(px(12.0))
                    .text_color(if last.is_error {
                        colors.error
                    } else {
                        colors.done
                    })
                    .child(last.text.clone())
            }))
            .when(!files.is_empty(), |all| all.child(row))
    }
}

/// `None` stands for some of several.
fn draw_box(
    id: impl Into<ElementId>,
    label: String,
    is_on: Option<bool>,
    colors: Colors,
) -> Stateful<Div> {
    let sign = match is_on {
        Some(true) => Some("check"),
        Some(false) => None,
        None => Some("minus"),
    };
    div()
        .id(id)
        .role(Role::CheckBox)
        .aria_label(SharedString::from(label))
        .aria_toggled(is_on.map_or(Toggled::Mixed, Into::into))
        .flex()
        .flex_none()
        .size(px(16.0))
        .items_center()
        .justify_center()
        .rounded(px(5.0))
        .border_1()
        .border_color(colors.text.opacity(0.35))
        .when(sign.is_some(), |square| {
            square
                .bg(colors.accent.opacity(0.45))
                .border_color(colors.accent)
        })
        .hover(|style| style.border_color(colors.accent))
        .children(sign.map(|sign| icon(sign, 11.0, colors.text)))
}
