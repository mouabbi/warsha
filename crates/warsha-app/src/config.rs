//! The settings of the user, while the app runs and in their file (SPEC.md, section 9).

use std::path::PathBuf;

use gpui_kit::{App, Global};
use warsha_core::APP_NAME;
use warsha_core::document::{DocumentFile, SaveError, load};
use warsha_core::settings::Settings;
use warsha_core::theme::{self, Theme};

pub struct Config {
    settings: Settings,
    /// Without a folder for it, choices last until the app ends.
    file: Option<DocumentFile>,
    /// What the user has to know about the file.
    problem: Option<String>,
}

impl Global for Config {}

pub fn init(cx: &mut App) {
    let folder = std::env::var_os("APPDATA").map(PathBuf::from);
    let path = folder.filter(|folder| folder.is_absolute());
    let config = match path.map(|folder| folder.join(APP_NAME).join("settings.json")) {
        Some(path) => {
            let loaded = load::<Settings>(path);
            Config {
                settings: loaded.content,
                problem: loaded.problem.map(|problem| problem.to_string()),
                file: Some(loaded.file),
            }
        }
        None => Config {
            settings: Settings::default(),
            file: None,
            problem: Some("Windows gives no folder for settings, so they are not saved.".into()),
        },
    };
    cx.set_global(config);
}

impl Config {
    pub fn theme(cx: &App) -> &'static Theme {
        theme::preset(&cx.global::<Self>().settings.appearance.theme)
    }

    pub fn problem(cx: &App) -> Option<String> {
        cx.global::<Self>().problem.clone()
    }

    pub fn set_theme(theme: &Theme, cx: &mut App) {
        let change = |settings: &mut Settings| settings.appearance.theme = theme.id.into();
        cx.global_mut::<Self>().change(change);
    }

    /// The change holds even when it cannot be saved.
    fn change(&mut self, change: impl Fn(&mut Settings)) {
        change(&mut self.settings);
        let Some(file) = &mut self.file else {
            return;
        };
        let mut result = file.save(&self.settings);
        if matches!(result, Err(SaveError::Changed)) {
            // Another window or a person changed the file. Their other values stay.
            let loaded = load::<Settings>(file.path().to_owned());
            self.settings = loaded.content;
            *file = loaded.file;
            change(&mut self.settings);
            result = file.save(&self.settings);
        }
        self.problem = result
            .err()
            .map(|error| format!("The settings are not saved: {error}."));
    }
}
