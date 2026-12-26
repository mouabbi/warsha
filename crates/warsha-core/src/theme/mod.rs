//! Terminal themes and the interface colours computed from them (SPEC.md, section 5.3).
//!
//! Ported from Govi's `GoviAppearance.swift`, MIT License; see NOTICE.

mod chrome;
mod presets;

pub use chrome::{ChromeMode, ChromePalette, contrast, readable};
pub use presets::PRESETS;

/// A colour written as `0xRRGGBB`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Rgb(pub u32);

impl Rgb {
    pub const BLACK: Rgb = Rgb(0x000000);
    pub const WHITE: Rgb = Rgb(0xffffff);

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

impl Theme {
    /// The accent of the interface. An accent too close to the text colour would not stand out,
    /// so such themes (Paper and Graphite among them) give their blue.
    pub fn chrome_accent(&self) -> Rgb {
        if contrast(self.accent, self.foreground) < 1.5 {
            self.palette[4]
        } else {
            self.accent
        }
    }
}
