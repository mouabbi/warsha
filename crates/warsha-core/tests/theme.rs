//! Interface colours against the results of Govi's own code, and against the contrast rule.

use proptest::prelude::*;
use warsha_core::theme::{ChromeMode, ChromePalette, PRESETS, Rgb, contrast, readable};

const MODES: [ChromeMode; 3] = [ChromeMode::Follow, ChromeMode::Light, ChromeMode::Dark];

#[test]
fn colours_equal_the_recorded_results_of_govi() {
    let recorded = include_str!("data/chrome.csv");
    let mut lines = 0;
    for line in recorded.lines().skip(1) {
        let fields: Vec<&str> = line.split(',').collect();
        let color = |i: usize| Rgb(u32::from_str_radix(fields[i], 16).unwrap());
        let mode = match fields[2] {
            "follow" => ChromeMode::Follow,
            "light" => ChromeMode::Light,
            "dark" => ChromeMode::Dark,
            other => panic!("{other}"),
        };
        let expected = ChromePalette {
            dark: fields[4] == "true",
            canvas: color(5),
            surface: color(6),
            foreground: color(7),
            secondary: color(8),
            separator: color(9),
            hover: color(10),
            selection: color(11),
        };
        let ours = ChromePalette::new(color(0), color(1), mode, fields[3] == "true");
        assert_eq!(ours, expected, "{line}");
        lines += 1;
    }
    assert_eq!(lines, 45 * 3 * 2);
}

fn check_contrast(background: Rgb, text: Rgb) {
    for mode in MODES {
        for (high_contrast, minimum) in [(false, 4.5), (true, 7.0)] {
            let p = ChromePalette::new(background, text, mode, high_contrast);
            for on in [p.canvas, p.surface, p.hover, p.selection] {
                for text in [p.foreground, p.secondary] {
                    assert!(
                        contrast(text, on) >= minimum,
                        "{background:x?} {text:x?} {mode:?} {high_contrast}: {p:x?}"
                    );
                }
            }
            match mode {
                ChromeMode::Follow => {}
                ChromeMode::Light => assert!(!p.dark),
                ChromeMode::Dark => assert!(p.dark),
            }
        }
    }
}

#[test]
fn presets_are_the_nine_of_govi_and_readable() {
    let ids: Vec<_> = PRESETS.iter().map(|t| t.id).collect();
    assert_eq!(
        ids,
        [
            "paper", "graphite", "midnight", "phosphor", "nord", "tokyo", "ember", "snow", "linen"
        ]
    );
    for theme in &PRESETS {
        let p = ChromePalette::new(
            theme.background,
            theme.foreground,
            ChromeMode::Follow,
            false,
        );
        assert_eq!(p.dark, theme.dark, "{}", theme.id);
        check_contrast(theme.background, theme.foreground);
    }
}

#[test]
fn an_accent_too_close_to_the_text_gives_way_to_blue() {
    let accent = |id: &str| PRESETS.iter().find(|t| t.id == id).unwrap().chrome_accent();
    assert_eq!(accent("paper"), Rgb(0x416db0));
    assert_eq!(accent("graphite"), Rgb(0x9fb9e3));
    assert_eq!(accent("midnight"), Rgb(0x8caff0));
    assert_eq!(accent("snow"), Rgb(0x466cc6));
}

#[test]
fn contrast_matches_known_values() {
    assert!((contrast(Rgb::BLACK, Rgb::WHITE) - 21.0).abs() < 1e-9);
    assert!((contrast(Rgb::WHITE, Rgb::WHITE) - 1.0).abs() < 1e-9);
    // #767676 is the lightest grey that passes 4.5:1 on white.
    assert!(contrast(Rgb(0x767676), Rgb::WHITE) >= 4.5);
    assert!(contrast(Rgb(0x777777), Rgb::WHITE) < 4.5);
    // A colour that is readable already is not changed.
    assert_eq!(readable(Rgb(0x123456), &[Rgb::WHITE], 4.5), Rgb(0x123456));
}

proptest! {
    #[test]
    fn any_theme_gets_readable_text(background in 0..=0xffffffu32, text in 0..=0xffffffu32) {
        check_contrast(Rgb(background), Rgb(text));
    }
}
