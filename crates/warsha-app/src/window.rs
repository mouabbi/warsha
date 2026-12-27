//! The window: for now one terminal and nothing else.

use std::collections::HashMap;

use gpui_kit::{App, AppContext, TitlebarOptions, WindowOptions};
use warsha_core::APP_NAME;
use warsha_session::local::Program;

use crate::terminal::Terminal;

pub fn run() {
    let program = program(std::env::args().skip(1).collect());
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx: &mut App| {
            gpui_kit::init(cx);
            crate::terminal::init(cx);
            let options = WindowOptions {
                titlebar: Some(TitlebarOptions {
                    title: Some(APP_NAME.into()),
                    ..Default::default()
                }),
                ..Default::default()
            };
            let window = gpui_kit::open_window(options, cx, move |window, cx| {
                cx.new(|cx| Terminal::new(program, window, cx))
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
        });
}

/// What to run: the arguments of this program, or PowerShell in the user's folder.
fn program(mut arguments: Vec<String>) -> Program {
    let mut environment = HashMap::new();
    environment.insert("COLORTERM".into(), "truecolor".into());
    environment.insert("TERM_PROGRAM".into(), APP_NAME.into());
    let (program, folder) = if arguments.is_empty() {
        arguments.push("-NoLogo".into());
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
