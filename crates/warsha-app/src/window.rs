//! An empty window, enough to measure the size of the program with GPUI inside.

use gpui_kit::{
    App, AppContext, Context, IntoElement, Render, Styled, TitlebarOptions, Window, WindowOptions,
    div, white,
};
use warsha_core::APP_NAME;

struct EmptyWindow;

impl Render for EmptyWindow {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().bg(white())
    }
}

pub fn run() {
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(|cx: &mut App| {
            gpui_kit::init(cx);
            let options = WindowOptions {
                titlebar: Some(TitlebarOptions {
                    title: Some(APP_NAME.into()),
                    ..Default::default()
                }),
                ..Default::default()
            };
            let window = gpui_kit::open_window(options, cx, |_, cx| cx.new(|_| EmptyWindow));
            cx.spawn(async move |_| {
                // Without a window nothing would ever end the program.
                if let Err(error) = window.await {
                    eprintln!("{APP_NAME} could not open its window: {error}");
                    std::process::exit(1);
                }
            })
            .detach();
            cx.activate(true);
        });
}
