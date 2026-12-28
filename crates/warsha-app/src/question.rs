//! Questions in the style of the app, in place of the white dialogs of Windows.

use gpui_kit::prelude::*;
use gpui_kit::{
    App, BoxShadow, Context, EventEmitter, FocusHandle, Focusable, FontWeight, KeyDownEvent,
    KeyUpEvent, PromptButton, PromptResponse, Role, SharedString, Window, black, div, px,
};

use crate::ui::{Colors, FONT, icon};

struct Question {
    title: SharedString,
    detail: Option<SharedString>,
    /// The first one does it. The last one leaves everything as it is.
    answers: Vec<SharedString>,
    chosen: usize,
    /// Went down here. A key that was down before the question answers nothing, and one that
    /// answers is up again when the terminal has the focus.
    pressed: Option<String>,
    focus: FocusHandle,
}

/// All questions of the app look like this from now on.
pub fn init(cx: &mut App) {
    cx.set_prompt_builder(|_, title, detail, answers, handle, window, cx| {
        let question = cx.new(|cx| Question {
            title: title.to_owned().into(),
            detail: detail.map(|detail| detail.to_owned().into()),
            answers: answers.iter().map(PromptButton::label).cloned().collect(),
            chosen: 0,
            pressed: None,
            focus: cx.focus_handle(),
        });
        handle.with_view(question, window, cx)
    });
}

impl Question {
    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        // Alt+F4 and Alt+Space are for Windows.
        if event.keystroke.modifiers.alt && matches!(key, "f4" | "space") {
            return;
        }
        cx.stop_propagation();
        if matches!(key, "tab" | "left" | "right") {
            self.chosen = (self.chosen + 1) % self.answers.len().max(1);
            cx.notify();
        } else if !event.is_held {
            self.pressed = Some(key.to_owned());
        }
    }

    fn key_up(&mut self, event: &KeyUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        if self.pressed.take().as_deref() != Some(key) {
            return;
        }
        match key {
            "enter" | "space" => cx.emit(PromptResponse(self.chosen)),
            "escape" => cx.emit(PromptResponse(self.answers.len().saturating_sub(1))),
            _ => {}
        }
    }
}

impl EventEmitter<PromptResponse> for Question {}

impl Focusable for Question {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Question {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = Colors::get(cx);
        let mut label = self.title.to_string();
        for text in self.detail.iter().chain(self.answers.get(self.chosen)) {
            label = format!("{label} {text}");
        }
        let answers = self.answers.iter().enumerate().map(|(place, answer)| {
            let is_chosen = place == self.chosen;
            div()
                .id(place)
                .role(Role::Button)
                .aria_label(answer.clone())
                .flex()
                .items_center()
                .justify_center()
                .h(px(32.0))
                .min_w(px(88.0))
                .px(px(14.0))
                .rounded(px(9.0))
                .border_1()
                .border_color(colors.text.opacity(0.10))
                .bg(colors.text.opacity(0.07))
                .when(is_chosen, |answer| {
                    answer
                        .font_weight(FontWeight::SEMIBOLD)
                        .border_color(colors.accent)
                        .bg(colors.accent.opacity(0.26))
                })
                .hover(|style| style.bg(colors.text.opacity(0.14)))
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(PromptResponse(place))))
                .child(answer.clone())
        });
        // The one that does it is at the right, as on a Mac.
        let answers: Vec<_> = answers.collect();
        let answers = answers.into_iter().rev();
        div()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_down))
            .on_key_up(cx.listener(Self::key_up))
            // Nothing behind it takes a click.
            .occlude()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(black().opacity(0.35))
            .font_family(FONT)
            .text_size(px(13.0))
            .text_color(colors.text)
            .child(
                div()
                    .id("question")
                    .role(Role::Dialog)
                    .aria_label(label)
                    .w(px(400.0))
                    .max_w_full()
                    .flex()
                    .flex_col()
                    .gap(px(18.0))
                    .p(px(20.0))
                    .rounded(px(16.0))
                    .border_1()
                    .border_color(colors.text.opacity(0.16))
                    .bg(colors.surface)
                    .shadow(vec![
                        BoxShadow::new(px(0.0), px(12.0), black().opacity(0.28))
                            .blur_radius(px(24.0)),
                    ])
                    .child(
                        div()
                            .flex()
                            .gap(px(14.0))
                            .child(icon("triangle-alert", 24.0, colors.waits))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap(px(6.0))
                                    .child(
                                        div()
                                            .text_size(px(14.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(self.title.clone()),
                                    )
                                    .children(self.detail.clone().map(|detail| {
                                        div().text_color(colors.muted).child(detail)
                                    })),
                            ),
                    )
                    .child(div().flex().justify_end().gap(px(8.0)).children(answers)),
            )
    }
}
