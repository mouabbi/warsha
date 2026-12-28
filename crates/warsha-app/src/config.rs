//! The settings of the user, while the app runs and in their file (SPEC.md, section 9).

use std::path::PathBuf;

use gpui_kit::{App, Global};
use warsha_core::APP_NAME;
use warsha_core::document::load;
use warsha_core::edits::Edits;
use warsha_core::settings::{Settings, Terminal};
use warsha_core::theme::{self, Theme};

pub struct Config {
    settings: Settings,
    /// Without it, choices last until the app ends.
    edits: Option<Edits<Settings>>,
    tell: async_channel::Sender<String>,
    /// What the user has to know about the files, until they close the message.
    problem: Option<String>,
}

impl Global for Config {}

/// Reads the file at once, because the first picture needs the theme.
pub fn init(cx: &mut App) {
    let (tell, told) = async_channel::unbounded();
    let mut config = Config {
        tell: tell.clone(),
        settings: Settings::default(),
        edits: None,
        problem: None,
    };
    if let Some(folder) = folder() {
        let path = folder.join("settings.json");
        let loaded = load::<Settings>(&path);
        let name = path.display();
        config.problem = loaded.problem.map(|problem| format!("{name}: {problem}"));
        config.settings = loaded.content;
        let report = move |trouble: String| {
            // It only fails when the app has ended.
            let _ = tell.try_send(trouble);
        };
        match Edits::new(config.settings.clone(), loaded.file, report) {
            Ok(edits) => config.edits = Some(edits),
            Err(error) => config.problem = Some(format!("Settings are not saved: {error}.")),
        }
    } else {
        config.problem =
            Some("Windows gives no folder for settings, so they are not saved.".into());
    }
    cx.set_global(config);
    cx.spawn(async move |cx| {
        while let Ok(trouble) = told.recv().await {
            cx.update(|cx| {
                Config::report(&trouble, cx);
                cx.refresh_windows();
            });
        }
    })
    .detach();
    cx.on_app_quit(|cx| {
        // This waits until the last choice is written.
        drop(cx.global_mut::<Config>().edits.take());
        async {}
    })
    .detach();
}

/// The folder for the files of this app.
pub fn folder() -> Option<PathBuf> {
    let folder = std::env::var_os("APPDATA").map(PathBuf::from);
    let folder = folder.filter(|folder| folder.is_absolute())?;
    Some(folder.join(APP_NAME))
}

impl Config {
    pub fn theme(cx: &App) -> &'static Theme {
        theme::preset(&cx.global::<Self>().settings.appearance.theme)
    }

    pub fn problem(cx: &App) -> Option<String> {
        cx.global::<Self>().problem.clone()
    }

    pub fn forget_problem(cx: &mut App) {
        cx.global_mut::<Self>().problem = None;
    }

    pub fn set_theme(theme: &'static Theme, cx: &mut App) {
        cx.global_mut::<Self>()
            .change(move |settings| settings.appearance.theme = theme.id.into());
    }

    pub fn terminal(cx: &App) -> &Terminal {
        &cx.global::<Self>().settings.terminal
    }

    pub fn set_terminal(change: impl Fn(&mut Terminal) + Send + 'static, cx: &mut App) {
        cx.global_mut::<Self>()
            .change(move |settings| change(&mut settings.terminal));
    }

    /// For other threads: tells the user about trouble with a file.
    pub fn reporter(cx: &App) -> impl Fn(String) + Send + 'static {
        let tell = cx.global::<Self>().tell.clone();
        move |trouble| {
            // It only fails when the app has ended.
            let _ = tell.try_send(trouble);
        }
    }

    /// Adds to a message that is still open.
    pub fn report(trouble: &str, cx: &mut App) {
        let problem = &mut cx.global_mut::<Self>().problem;
        let problem = problem.get_or_insert_default();
        if !problem.contains(trouble) {
            if !problem.is_empty() {
                problem.push('\n');
            }
            problem.push_str(trouble);
        }
    }

    fn change(&mut self, change: impl Fn(&mut Settings) + Send + 'static) {
        change(&mut self.settings);
        if let Some(edits) = &self.edits {
            edits.change(change);
        }
    }
}
