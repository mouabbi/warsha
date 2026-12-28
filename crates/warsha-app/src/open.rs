//! What comes back at the next start: the place of the window, the workspaces and the folders of
//! their terminals (SPEC.md, sections 7 and 9). Programs do not run again by themselves.

use std::fs::{File, TryLockError};
use std::path::Path;
use std::time::{Duration, Instant};

use gpui_kit::{App, Bounds, DisplayId, Global, Pixels, PlatformDisplay, Window, WindowBounds};
use gpui_kit::{point, px, size};
use warsha_core::document::load;
use warsha_core::layout::{PaneId, Rect};
use warsha_core::place::{Place, Screen};
use warsha_core::saver::Saver;
use warsha_core::spaces::Spaces;
use warsha_core::workspace::{self, OpenWindows};

use crate::config::{self, Config};
use crate::measure;

/// The smallest window, in logical pixels.
pub const SMALLEST: (f32, f32) = (480.0, 320.0);
const LOCK_WAIT: Duration = Duration::from_millis(300);

#[derive(Default)]
struct Open {
    /// All that the file holds, also what this version does not use.
    content: OpenWindows,
    /// Without it, nothing is saved.
    saver: Option<Saver<OpenWindows>>,
    /// Held while this copy of the app runs.
    lock: Option<File>,
}

impl Global for Open {}

/// Reads the file at once, because the window needs its place. Call it after `config::init`.
/// `is_main` is false for a window with one certain program: it only looks where the window was.
/// The same is true for a second copy of the app. Two would write over each other.
pub fn init(is_main: bool, cx: &mut App) {
    let mut open = Open::default();
    // Measurements compare windows of the same size.
    let folder = config::folder().filter(|_| !measure::is_on());
    if let Some(folder) = folder {
        let path = folder.join("workspaces").join("open.json");
        // First, as the file is only complete when a copy that was just closed has ended.
        let lock = if is_main { lock(&path) } else { Lock::Taken };
        let is_taken = matches!(lock, Lock::Taken);
        if is_main && is_taken {
            let news = "Another Warsha is open. The workspaces of this one are not saved.";
            Config::report(news, cx);
        }
        let loaded = load::<OpenWindows>(&path);
        if let Some(problem) = loaded.problem {
            Config::report(&format!("{}: {problem}", path.display()), cx);
        }
        open.content = loaded.content;
        if is_taken {
            for window in &mut open.content.windows {
                window.workspaces.clear();
            }
        }
        // The message above says when nothing is saved.
        if !loaded.file.is_read_only() && !is_taken {
            let tell = Config::reporter(cx);
            let saver = Saver::new(loaded.file, move |error| {
                tell(format!("What is open is not saved: {error}."));
            });
            match saver {
                Ok(saver) => open.saver = Some(saver),
                Err(error) => {
                    let trouble = format!("What is open is not saved: {error}.");
                    Config::report(&trouble, cx);
                }
            }
        }
        if let Lock::Ours(lock) = lock {
            open.lock = Some(lock);
        }
    }
    cx.set_global(open);
    cx.on_app_quit(|cx| {
        // This waits until the last change is written.
        let open = cx.global_mut::<Open>();
        drop(open.saver.take());
        drop(open.lock.take());
        async {}
    })
    .detach();
}

enum Lock {
    Ours(File),
    /// Another copy of the app runs.
    Taken,
    /// Some network drives have no locks. Then the last copy that saves wins.
    None,
}

fn lock(path: &Path) -> Lock {
    let path = path.with_extension("running");
    if let Some(folder) = path.parent() {
        // Without the folder, opening the file fails below.
        let _ = std::fs::create_dir_all(folder);
    }
    let mut options = File::options();
    let file = options.create(true).truncate(false).write(true).open(&path);
    let Ok(file) = file else {
        return Lock::None;
    };
    let start = Instant::now();
    loop {
        match file.try_lock() {
            Ok(()) => return Lock::Ours(file),
            // One that was just closed can still be saving.
            Err(TryLockError::WouldBlock) if start.elapsed() < LOCK_WAIT => {
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(TryLockError::WouldBlock) => return Lock::Taken,
            Err(TryLockError::Error(_)) => return Lock::None,
        }
    }
}

/// The workspaces of the last time, or a new one.
pub fn spaces(cx: &App) -> Spaces {
    let content = &cx.global::<Open>().content;
    let window = content.windows.first().cloned().unwrap_or_default();
    Spaces::open(&window, content.next_pane())
}

/// What is known about a terminal that comes back.
pub fn pane(pane: PaneId, cx: &App) -> workspace::Pane {
    let mut windows = cx.global::<Open>().content.windows.iter().take(1);
    let known = windows.find_map(|w| w.workspaces.iter().find_map(|w| w.panes.get(&pane)));
    known.cloned().unwrap_or_default()
}

/// Called at each picture. Saves only what changed.
pub fn keep_spaces(
    spaces: &Spaces,
    known: impl Fn(PaneId) -> Option<workspace::Pane>,
    cx: &mut App,
) {
    let open = cx.global::<Open>();
    if open.saver.is_none() {
        return;
    }
    let mut window = open.content.windows.first().cloned().unwrap_or_default();
    if spaces.keep_in(&mut window, known) {
        keep(window, cx);
    }
}

fn keep(window: workspace::Window, cx: &mut App) {
    let open = cx.global_mut::<Open>();
    match open.content.windows.first_mut() {
        Some(first) => *first = window,
        None => open.content.windows.push(window),
    }
    if let Some(saver) = &open.saver {
        saver.save(open.content.clone());
    }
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
    let windows = &cx.global::<Open>().content.windows;
    let mut window = windows.first().cloned().unwrap_or_default();
    if window.place.as_ref() != Some(&place) {
        window.place = Some(place);
        keep(window, cx);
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
