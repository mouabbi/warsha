//! Interface colours against the results of Govi's own code, and against the contrast rule.

use std::collections::BTreeSet;

use proptest::prelude::*;
use warsha_core::theme::{
    self, ChromeMode, ChromePalette, DEFAULT_THEME, Kind, PRESETS, Rgb, contrast, readable, theme,
};

const MODES: [ChromeMode; 3] = [ChromeMode::Follow, ChromeMode::Light, ChromeMode::Dark];

#[test]
fn colours_equal_the_recorded_results_of_govi() {
    let recorded = include_str!("data/chrome.csv");
    let mut lines = 0;
    for line in recorded.lines().skip(1) {
        let fields: Vec<&str> = line.split(',').collect();
        let color = |i: usize| Rgb::new(u32::from_str_radix(fields[i], 16).unwrap());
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
fn a_new_user_gets_a_dark_theme() {
    assert!(theme(DEFAULT_THEME).dark);
    assert_eq!(theme(DEFAULT_THEME).id, "graphite");
    assert_eq!(theme("paper").id, "paper");
    assert_eq!(theme("not a theme").id, DEFAULT_THEME);
}

#[test]
fn presets_equal_the_recorded_values_of_govi() {
    let hex = |color: Rgb| format!("{:06x}", color.value());
    let recorded = include_str!("data/presets.csv").lines().skip(1);
    let ours = PRESETS.iter().map(|t| {
        let colors = [
            t.background,
            t.canvas,
            t.sidebar,
            t.foreground,
            t.muted,
            t.border,
            t.accent,
        ];
        let mut fields = vec![t.id.to_owned(), t.name.to_owned(), t.dark.to_string()];
        fields.extend(colors.into_iter().chain(t.palette).map(hex));
        fields.join(",")
    });
    assert_eq!(ours.collect::<Vec<_>>(), recorded.collect::<Vec<_>>());
}

#[test]
fn accents_stand_out_in_every_mode() {
    // Follow, light and dark, from a separate calculation of Govi's rule.
    for (theme, (id, accents)) in PRESETS.iter().zip([
        ("paper", [0x416db0, 0x416db0, 0x5079b6]),
        ("graphite", [0x9fb9e3, 0x7285a3, 0x9fb9e3]),
        ("midnight", [0x8caff0, 0x6983b4, 0x8caff0]),
        ("phosphor", [0x91b6ae, 0x6e8a84, 0x91b6ae]),
        ("nord", [0x81a1c1, 0x6c87a2, 0x81a1c1]),
        ("tokyo", [0x7aa2f7, 0x6383c8, 0x7aa2f7]),
        ("ember", [0x9aafc7, 0x758597, 0x9aafc7]),
        ("snow", [0x466cc6, 0x466cc6, 0x4f73c9]),
        ("linen", [0x98724f, 0x98724f, 0x98724f]),
    ]) {
        assert_eq!(theme.id, id);
        for (mode, expected) in MODES.into_iter().zip(accents) {
            let p = ChromePalette::new(theme.background, theme.foreground, mode, false);
            assert_eq!(p.accent(theme), Rgb::new(expected), "{id} {mode:?}");
        }
    }
}

#[test]
fn a_background_just_above_the_limit_is_light() {
    let dark = |background| {
        ChromePalette::new(Rgb::new(background), Rgb::WHITE, ChromeMode::Follow, false).dark
    };
    assert!(!dark(0x767577)); // between 0.179 and 0.18
    assert!(dark(0x757575)); // below 0.179
}

#[test]
fn an_alpha_value_is_dropped() {
    assert_eq!(Rgb::new(0xff123456), Rgb::new(0x123456));
    assert_eq!(Rgb::new(0xff123456).value(), 0x123456);
}

#[test]
fn contrast_matches_known_values() {
    assert!((contrast(Rgb::BLACK, Rgb::WHITE) - 21.0).abs() < 1e-9);
    assert!((contrast(Rgb::WHITE, Rgb::WHITE) - 1.0).abs() < 1e-9);
    // #767676 is the lightest grey that passes 4.5:1 on white.
    assert!(contrast(Rgb::new(0x767676), Rgb::WHITE) >= 4.5);
    assert!(contrast(Rgb::new(0x777777), Rgb::WHITE) < 4.5);
    // A colour that is readable already is not changed.
    assert_eq!(
        readable(Rgb::new(0x123456), &[Rgb::WHITE], 4.5),
        Rgb::new(0x123456)
    );
}

proptest! {
    #[test]
    fn any_theme_gets_readable_text(background in 0..=0xffffffu32, text in 0..=0xffffffu32) {
        check_contrast(Rgb::new(background), Rgb::new(text));
    }
}

#[test]
fn every_theme_of_the_collection_can_be_read() {
    let all = theme::all();
    let lines = include_str!("../src/theme/collection.txt").lines().count();
    assert_eq!(all.len(), PRESETS.len() + lines);
    assert!(lines > 1000);
    let ids: BTreeSet<_> = all.iter().map(|theme| theme.id).collect();
    let names: BTreeSet<_> = all.iter().map(|theme| theme.name).collect();
    assert_eq!((ids.len(), names.len()), (all.len(), all.len()));
    let dracula = theme("Dracula");
    assert!(dracula.dark);
    assert_eq!(dracula.background, Rgb::new(0x282a36));
    assert_eq!(dracula.palette[1], Rgb::new(0xff5555));
    for theme in all {
        check_contrast(theme.background, theme.foreground);
    }
}

#[test]
fn themes_are_found_by_name_and_kind() {
    let names = |typed, kind| -> Vec<&str> {
        let found = theme::find(typed, kind);
        found.iter().map(|theme| theme.name).collect()
    };
    assert_eq!(names("", Kind::All).len(), theme::all().len());
    assert_eq!(names("", Kind::All)[..2], ["Paper", "Graphite"]);
    let (light, dark) = (names("", Kind::Light), names("", Kind::Dark));
    assert_eq!(light.len() + dark.len(), theme::all().len());
    assert_eq!(light[..2], ["Paper", "Snow"]);
    assert_eq!(names("NORD", Kind::All)[0], "Nord");
    let gruvbox = names("gruv light", Kind::Light);
    assert!(gruvbox.contains(&"Gruvbox Light"), "{gruvbox:?}");
    assert!(names("gruvbox light", Kind::Dark).is_empty());
}
