//! The lower part of the changes panel: which files are in the commit, and its message.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::*;
use gpui_kit::{
    Context, Div, ElementId, Entity, Focusable, FontWeight, Role, SharedString, Stateful,
    Subscription, Toggled, Window, div, px,
};
use warsha_core::changes::shown_line;
use warsha_services::git::{File, GitError, Status};

use super::changes::{Changes, shown_text};
use super::{CommitFiles, LeaveMessage, Workbench};
use crate::ui::{Colors, icon};

pub const CONTEXT: &str = "CommitMessage";
const COMMITTING: &str = "Committing…";
const PUSHING: &str = "Pushing…";

/// What stays when the panel is closed.
#[derive(Default)]
pub struct Commits {
    /// By the folder of the panel.
    messages: HashMap<PathBuf, String>,
    /// What is done now.
    running: Option<&'static str>,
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
    /// The paths of its files, as places change when the files are read again. `None` before
    /// they were read.
    chosen: Option<BTreeSet<String>>,
    /// The last commit when they were read.
    commit: Option<String>,
    /// Enter and P that are held must not try again and again.
    is_key_down: bool,
    _typed: Subscription,
}

impl Draft {
    pub fn is_focused(&self, window: &Window, cx: &Context<Workbench>) -> bool {
        self.input.read(cx).focus_handle(cx).is_focused(window)
    }

    fn has(&self, file: &File) -> bool {
        let chosen = self.chosen.as_ref();
        file.not_for_commit().is_none() && chosen.is_some_and(|all| all.contains(&file.path))
    }

    /// At first all files are in. One that comes later, such as a report of a hook or a file with
    /// a password, stays out until the user takes it in.
    pub fn read_again(&mut self, status: &Status) {
        let files = &status.files;
        // One that is gone keeps its mark, as an agent can put its work aside for a moment.
        // With another commit, its files are done.
        let is_done = self.commit != status.commit;
        self.commit.clone_from(&status.commit);
        if let Some(chosen) = &mut self.chosen {
            if is_done {
                let there: BTreeSet<_> = files.iter().map(|file| file.path.as_str()).collect();
                chosen.retain(|path| there.contains(path.as_str()));
            }
        } else {
            self.chosen = Some(paths_for_commit(files));
        }
    }
}

fn paths_for_commit(files: &[File]) -> BTreeSet<String> {
    let files = files.iter().filter(|file| file.not_for_commit().is_none());
    files.map(|file| file.path.clone()).collect()
}

impl Workbench {
    pub(super) fn is_committing(&self) -> bool {
        self.commits.running.is_some()
    }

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
            chosen: None,
            commit: None,
            is_key_down: false,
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
        let file = changes.files().get(place);
        let Some(file) = file.filter(|file| file.not_for_commit().is_none()) else {
            return;
        };
        let path = file.path.clone();
        let chosen = changes.draft.chosen.get_or_insert_default();
        if !chosen.remove(&path) {
            chosen.insert(path);
        }
        cx.notify();
    }

    pub(super) fn toggle_all_files(&mut self, cx: &mut Context<Self>) {
        let Some(changes) = &mut self.changes else {
            return;
        };
        let all = paths_for_commit(changes.files());
        let chosen = changes.draft.chosen.as_ref();
        let has_all = !all.is_empty() && chosen.is_some_and(|chosen| all.is_subset(chosen));
        changes.draft.chosen = Some(if has_all { BTreeSet::new() } else { all });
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
        if self.commits.running.is_some() || message.is_empty() || places.is_empty() {
            return;
        }
        let folder = changes.folder.clone();
        let paths = places
            .iter()
            .filter_map(|place| files.status.files.get(*place));
        let paths: BTreeSet<_> = paths.map(|file| file.path.clone()).collect();
        self.commits.running = Some(COMMITTING);
        self.commits.last = None;
        cx.notify();
        // It goes on when the panel is closed.
        let commit = cx.background_executor().spawn(async move {
            let chosen = places
                .iter()
                .filter_map(|place| files.status.files.get(*place));
            let chosen: Vec<_> = chosen.collect();
            let result = files.repository.commit(&chosen, &message);
            (message, result)
        });
        cx.spawn_in(window, async move |this, cx| {
            let (message, result) = commit.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.after_commit(folder, &message, &paths, result, window, cx);
            });
        })
        .detach();
    }

    fn after_commit(
        &mut self,
        folder: PathBuf,
        message: &str,
        paths: &BTreeSet<String>,
        result: Result<(), GitError>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.commits.running = None;
        let is_there = matches!(result, Ok(()) | Err(GitError::IndexIsOld { .. }));
        let text = match &result {
            Ok(()) if paths.len() == 1 => "Committed 1 file.".to_owned(),
            Ok(()) => format!("Committed {} files.", paths.len()),
            Err(error) => shown_text(&error.to_string()),
        };
        // The user can have typed the next message meanwhile.
        let is_old = |text: &str| is_there && text.trim() == message;
        if (self.commits.messages.get(&folder)).is_some_and(|text| is_old(text)) {
            self.commits.messages.remove(&folder);
        }
        if let Some(changes) = &mut self.changes
            && changes.folder == folder
        {
            // Their next changes are new ones.
            if is_there && let Some(chosen) = &mut changes.draft.chosen {
                chosen.retain(|path| !paths.contains(path));
            }
            if is_old(&changes.draft.input.read(cx).value()) {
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

    pub(super) fn push_commits(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(changes) = &self.changes else {
            return;
        };
        let Some(files) = changes.found_files().cloned() else {
            return;
        };
        if self.commits.running.is_some() || to_push(&files.status).is_none() {
            return;
        }
        let folder = changes.folder.clone();
        self.commits.running = Some(PUSHING);
        self.commits.last = None;
        cx.notify();
        let push = cx
            .background_executor()
            .spawn(async move { files.repository.push(&files.status) });
        cx.spawn_in(window, async move |this, cx| {
            let result = push.await;
            let _ = this.update(cx, |this, cx| {
                this.commits.running = None;
                if (this.changes.as_ref()).is_some_and(|changes| changes.folder == folder) {
                    this.look_for_changes(cx);
                }
                this.commits.last = Some(Outcome {
                    folder,
                    is_error: result.is_err(),
                    text: match result {
                        Ok(place) => format!("Pushed to {}.", shown_line(&place)).into(),
                        Err(error) => shown_text(&error.to_string()).into(),
                    },
                });
                cx.notify();
            });
        })
        .detach();
    }

    /// Whether the key of this action was up before.
    pub(super) fn is_new_press(&mut self) -> bool {
        let draft = self.changes.as_mut().map(|changes| &mut changes.draft);
        draft.is_some_and(|draft| !std::mem::replace(&mut draft.is_key_down, true))
    }

    pub(super) fn key_is_up(&mut self) {
        if let Some(changes) = &mut self.changes {
            changes.draft.is_key_down = false;
        }
    }

    /// For a screen reader.
    pub(super) fn tell_box(changes: &Changes, file: &File) -> &'static str {
        if file.not_for_commit().is_some() {
            ", cannot be in the commit"
        } else if changes.draft.has(file) {
            ", in the commit"
        } else {
            ", not in the commit"
        }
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
        let id = SharedString::from(format!("box {place} {}", file.path));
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
        window: &Window,
        colors: Colors,
        cx: &mut Context<Self>,
    ) -> Div {
        let last = self.commits.last.as_ref();
        let last = last.filter(|last| last.folder == changes.folder);
        let files = changes.files();
        let count = files.iter().filter(|file| changes.draft.has(file)).count();
        let most = files
            .iter()
            .filter(|file| file.not_for_commit().is_none())
            .count();
        let running = self.commits.running;
        let has_message = !changes.draft.input.read(cx).value().trim().is_empty();
        let is_ready = running.is_none() && has_message && count > 0;
        let text = if running == Some(COMMITTING) {
            COMMITTING.to_owned()
        } else if count == most {
            "Commit all".to_owned()
        } else {
            format!("Commit {count}")
        };
        let all = match count {
            0 => Some(false),
            count if count == most => Some(true),
            _ => None,
        };
        let message = div()
            .flex()
            .flex_1()
            .min_w_0()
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
                pill("commit", text, is_ready, colors)
                    .on_click(cx.listener(|this, _, window, cx| this.commit_files(window, cx))),
            );
        let push = changes
            .found_files()
            .and_then(|files| to_push(&files.status));
        let push = push.map(|count| {
            let text = match (running, count) {
                (Some(PUSHING), _) => PUSHING.to_owned(),
                (_, Some(count)) => format!("Push {count}"),
                (_, None) => "Push".to_owned(),
            };
            pill("push", text, running.is_none(), colors)
                .tooltip(|window, cx| Tooltip::new("Send the commits (P)").build(window, cx))
                .on_click(cx.listener(|this, _, window, cx| this.push_commits(window, cx)))
        });
        div()
            .key_context(CONTEXT)
            .on_action(cx.listener(|this, _: &CommitFiles, window, cx| {
                if this.is_new_press() {
                    this.commit_files(window, cx);
                }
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
            // While it has the focus it must stay, or the keys would go nowhere.
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(10.0))
                    .when(
                        !files.is_empty() || changes.draft.is_focused(window, cx),
                        |row| row.child(message),
                    )
                    .children(push),
            )
    }
}

/// Whether there are commits to push, and how many, if that is known.
fn to_push(status: &Status) -> Option<Option<u32>> {
    if status.branch.is_none() || status.commit.is_none() {
        return None;
    }
    let upstream = status.upstream.as_ref();
    match upstream.and_then(|upstream| upstream.ahead_behind) {
        Some((0, _)) => None,
        Some((ahead, _)) => Some(Some(ahead)),
        // The branch is not over there, or not any more.
        None => Some(None),
    }
}

fn pill(id: &'static str, text: String, is_ready: bool, colors: Colors) -> Stateful<Div> {
    div()
        .id(id)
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
