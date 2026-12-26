//! What the user can choose. Each later feature adds its own values here.

use std::ops::RangeInclusive;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::document::Document;
use crate::theme::ChromeMode;

pub const FONT_SIZES: RangeInclusive<u8> = 10..=28;
pub const PADDINGS: RangeInclusive<u8> = 0..=32;
pub const LINE_HEIGHTS: RangeInclusive<u8> = 0..=40;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub appearance: Appearance,
    pub terminal: Terminal,
    /// Values this version does not know. They are written back unchanged.
    #[serde(flatten)]
    other: Map<String, Value>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Appearance {
    /// The id of a theme. It may name a theme that no longer exists.
    pub theme: String,
    /// Whether the interface follows the theme or is always light or dark.
    pub interface: ChromeMode,
    #[serde(flatten)]
    other: Map<String, Value>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Terminal {
    /// The font family. It may name a font that is not installed.
    pub font: String,
    pub font_size: u8,
    /// Draws text a little bolder.
    pub thicker_text: bool,
    pub ligatures: bool,
    /// Room added to each line, in percent of its height.
    pub line_height: u8,
    /// Room around the text, in logical pixels.
    pub padding: u8,
    pub cursor: CursorShape,
    pub cursor_blinks: bool,
    #[serde(flatten)]
    other: Map<String, Value>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CursorShape {
    #[default]
    Bar,
    Block,
    Underline,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            theme: "paper".into(),
            interface: ChromeMode::Follow,
            other: Map::new(),
        }
    }
}

impl Default for Terminal {
    fn default() -> Self {
        Self {
            font: "JetBrains Mono".into(),
            font_size: 14,
            thicker_text: false,
            ligatures: false,
            line_height: 8,
            padding: 8,
            cursor: CursorShape::Bar,
            cursor_blinks: false,
            other: Map::new(),
        }
    }
}

impl Document for Settings {
    const VERSION: u32 = 1;

    fn tidy(&mut self) {
        let keep = |value: &mut u8, range: RangeInclusive<u8>| {
            *value = (*value).clamp(*range.start(), *range.end());
        };
        keep(&mut self.terminal.font_size, FONT_SIZES);
        keep(&mut self.terminal.padding, PADDINGS);
        keep(&mut self.terminal.line_height, LINE_HEIGHTS);
    }
}
