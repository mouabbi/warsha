use proptest::prelude::*;
use warsha_core::layout::Rect;
use warsha_core::place::{Place, Screen};

const SMALLEST: (f64, f64) = (480.0, 320.0);

fn rect(left: f64, top: f64, width: f64, height: f64) -> Rect {
    Rect {
        left,
        top,
        right: left + width,
        bottom: top + height,
    }
}

/// With a taskbar of 40 at the bottom.
fn screen(name: &str, left: f64, width: f64, height: f64) -> Screen {
    Screen {
        name: Some(name.into()),
        all: rect(left, 0.0, width, height),
        free: rect(left, 0.0, width, height - 40.0),
    }
}

fn screens() -> [Screen; 2] {
    [
        screen("laptop", 0.0, 1280.0, 720.0),
        screen("desk", -1920.0, 1920.0, 1080.0),
    ]
}

#[test]
fn the_window_opens_where_it_was() {
    let screens = screens();
    let window = rect(-1800.0, 50.0, 1000.0, 700.0);
    let place = Place::new(window, &screens[1], true);
    assert_eq!((place.left, place.top), (120.0, 50.0));
    assert_eq!(place.on(&screens, SMALLEST), Some((1, window)));
    // The screen stands on the other side now.
    let moved = [screens[0].clone(), screen("desk", 1280.0, 1920.0, 1080.0)];
    let expected = rect(1400.0, 50.0, 1000.0, 700.0);
    assert_eq!(place.on(&moved, SMALLEST), Some((1, expected)));
}

#[test]
fn without_its_screen_it_opens_in_the_middle_of_the_first() {
    let screens = screens();
    let place = Place::new(rect(-300.0, 900.0, 1000.0, 400.0), &screens[1], false);
    let expected = rect(140.0, 140.0, 1000.0, 400.0);
    assert_eq!(place.on(&screens[..1], SMALLEST), Some((0, expected)));
    assert_eq!(place.on(&[], SMALLEST), None);
}

#[test]
fn a_place_that_makes_no_sense_is_not_used() {
    let none = Place::default();
    let endless = Place {
        width: f32::INFINITY,
        height: 500.0,
        ..Place::default()
    };
    assert_eq!(none.on(&screens(), SMALLEST), None);
    assert_eq!(endless.on(&screens(), SMALLEST), None);
}

proptest! {
    #[test]
    fn all_of_the_window_can_be_seen(
        left in -1e6f32..1e6, top in -1e6f32..1e6, width in 0.1f32..1e6, height in 0.1f32..1e6,
        name in prop::sample::select(vec!["laptop", "desk", "gone"]),
    ) {
        let place = Place { screen: Some(name.into()), left, top, width, height, maximized: false };
        let screens = screens();
        let (at, window) = place.on(&screens, SMALLEST).expect("a place");
        let free = screens[at].free;
        prop_assert!(window.left >= free.left && window.top >= free.top);
        prop_assert!(window.right <= free.right + 0.01 && window.bottom <= free.bottom + 0.01);
        prop_assert!(window.width() >= 479.9 && window.height() >= 319.9);
    }
}
