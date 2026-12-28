//! One terminal on the screen: it connects a program, the engine and the window.

mod blink;
mod element;
mod links;
mod select;
mod status;
pub use status::StateChanged;

use std::fs::File;
use std::io::Write as _;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, Bounds, Context, EntityInputHandler, FocusHandle, Focusable, InteractiveElement,
    IntoElement, KeyBinding, KeyDownEvent, Keystroke, Modifiers, NoAction, ParentElement, Pixels,
    Point, PromptLevel, Render, ScrollDelta, ScrollEvent, Styled, Task, UTF16Selection, Window,
    div,
};
use warsha_core::activity::{Activity, State};
use warsha_core::paths::local_folder;
use warsha_core::settings::CursorShape;
use warsha_core::theme::Theme;
use warsha_core::titles;
use warsha_core::workspace::Pane;
use warsha_session::local::{self, Event, Local};
use warsha_session::program::Program;
use warsha_session::shells::{self, Places, Shell};
use warsha_term::engine::{Engine, Happened, Size};
use warsha_term::frame::{CursorKind, Palette};
use warsha_term::keys::{self, Key, Mods, Wheel};
use warsha_term::record;
use warsha_term::status::StatusEvent;

use crate::config::Config;
use crate::{measure, ui};
use element::{Grid, TerminalElement};
use links::Pointing;
use select::{Reporting, Selecting};

/// Lines kept above the screen.
const HISTORY: usize = 10_000;
/// How much output is read at once.
const PIECE: usize = 4096;
/// How long to look for the folder of a terminal that comes back.
const LONGEST_LOOK: Duration = Duration::from_secs(3);
const CONTEXT: &str = "Terminal";

/// The component library uses these keys to move between fields and to copy. Here they belong to
/// the program in the terminal.
pub fn init(cx: &mut App) {
    let keys = ["tab", "shift-tab", "ctrl-c", "shift-f10"];
    cx.bind_keys(keys.map(|key| KeyBinding::new(key, NoAction {}, Some(CONTEXT))));
}

pub struct Terminal {
    engine: Arc<Mutex<Engine>>,
    /// Waits for the first picture, when the size is known.
    program: Option<Program>,
    /// Waits until its folder and shell were found.
    waiting: Option<Program>,
    /// The name of the shell, when it is not the usual one.
    shell: Option<String>,
    /// For a folder that is there, but where Windows starts nothing.
    usual: Option<Program>,
    /// The name of the program, and the title that it gave itself.
    name: String,
    title: Arc<Mutex<Option<String>>>,
    /// The last folder that the program reported, if a terminal can start in it.
    folder: Arc<Mutex<Option<String>>>,
    /// The one that the window knows.
    known_folder: Option<String>,
    activity: Arc<Mutex<Activity>>,
    known_state: State,
    ticks: Option<Task<()>>,
    /// The title in the last picture of the window.
    shown_title: Option<String>,
    /// Whether it was drawn since the last news. A hidden one is not.
    is_drawn: bool,
    /// A panel was closed with a key, which can still be down.
    skips_held_key: bool,
    has_ended: Arc<AtomicBool>,
    local: Option<Local>,
    /// Tells the window that there is something new. One message is enough for any amount.
    wake: async_channel::Sender<()>,
    focus: FocusHandle,
    grid: Grid,
    /// Parts of lines that the wheel or a touchpad moved.
    wheel: f32,
    selecting: Selecting,
    reporting: Reporting,
    pointing: Pointing,
    /// What an input method shows before it is final.
    composing: String,
    /// An accent that was sent before Windows delivers it.
    sent_accent: String,
    held: Option<Task<()>>,
    blinking: blink::Blinking,
    record: Arc<Mutex<Record>>,
    began: Instant,
}

/// A shell other than the usual one.
pub enum Wanted {
    /// It was found already.
    Known(Shell),
    /// From the last time.
    Named(String),
}

impl Wanted {
    fn name(&self) -> &str {
        match self {
            Self::Known(shell) => &shell.name,
            Self::Named(name) => name,
        }
    }

    /// Can take long.
    fn find(self) -> Option<Shell> {
        match self {
            Self::Known(shell) => Some(shell),
            Self::Named(name) => {
                let shells = shells::find(&Places::of_this_pc(), Path::is_file);
                shells.into_iter().find(|shell| shell.name == name)
            }
        }
    }
}

impl Terminal {
    pub fn new(program: Program, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let size = Size {
            cols: 80,
            rows: 24,
            cell_width: 8,
            cell_height: 16,
        };
        let mut engine = Engine::new(size, HISTORY, palette(Config::theme(cx)));
        engine.set_cursor(cursor(Config::terminal(cx).cursor));
        let (wake, woken) = async_channel::bounded(1);
        cx.spawn(async move |this, cx| {
            while woken.recv().await.is_ok() {
                if this.update(cx, |this, cx| this.show_news(cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        Self {
            engine: Arc::new(Mutex::new(engine)),
            name: program.program.clone(),
            title: Arc::default(),
            folder: Arc::default(),
            known_folder: None,
            activity: Arc::default(),
            known_state: State::default(),
            ticks: None,
            shown_title: None,
            is_drawn: true,
            skips_held_key: false,
            has_ended: Arc::default(),
            program: Some(program),
            waiting: None,
            shell: None,
            usual: None,
            local: None,
            wake,
            focus,
            grid: Grid::default(),
            wheel: 0.0,
            selecting: Selecting::default(),
            reporting: Reporting::default(),
            pointing: Pointing::default(),
            composing: String::new(),
            sent_accent: String::new(),
            held: None,
            blinking: blink::Blinking::default(),
            record: Arc::default(),
            began: Instant::now(),
        }
    }

    /// Like [`Self::new`], with its shell and in the folder where it was the last time. What is
    /// gone is replaced by the usual one, and kept for the next time: a drive can come back.
    pub fn again(
        program: Program,
        folder: Option<String>,
        shell: Option<Wanted>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut this = Self::new(program, window, cx);
        let folder = folder.as_deref().and_then(local_folder);
        if folder.is_none() && shell.is_none() {
            return this;
        }
        this.folder = Arc::new(Mutex::new(folder.clone()));
        this.shell = shell.as_ref().map(|shell| shell.name().to_owned());
        this.waiting = this.program.take();
        // Each part by itself: a drive that sleeps or is in the network can take long, and what
        // was found until then counts.
        let there: Arc<Mutex<Option<PathBuf>>> = Arc::default();
        let looks_for_folder = cx.background_executor().spawn({
            let there = Arc::clone(&there);
            async move {
                let folder = folder.map(PathBuf::from).filter(|folder| folder.is_dir());
                *lock(&there) = folder;
            }
        });
        let found: Arc<Mutex<Option<Shell>>> = Arc::default();
        let looks_for_shell = cx.background_executor().spawn({
            let found = Arc::clone(&found);
            async move {
                let shell = shell.and_then(Wanted::find);
                *lock(&found) = shell;
            }
        });
        let start = move |this: &mut Self, cx: &mut Context<Self>| {
            let (folder, shell) = (lock(&there).take(), lock(&found).take());
            this.start_in(folder, shell.as_ref(), cx);
        };
        let start_late = start.clone();
        cx.spawn(async move |this, cx| {
            looks_for_folder.await;
            looks_for_shell.await;
            let _ = this.update(cx, start);
        })
        .detach();
        let waits = cx.background_executor().timer(LONGEST_LOOK);
        cx.spawn(async move |this, cx| {
            waits.await;
            let _ = this.update(cx, start_late);
        })
        .detach();
        this
    }

    /// Only the first call counts.
    fn start_in(&mut self, folder: Option<PathBuf>, shell: Option<&Shell>, cx: &mut Context<Self>) {
        let Some(usual) = self.waiting.take() else {
            return;
        };
        let start = |folder: Option<PathBuf>| {
            let program = shell.and_then(|shell| shell.program(&usual, folder.clone()));
            program.unwrap_or_else(|| Program {
                folder: folder.or_else(|| usual.folder.clone()),
                ..usual.clone()
            })
        };
        if folder.is_some() {
            self.usual = Some(start(None));
        }
        let program = start(folder);
        self.name.clone_from(&program.program);
        self.program = Some(program);
        cx.notify();
    }

    /// For the next start.
    pub fn to_keep(&self) -> Pane {
        Pane {
            folder: self.folder(),
            shell: self.shell.clone(),
            ..Pane::default()
        }
    }

    pub fn folder(&self) -> Option<String> {
        lock(&self.folder).clone()
    }

    /// Asks for a new picture. GPUI draws once for all calls before the next frame. A hidden
    /// terminal asks only when its title, folder or state changed, which the window shows.
    fn show_news(&mut self, cx: &mut Context<Self>) {
        let has_title = {
            let title = lock(&self.title);
            let is_new = *title != self.shown_title;
            if is_new {
                self.shown_title.clone_from(&title);
            }
            is_new
        };
        let has_folder = {
            let folder = lock(&self.folder);
            let is_new = *folder != self.known_folder;
            if is_new {
                self.known_folder.clone_from(&folder);
            }
            is_new
        };
        let has_state = self.note_state(cx);
        self.watch_work(cx);
        if self.is_drawn || has_title || has_folder || has_state {
            self.is_drawn = false;
            cx.notify();
        }
    }

    pub fn title(&self) -> String {
        titles::title(lock(&self.title).as_deref(), &self.name)
    }

    /// The name of the last folder that is known.
    pub fn folder_name(&self) -> Option<String> {
        let home = std::env::var("USERPROFILE").ok();
        let folder = lock(&self.folder);
        let name = titles::folder(folder.as_deref()?, home.as_deref());
        Some(name).filter(|name| !name.is_empty())
    }

    pub fn set_theme(&mut self, theme: &Theme, cx: &mut Context<Self>) {
        self.engine().set_palette(palette(theme));
        cx.notify();
    }

    /// After a change in the settings. The size of the text is read at each painting.
    pub fn apply_settings(&mut self, cx: &mut Context<Self>) {
        let kind = cursor(Config::terminal(cx).cursor);
        self.engine().set_cursor(kind);
        cx.notify();
    }

    /// Whether closing it would end a program.
    pub fn is_running(&self) -> bool {
        self.local.is_some() && !self.has_ended.load(Ordering::Relaxed)
    }

    fn engine(&self) -> MutexGuard<'_, Engine> {
        self.engine.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Before each picture: tells the program its size, and starts it the first time.
    fn fit(&mut self, size: Size) {
        let before = self.engine().size();
        let size = self.engine().resize(size);
        let cells = local::Size {
            cols: size.cols,
            rows: size.rows,
        };
        if let Some(program) = self.program.take() {
            self.start(&program, cells);
        } else if let Some(local) = &self.local
            && (before.cols, before.rows) != (size.cols, size.rows)
        {
            local.resize(cells);
        }
    }

    fn start(&mut self, program: &Program, size: local::Size) {
        let engine = Arc::clone(&self.engine);
        let wake = self.wake.clone();
        let (record, began) = (Arc::clone(&self.record), self.began);
        let (title, has_ended) = (Arc::clone(&self.title), Arc::clone(&self.has_ended));
        let folder = Arc::clone(&self.folder);
        let activity = Arc::clone(&self.activity);
        // In place of the program. Its first output could cover the message otherwise, and the user
        // would believe that it is recorded.
        if let Some(problem) = lock(&record).open() {
            self.engine().feed(ended(&problem).as_bytes());
            return;
        }
        let started = Local::start(program, size, move |event| {
            match event {
                Event::Output(_) => measure::output(),
                Event::Ended(_) => {
                    has_ended.store(true, Ordering::Relaxed);
                    status::end(&activity);
                    measure::ended();
                }
            }
            let text;
            let output = match event {
                Event::Output(bytes) => bytes,
                Event::Ended(Some(code)) => {
                    text = ended(&format!("ended with code {code}"));
                    text.as_bytes()
                }
                Event::Ended(None) => {
                    text = ended("ended");
                    text.as_bytes()
                }
            };
            // In pieces, so that keys and pictures do not wait for all of it.
            let pieces = output.chunks(PIECE);
            let happened: Vec<_> = pieces
                .flat_map(|piece| read(&engine, &wake, piece))
                .collect();
            lock(&record).write(began, &happened);
            // All of them, as `||` would leave out the later ones.
            let is_new = keep_title(&title, &happened)
                | keep_folder(&folder, &happened)
                | status::keep_state(&activity, &happened);
            if is_new {
                let _ = wake.try_send(());
            }
            replies(happened)
        });
        match started {
            Ok(local) => {
                self.local = Some(local);
                self.usual = None;
            }
            Err(error) => {
                if let Some(usual) = self.usual.take() {
                    eprintln!("A terminal did not start in its last folder: {error}");
                    return self.start(&usual, size);
                }
                let text = ended(&format!("did not start: {error}"));
                self.engine().feed(text.as_bytes());
            }
        }
    }

    /// A program can hold its picture back, but not forever.
    fn show_held_later(&mut self, cx: &mut Context<Self>) {
        let Some(until) = self.engine().held_until() else {
            self.held = None;
            return;
        };
        if self.held.is_some() {
            return;
        }
        let wait = until.saturating_duration_since(Instant::now());
        self.held = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            let _ = this.update(cx, |this, cx| {
                this.held = None;
                let is_over = this
                    .engine()
                    .held_until()
                    .is_some_and(|until| until <= Instant::now());
                if is_over {
                    let happened = this.engine().show_held();
                    lock(&this.record).write(this.began, &happened);
                    keep_title(&this.title, &happened);
                    keep_folder(&this.folder, &happened);
                    status::keep_state(&this.activity, &happened);
                    this.watch_work(cx);
                    this.send(replies(happened));
                }
                cx.notify();
            });
        }));
    }

    fn send(&self, bytes: Vec<u8>) {
        if let Some(local) = &self.local
            && !bytes.is_empty()
        {
            local.input(bytes);
        }
    }

    /// Input of the user. It brings back the end of the output.
    fn type_in(&mut self, bytes: Vec<u8>, cx: &mut Context<Self>) {
        {
            let mut engine = self.engine();
            engine.scroll_to_end();
            engine.unselect();
        }
        self.send(bytes);
        cx.notify();
    }

    /// Ignores a key that is down already, until it is up or another one comes.
    pub fn skip_held_key(&mut self) {
        self.skips_held_key = true;
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.skips_held_key &= event.is_held;
        if self.skips_held_key {
            cx.stop_propagation();
            return;
        }
        self.sent_accent.clear();
        let typed = event.keystroke.key_char.as_deref().unwrap_or_default();
        if let Some(accent) = keys::accent_before(typed) {
            // An accent waits, and this key is no letter for it. Windows forgets the accent only
            // when it handles the key too, and delivers it then, which is too late for its place.
            self.type_in(accent.into(), cx);
            self.sent_accent = accent.into();
            self.press(&event.keystroke, window, cx);
            return;
        }
        // Keys with AltGr and accents make text, which comes to `replace_text_in_range`.
        if !event.prefer_character_input && self.press(&event.keystroke, window, cx) {
            cx.stop_propagation();
        }
    }

    /// Returns whether the key was for the terminal, and is no text.
    fn press(&mut self, stroke: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let pressed = Instant::now();
        let (key, mods) = (stroke.key.as_str(), stroke.modifiers);
        // Windows closes the window and opens its menu with these.
        if mods.alt && !mods.control && matches!(key, "f4" | "space") {
            return false;
        }
        let is_paste = (key == "v" && mods.control && !mods.alt)
            || (key == "insert" && mods.shift && !mods.control && !mods.alt);
        if is_paste {
            self.paste(window, cx);
            return true;
        }
        let is_copy = mods.control && !mods.alt && (key == "c" || (key == "insert" && !mods.shift));
        if is_copy && self.copy(cx) {
            return true;
        }
        // Without a selection too, it must not end the program, as Ctrl+C does.
        if key == "c" && mods.control && mods.shift {
            return true;
        }
        let Some(bytes) = self.encode(stroke) else {
            return false;
        };
        self.type_in(bytes, cx);
        measure::key(pressed);
        true
    }

    fn paste(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else {
            return;
        };
        let is_marked = self.engine().mode().contains(keys::Mode::BRACKETED_PASTE);
        if is_marked || !text.contains(['\r', '\n']) {
            let bytes = keys::paste(&text, self.engine().mode());
            return self.type_in(bytes, cx);
        }
        if window.has_active_prompt() {
            return;
        }
        let lines = text.lines().count();
        let answer = window.prompt(
            PromptLevel::Warning,
            "Paste text with line breaks?",
            Some(&format!(
                "It has {lines} line(s). This program can run each one at once."
            )),
            &["Paste", "Cancel"],
            cx,
        );
        cx.spawn(async move |this, cx| {
            if matches!(answer.await, Ok(0)) {
                let _ = this.update(cx, |this, cx| {
                    let bytes = keys::paste(&text, this.engine().mode());
                    this.type_in(bytes, cx);
                });
            }
        })
        .detach();
    }

    fn encode(&self, stroke: &Keystroke) -> Option<Vec<u8>> {
        let mods = stroke.modifiers;
        if mods.platform {
            return None;
        }
        let mode = self.engine().mode();
        let key = match Key::named(&stroke.key)? {
            Key::Char(_) if !mods.control && !mods.alt => return None,
            // Alt+Shift+A is a large letter.
            Key::Char(letter) if !mods.control => {
                let mut typed = stroke.key_char.iter().flat_map(|text| text.chars());
                Key::Char(typed.next().unwrap_or(letter))
            }
            key => key,
        };
        keys::encode(key, to_mods(mods), mode)
    }

    fn scroll(&mut self, event: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.wheel += match event.delta {
            // In the user's own number of lines. With Shift, Windows turns them sideways.
            ScrollDelta::Lines(lines) if event.modifiers.shift => lines.y + lines.x,
            ScrollDelta::Lines(lines) => lines.y,
            ScrollDelta::Pixels(pixels) => pixels.y / self.grid.cell_height(),
        };
        let lines = self.wheel.trunc();
        self.wheel -= lines;
        if lines == 0.0 {
            return;
        }
        let (col, row) = self.grid.cell_at(event.position);
        let (mode, size) = {
            let engine = self.engine();
            (engine.mode(), engine.size())
        };
        // There is a border around the cells.
        let (col, row) = (col.min(size.cols - 1), row.min(size.rows - 1));
        match keys::wheel(lines as i32, col, row, to_mods(event.modifiers), mode) {
            Wheel::Scroll(lines) => self.engine().scroll(lines),
            Wheel::Send(bytes) => self.send(bytes),
        }
        cx.notify();
    }
}

impl Focusable for Terminal {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Terminal {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.look_for_links(window.modifiers(), cx);
        let label = self.pointing.label(ui::Colors::get(cx));
        let wants_mouse = self.engine().wants_mouse(Mods::default());
        let is_link = self.pointing.is_link();
        div()
            .size_full()
            .track_focus(&self.focus)
            .key_context(CONTEXT)
            .on_key_down(cx.listener(Self::key_down))
            .on_scroll(cx.listener(Self::scroll))
            .on_any_mouse_down(cx.listener(|this, event, window, cx| {
                window.focus(&this.focus, cx);
                this.mouse_down(event, cx);
            }))
            .on_mouse_move(cx.listener(|this, event, _, cx| this.hover(event, cx)))
            .on_modifiers_changed(cx.listener(|this, event, _, cx| this.keys_changed(event, cx)))
            .map(|terminal| match (is_link, wants_mouse) {
                (true, _) => terminal.cursor_pointer(),
                (false, false) => terminal.cursor_text(),
                (false, true) => terminal,
            })
            .relative()
            .child(TerminalElement::new(cx.entity()))
            .children(label)
    }
}

/// Text from the keyboard, also from an input method for Arabic, Chinese and others.
impl EntityInputHandler for Terminal {
    fn text_for_range(
        &mut self,
        _: Range<usize>,
        _: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        None
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: 0..0,
            reversed: false,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        let length = self.composing.encode_utf16().count();
        (length > 0).then_some(0..length)
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.composing.clear();
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pressed = Instant::now();
        self.composing.clear();
        let accent = std::mem::take(&mut self.sent_accent);
        if accent.is_empty() || accent != text {
            self.type_in(text.into(), cx);
            measure::key(pressed);
        }
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.composing = text.into();
        // It is shown at the cursor.
        self.engine().scroll_to_end();
        cx.notify();
    }

    /// Where an input method shows its window.
    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        Some(self.grid.cursor())
    }

    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }
}

/// What the program reports about itself, without its text, for `WARSHA_RECORD=<file>`.
#[derive(Default)]
struct Record {
    file: Option<File>,
    lines: usize,
}

/// A program could fill the disk otherwise.
const MOST_NOTES: usize = 20_000;

impl Record {
    /// Opens a new file, never one that has something in it. Returns what to tell the user.
    /// Only the first terminal has a record.
    fn open(&mut self) -> Option<String> {
        static HAS_RECORD: AtomicBool = AtomicBool::new(false);
        let path = std::env::var_os("WARSHA_RECORD")?;
        if HAS_RECORD.swap(true, Ordering::Relaxed) {
            return None;
        }
        match File::create_new(&path) {
            Ok(file) => {
                self.file = Some(file);
                None
            }
            Err(error) => Some(format!(
                "did not start: the file for WARSHA_RECORD cannot be created: {error}"
            )),
        }
    }

    fn write(&mut self, began: Instant, happened: &[Happened]) {
        let Some(file) = &mut self.file else {
            return;
        };
        for note in happened.iter().filter_map(record::note) {
            let time = began.elapsed().as_millis();
            self.lines += 1;
            let is_full = self.lines > MOST_NOTES;
            let note = if is_full { "the record is full" } else { &note };
            if writeln!(file, "{time:>8} ms  {note}").is_err() || is_full {
                self.file = None;
                return;
            }
        }
    }
}

fn lock<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

fn read(engine: &Mutex<Engine>, wake: &async_channel::Sender<()>, piece: &[u8]) -> Vec<Happened> {
    let mut engine = engine.lock().unwrap_or_else(PoisonError::into_inner);
    let before = engine.held_until();
    let happened = engine.feed(piece);
    // A picture that is not complete is not worth drawing. Another time means that one was
    // completed and the next one began.
    let now = engine.held_until();
    if now.is_none() || now != before {
        let _ = wake.try_send(());
    }
    happened
}

/// Returns whether there was a new title.
fn keep_title(title: &Mutex<Option<String>>, happened: &[Happened]) -> bool {
    let last = happened.iter().rev().find_map(|happened| match happened {
        Happened::Title(title) => Some(title),
        _ => None,
    });
    if let Some(new) = last {
        lock(title).clone_from(new);
    }
    last.is_some()
}

/// Returns whether there was a new folder. One on another computer is of no use here.
fn keep_folder(folder: &Mutex<Option<String>>, happened: &[Happened]) -> bool {
    let is_here = |host: &Option<String>| match host.as_deref() {
        None | Some("" | "localhost") => true,
        Some(host) => std::env::var("COMPUTERNAME").is_ok_and(|us| host.eq_ignore_ascii_case(&us)),
    };
    let last = happened.iter().rev().find_map(|happened| match happened {
        Happened::Status(StatusEvent::Folder(new)) if is_here(&new.host) => local_folder(&new.path),
        _ => None,
    });
    let mut folder = lock(folder);
    let is_new = last.is_some() && *folder != last;
    if is_new {
        *folder = last;
    }
    is_new
}

/// The answers of the terminal.
fn replies(happened: Vec<Happened>) -> Vec<u8> {
    let replies = happened.into_iter().filter_map(|happened| match happened {
        Happened::Reply(bytes) => Some(bytes),
        _ => None,
    });
    replies.flatten().collect()
}

fn ended(how: &str) -> String {
    format!("\x1b[0m\r\n[The program {how}]\r\n")
}

fn to_mods(modifiers: Modifiers) -> Mods {
    Mods {
        shift: modifiers.shift,
        alt: modifiers.alt,
        ctrl: modifiers.control,
    }
}

fn cursor(shape: CursorShape) -> CursorKind {
    match shape {
        CursorShape::Bar => CursorKind::Beam,
        CursorShape::Block => CursorKind::Block,
        CursorShape::Underline => CursorKind::Underline,
    }
}

fn palette(theme: &Theme) -> Palette {
    Palette {
        foreground: theme.foreground.value(),
        background: theme.background.value(),
        cursor: theme.foreground.value(),
        ansi: theme.palette.map(|color| color.value()),
        keep_readable: true,
    }
}
