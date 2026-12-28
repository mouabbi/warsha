//! All themes: the presets, then the collection of https://github.com/mbadolato/iTerm2-Color-Schemes.

use std::sync::LazyLock;

use super::{ChromeMode, ChromePalette, PRESETS, Rgb, Theme};
use crate::commands::search;

/// Written by `scripts/themes.py`.
static COLLECTION: &str = include_str!("collection.txt");

/// Read the first time that somebody looks for more than a preset.
static ALL: LazyLock<Vec<Theme>> = LazyLock::new(|| {
    let more = COLLECTION.lines().filter_map(read);
    PRESETS.iter().cloned().chain(more).collect()
});

/// The presets come first, then the others by name.
pub fn all() -> &'static [Theme] {
    &ALL
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    All,
    Light,
    Dark,
}

/// The themes of this kind whose names fit the typed text, the best first.
pub fn find(typed: &str, kind: Kind) -> Vec<&'static Theme> {
    let fits = |theme: &&Theme| match kind {
        Kind::All => true,
        Kind::Light => !theme.dark,
        Kind::Dark => theme.dark,
    };
    let themes: Vec<&Theme> = all().iter().filter(fits).collect();
    let names: Vec<_> = themes.iter().map(|theme| theme.name).collect();
    let places = search(typed, &names).into_iter();
    places.map(|place| themes[place]).collect()
}

/// A name, a tab, and 18 colours: background, foreground and the 16 of ANSI.
fn read(line: &'static str) -> Option<Theme> {
    let (name, hex) = line.split_once('\t')?;
    let mut colors = [Rgb::BLACK; 18];
    for (at, color) in colors.iter_mut().enumerate() {
        let digits = hex.get(6 * at..6 * at + 6)?;
        *color = Rgb::new(u32::from_str_radix(digits, 16).ok()?);
    }
    let [background, foreground, palette @ ..] = colors;
    let chrome = ChromePalette::new(background, foreground, ChromeMode::Follow, false);
    Some(Theme {
        id: name,
        name,
        dark: chrome.dark,
        background,
        canvas: chrome.canvas,
        sidebar: chrome.surface,
        foreground,
        muted: chrome.secondary,
        border: chrome.separator,
        accent: palette[4],
        palette,
    })
}
