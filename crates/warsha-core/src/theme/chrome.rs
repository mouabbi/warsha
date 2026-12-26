//! `GoviChromePalette`, kept step by step so that the results are equal.

use serde::{Deserialize, Serialize};

use super::{Rgb, Theme};

/// How light the interface is, whatever the terminal theme.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChromeMode {
    /// As light or dark as the terminal theme.
    #[default]
    Follow,
    Light,
    Dark,
}

/// Colours of the interface. They never change the terminal's own colours.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChromePalette {
    pub dark: bool,
    pub canvas: Rgb,
    pub surface: Rgb,
    pub foreground: Rgb,
    pub secondary: Rgb,
    pub separator: Rgb,
    pub hover: Rgb,
    pub selection: Rgb,
}

impl ChromePalette {
    /// Text gets a contrast of at least 4.5:1, or 7:1 with `high_contrast`.
    pub fn new(background: Rgb, text: Rgb, mode: ChromeMode, high_contrast: bool) -> Self {
        let minimum = if high_contrast { 7.0 } else { 4.5 };
        // Light and dark keep a trace of the theme's own colour.
        let mut base = match mode {
            ChromeMode::Follow => background,
            ChromeMode::Light => blend(background, Rgb::WHITE, 0.93),
            ChromeMode::Dark => blend(background, Rgb::BLACK, 0.88),
        };
        let dark = luminance(base) < 0.179;
        let (pole, text_pole) = if dark {
            (Rgb::BLACK, Rgb::WHITE)
        } else {
            (Rgb::WHITE, Rgb::BLACK)
        };
        let panel = |base| blend(base, text_pole, if dark { 0.065 } else { 0.035 });
        // A background of middle brightness may allow no readable text. Move it towards its own
        // side until text can be read even on a selected row.
        for _ in 0..100 {
            if contrast(text_pole, blend(panel(base), text_pole, 0.065)) >= minimum {
                break;
            }
            base = blend(base, pole, 0.025);
        }
        let canvas = blend(base, pole, 0.035);
        let surface = panel(base);
        let hover = blend(surface, text_pole, 0.035);
        let selection = blend(surface, text_pole, 0.065);
        let backgrounds = [canvas, surface, hover, selection];
        let foreground = readable(text, &backgrounds, minimum);
        let secondary = readable(blend(text, surface, 0.40), &backgrounds, minimum);
        let separator = if high_contrast {
            readable(text, &[canvas, surface], 3.0)
        } else {
            blend(surface, foreground, 0.18)
        };
        Self {
            dark,
            canvas,
            surface,
            foreground,
            secondary,
            separator,
            hover,
            selection,
        }
    }

    /// The accent of the interface for `theme`, with a contrast of at least 3:1.
    pub fn accent(&self, theme: &Theme) -> Rgb {
        // An accent too close to the text colour would not stand out. Paper and Graphite are such
        // themes; they give their blue.
        let unclear = contrast(theme.accent, theme.foreground) < 1.5;
        let seed = if unclear {
            theme.palette[4]
        } else {
            theme.accent
        };
        readable(seed, &[self.surface, self.canvas], 3.0)
    }
}

/// The contrast ratio of two colours, from 1 to 21, as WCAG defines it.
pub fn contrast(a: Rgb, b: Rgb) -> f64 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// `seed`, moved towards black or white only as far as needed to be readable on every background.
/// When no colour is, such as on black and white together, the result is black or white.
pub fn readable(seed: Rgb, backgrounds: &[Rgb], minimum: f64) -> Rgb {
    let score = |color| {
        backgrounds
            .iter()
            .map(|b| contrast(color, *b))
            .reduce(f64::min)
            .unwrap_or(1.0)
    };
    if score(seed) >= minimum {
        return seed;
    }
    let target = if score(Rgb::BLACK) > score(Rgb::WHITE) {
        Rgb::BLACK
    } else {
        Rgb::WHITE
    };
    (1..=100)
        .map(|step| blend(seed, target, f64::from(step) / 100.0))
        .find(|candidate| score(*candidate) >= minimum)
        .unwrap_or(target)
}

fn blend(a: Rgb, b: Rgb, amount: f64) -> Rgb {
    let (a, b) = (a.channels(), b.channels());
    Rgb((0..3).fold(0, |rgb, i| {
        let channel = f64::from(a[i]) * (1.0 - amount) + f64::from(b[i]) * amount;
        rgb << 8 | channel.round() as u32
    }))
}

fn luminance(rgb: Rgb) -> f64 {
    let [r, g, b] = rgb.channels().map(|channel| {
        let c = f64::from(channel) / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    });
    r * 0.2126 + g * 0.7152 + b * 0.0722
}
