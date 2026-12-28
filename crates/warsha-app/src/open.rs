//! What comes back at the next start: today the place of the window (SPEC.md, section 9).

use gpui_kit::{App, Bounds, DisplayId, Global, Pixels, PlatformDisplay, Window, WindowBounds};
use gpui_kit::{point, px, size};
use warsha_core::document::load;
use warsha_core::layout::Rect;
use warsha_core::place::{Place, Screen};
use warsha_core::saver::Saver;
use warsha_core::workspace::OpenWindows;

use crate::config::{self, Config};
use crate::measure;

/// The smallest window, in logical pixels.
pub const SMALLEST: (f32, f32) = (480.0, 320.0);

#[derive(Default)]
struct Open {
    /// All that the file holds, also what this version does not use.
    content: OpenWindows,
    /// Without it, nothing is saved.
    saver: Option<Saver<OpenWindows>>,
}

impl Global for Open {}

/// Reads the file at once, because the window needs its place. Call it after `config::init`.
pub fn init(cx: &mut App) {
    let mut open = Open::default();
    // Measurements compare windows of the same size.
    let folder = config::folder().filter(|_| !measure::is_on());
    if let Some(folder) = folder {
        let path = folder.join("workspaces").join("open.json");
        let loaded = load::<OpenWindows>(&path);
        if let Some(problem) = loaded.problem {
            Config::report(&format!("{}: {problem}", path.display()), cx);
        }
        open.content = loaded.content;
        // The message above says when nothing is saved.
        if !loaded.file.is_read_only() {
            let tell = Config::reporter(cx);
            let saver = Saver::new(loaded.file, move |error| {
                tell(format!("The place of the window is not saved: {error}."));
            });
            match saver {
                Ok(saver) => open.saver = Some(saver),
                Err(error) => {
                    let trouble = format!("The place of the window is not saved: {error}.");
                    Config::report(&trouble, cx);
                }
            }
        }
    }
    cx.set_global(open);
    cx.on_app_quit(|cx| {
        // This waits until the last change is written.
        drop(cx.global_mut::<Open>().saver.take());
        async {}
    })
    .detach();
}

/// Where the window was the last time, on a screen that is still there.
pub fn place(cx: &App) -> Option<(WindowBounds, DisplayId)> {
    let window = cx.global::<Open>().content.windows.first()?;
    let place = window.place.as_ref()?;
    let mut displays = cx.displays();
    let primary = cx.primary_display().map(|display| display.id());
    // Without its own screen, the window opens on the main one.
    displays.sort_by_key(|display| Some(display.id()) != primary);
    let screens: Vec<_> = displays.iter().map(|d| screen(d.as_ref())).collect();
    let smallest = (f64::from(SMALLEST.0), f64::from(SMALLEST.1));
    let (at, rect) = place.on(&screens, smallest)?;
    let bounds = Bounds::new(
        point(px(rect.left as f32), px(rect.top as f32)),
        size(px(rect.width() as f32), px(rect.height() as f32)),
    );
    let bounds = if place.maximized {
        WindowBounds::Maximized(bounds)
    } else {
        WindowBounds::Windowed(bounds)
    };
    Some((bounds, displays.get(at)?.id()))
}

/// After the window moved or changed its size.
pub fn keep_place(window: &Window, cx: &mut App) {
    let Some(display) = window.display(cx) else {
        return;
    };
    // Windows moves a minimized window to -32000, and GPUI does not say then that it is maximized.
    if f32::from(window.bounds().origin.x) * window.scale_factor() < -30000.0 {
        return;
    }
    let bounds = window.window_bounds();
    let maximized = matches!(bounds, WindowBounds::Maximized(_));
    let place = Place::new(
        rect(bounds.get_bounds()),
        &screen(display.as_ref()),
        maximized,
    );
    let open = cx.global_mut::<Open>();
    let windows = &mut open.content.windows;
    if windows.is_empty() {
        windows.push(Default::default());
    }
    if windows[0].place.as_ref() == Some(&place) {
        return;
    }
    windows[0].place = Some(place);
    if let Some(saver) = &open.saver {
        saver.save(open.content.clone());
    }
}

fn screen(display: &dyn PlatformDisplay) -> Screen {
    Screen {
        name: display.uuid().ok().map(|name| name.to_string()),
        all: rect(display.bounds()),
        free: rect(display.visible_bounds()),
    }
}

fn rect(bounds: Bounds<Pixels>) -> Rect {
    Rect {
        left: bounds.left().into(),
        top: bounds.top().into(),
        right: bounds.right().into(),
        bottom: bounds.bottom().into(),
    }
}
