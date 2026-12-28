//! Opens the window.

use std::collections::HashMap;

use gpui_kit::{App, AppContext, Bounds, TitlebarOptions, WindowBounds, WindowOptions, px, size};
use warsha_core::APP_NAME;
use warsha_core::theme;
use warsha_session::program::Program;
use warsha_session::shells;

use crate::workbench::Workbench;
use crate::{config, open, question, ui};

pub fn run() {
    let arguments: Vec<_> = std::env::args().skip(1).collect();
    let first = (!arguments.is_empty()).then(|| program(arguments));
    gpui_kit::application()
        .with_assets(ui::Assets)
        .run(move |cx: &mut App| {
            gpui_kit::init(cx);
            crate::workbench::messages::init(cx);
            config::init(cx);
            open::init(first.is_none(), cx);
            ui::init(cx);
            question::init(cx);
            crate::terminal::init(cx);
            crate::workbench::init(cx);
            let (bounds, display) = match open::place(cx) {
                Some((bounds, display)) => (bounds, Some(display)),
                None => (first_bounds(cx), None),
            };
            let options = WindowOptions {
                titlebar: Some(TitlebarOptions {
                    title: Some(APP_NAME.into()),
                    // The window draws its own top bar.
                    appears_transparent: true,
                    ..Default::default()
                }),
                window_bounds: Some(bounds),
                display_id: display,
                window_min_size: Some(size(px(open::SMALLEST.0), px(open::SMALLEST.1))),
                ..Default::default()
            };
            let window = gpui_kit::open_window(options, cx, move |window, cx| {
                cx.new(|cx| Workbench::new(first, program(Vec::new()), window, cx))
            });
            cx.spawn(async move |_| {
                // Without a window nothing would ever end the program.
                if let Err(error) = window.await {
                    eprintln!("{APP_NAME} could not open its window: {error}");
                    std::process::exit(1);
                }
            })
            .detach();
            cx.activate(true);
            // Reading the collection takes some milliseconds, too long for the click that needs it.
            cx.background_executor()
                .spawn(async {
                    theme::all();
                })
                .detach();
        });
}

/// In the middle of the main screen, with room for 140 columns and 38 rows if they fit.
fn first_bounds(cx: &App) -> WindowBounds {
    let mut room = size(px(1410.0), px(880.0));
    if let Some(display) = cx.primary_display() {
        let screen = display.visible_bounds().size;
        room.width = room.width.min(screen.width * 0.94);
        room.height = room.height.min(screen.height * 0.94);
    }
    WindowBounds::Windowed(Bounds::centered(None, room, cx))
}

/// What to run: the arguments of this program, or PowerShell in the user's folder.
fn program(mut arguments: Vec<String>) -> Program {
    let mut environment = HashMap::new();
    environment.insert("COLORTERM".into(), "truecolor".into());
    environment.insert("TERM_PROGRAM".into(), APP_NAME.into());
    let (program, folder) = if arguments.is_empty() {
        arguments = shells::powershell();
        let home = std::env::var_os("USERPROFILE").map(Into::into);
        ("powershell.exe".into(), home)
    } else {
        (arguments.remove(0), None)
    };
    Program {
        program,
        arguments,
        folder,
        environment,
    }
}
