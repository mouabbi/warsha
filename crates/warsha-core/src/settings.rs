//! What the user can choose. Each later feature adds its own values here.

use std::ops::RangeInclusive;

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};

use crate::document::Document;
use crate::theme::{ChromeMode, DEFAULT_THEME};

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
    #[serde(deserialize_with = "font_size")]
    pub font_size: u8,
    /// Draws text a little bolder.
    pub thicker_text: bool,
    pub ligatures: bool,
    /// Room added to each line, in percent of its height.
    #[serde(deserialize_with = "line_height")]
    pub line_height: u8,
    /// Room around the text, in logical pixels.
    #[serde(deserialize_with = "padding")]
    pub padding: u8,
    pub cursor: CursorShape,
    pub cursor_blinks: bool,
    #[serde(flatten)]
    other: Map<String, Value>,
}

/// Whether a font can be one for a terminal, by its name. Its letters still have to be measured.
pub fn may_be_monospace(font: &str) -> bool {
    const WORDS: [&str; 11] = [
        "mono",
        "code",
        "consol",
        "courier",
        "nerd",
        "hack",
        "iosevka",
        "terminal",
        "typewriter",
        "fixed",
        "term",
    ];
    let font = font.to_lowercase();
    if font.starts_with("symbols") {
        // It has only pictures.
        return false;
    }
    // The short names of Nerd Fonts, such as "CaskaydiaCove NF".
    WORDS.iter().any(|word| font.contains(word))
        || [" nf", " nfm"].iter().any(|end| font.ends_with(end))
}

/// The font before or after this one in the list, around its ends. One that is not in the list has
/// the first one after it.
pub fn step_font(fonts: &[String], now: &str, by: isize) -> Option<String> {
    let place = fonts.iter().position(|font| font.eq_ignore_ascii_case(now));
    let next = match place {
        Some(place) => (place as isize + by).rem_euclid(fonts.len() as isize) as usize,
        None => 0,
    };
    fonts.get(next).cloned()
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
            theme: DEFAULT_THEME.into(),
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
            // SPEC.md, section 5.1.
            padding: 14,
            cursor: CursorShape::Bar,
            cursor_blinks: false,
            other: Map::new(),
        }
    }
}

impl Document for Settings {
    const VERSION: u32 = 1;
}

/// Reads a number that a person may have written, and takes the nearest allowed one. A mistake
/// in one number must not cost all other settings.
fn within<'de, D: Deserializer<'de>>(
    deserializer: D,
    allowed: RangeInclusive<u8>,
) -> Result<u8, D::Error> {
    let number = f64::deserialize(deserializer)?;
    // The range is within a byte, so nothing is cut off.
    Ok(number
        .round()
        .clamp((*allowed.start()).into(), (*allowed.end()).into()) as u8)
}

fn font_size<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u8, D::Error> {
    within(deserializer, FONT_SIZES)
}

fn padding<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u8, D::Error> {
    within(deserializer, PADDINGS)
}

fn line_height<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u8, D::Error> {
    within(deserializer, LINE_HEIGHTS)
}
