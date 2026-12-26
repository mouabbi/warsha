//! Terminal themes and the interface colours computed from them (SPEC.md, section 5.3).
//!
//! Ported from Govi's `GoviAppearance.swift`, MIT License; see NOTICE.

mod chrome;
mod presets;

pub use chrome::{ChromeMode, ChromePalette, contrast, readable};
pub use presets::PRESETS;

/// An opaque colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Rgb(u32);

impl Rgb {
    pub const BLACK: Rgb = Rgb(0x000000);
    pub const WHITE: Rgb = Rgb(0xffffff);

    /// From `0xRRGGBB`. A higher byte, such as an alpha value, is dropped.
    pub const fn new(value: u32) -> Self {
        Self(value & 0xffffff)
    }

    /// As `0xRRGGBB`.
    pub const fn value(self) -> u32 {
        self.0
    }

    fn channels(self) -> [u8; 3] {
        let [_, r, g, b] = self.0.to_be_bytes();
        [r, g, b]
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Theme {
    pub id: &'static str,
    pub name: &'static str,
    pub dark: bool,
    pub background: Rgb,
    pub canvas: Rgb,
    pub sidebar: Rgb,
    pub foreground: Rgb,
    pub muted: Rgb,
    pub border: Rgb,
    pub accent: Rgb,
    /// The 16 ANSI colours.
    pub palette: [Rgb; 16],
}
