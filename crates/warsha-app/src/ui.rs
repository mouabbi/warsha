//! What every part of the interface shares: colours, icons and small pieces.

use std::borrow::Cow;

use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, AssetSource, BoxShadow, Div, ElementId, Global, Hsla, Result, Role, SharedString,
    Stateful, Svg, black, div, px, rgb, svg,
};
use warsha_core::theme::{self, ChromeMode, ChromePalette, Rgb};

use crate::config::Config;

/// The interface colours of the theme (SPEC.md, section 5.3).
#[derive(Clone, Copy)]
pub struct Colors {
    pub canvas: Hsla,
    /// Of panels that lie over the window.
    pub surface: Hsla,
    pub text: Hsla,
    pub muted: Hsla,
    pub line: Hsla,
    pub accent: Hsla,
    /// The colour of a terminal in lists and headers.
    pub shell: Hsla,
    pub folder: Hsla,
    /// A program waits for the user, finished its work, or failed.
    pub waits: Hsla,
    pub done: Hsla,
    pub error: Hsla,
}

impl Global for Colors {}

impl Colors {
    pub fn get(cx: &App) -> Self {
        *cx.global::<Self>()
    }
}

/// The interface font and the terminal font. Both are under the SIL Open Font License; see NOTICE.
pub const FONT: &str = "Geist";
pub const TERMINAL_FONT: &str = "JetBrains Mono";

macro_rules! font_files {
    ($($name:literal),* $(,)?) => {
        [$(Cow::Borrowed(include_bytes!(concat!("../fonts/", $name, ".ttf")).as_slice())),*]
    };
}

fn load_fonts(cx: &mut App) {
    let files: [Cow<'static, [u8]>; 7] = font_files![
        "Geist-Regular",
        "Geist-Medium",
        "Geist-SemiBold",
        "JetBrainsMono-Regular",
        "JetBrainsMono-Bold",
        "JetBrainsMono-Italic",
        "JetBrainsMono-BoldItalic",
    ];
    // Without them, fonts of Windows take their place.
    if let Err(error) = cx.text_system().add_fonts(files.into()) {
        eprintln!("The fonts could not be loaded: {error}");
    }
}

/// Gives the interface its fonts, and the colours of the chosen theme.
pub fn init(cx: &mut App) {
    load_fonts(cx);
    apply(Config::theme(cx), cx);
}

/// Changes the colours of the interface.
pub fn apply(theme: &'static theme::Theme, cx: &mut App) {
    let chrome = ChromePalette::new(
        theme.background,
        theme.foreground,
        ChromeMode::default(),
        false,
    );
    // Apple's orange, green and red.
    let sign = |color| {
        let color = theme::readable(Rgb::new(color), &[chrome.canvas, chrome.surface], 3.0);
        hsla(color)
    };
    let colors = Colors {
        canvas: hsla(chrome.canvas),
        surface: hsla(chrome.surface),
        text: hsla(chrome.foreground),
        muted: hsla(chrome.secondary),
        line: hsla(chrome.separator),
        accent: hsla(chrome.accent(theme)),
        shell: hsla(theme.palette[2]),
        folder: hsla(theme.palette[5]),
        waits: sign(0xff9500),
        done: sign(0x34c759),
        error: sign(0xff3b30),
    };
    cx.set_global(colors);
    let mode = if chrome.dark {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    };
    Theme::change(mode, None, cx);
    Theme::update(cx, |theme| {
        theme.font_family = FONT.into();
        theme.colors.background = colors.canvas;
        theme.colors.foreground = colors.text;
        theme.colors.popover = colors.surface;
        theme.colors.popover_foreground = colors.text;
        theme.colors.border = hsla(chrome.separator);
    });
}

fn hsla(color: Rgb) -> Hsla {
    rgb(color.value()).into()
}

gpui_kit::assets::icon_assets!(
    Icons,
    [
        Bell,
        Check,
        ChevronDown,
        ChevronUp,
        Columns2,
        FileDiff,
        Hand,
        Maximize2,
        Minimize2,
        Minus,
        PanelLeft,
        Plus,
        Rows2,
        Search,
        SquareTerminal,
        X
    ]
);

/// Our icons, and those of the component library.
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some(bytes) = Icons.load(path)? {
            return Ok(Some(bytes));
        }
        gpui_kit::assets::Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut paths = gpui_kit::assets::Assets.list(path)?;
        paths.extend(Icons.list(path)?);
        Ok(paths)
    }
}

/// A Lucide icon by its file name.
pub fn icon(name: &str, size: f32, color: Hsla) -> Svg {
    svg()
        .path(format!("icons/{name}.svg"))
        .flex_none()
        .size(px(size))
        .text_color(color)
}

/// Holds buttons that belong together.
pub fn button_group(colors: Colors) -> Div {
    div()
        .occlude()
        .flex()
        .items_center()
        .h(px(34.0))
        .px(px(3.0))
        .rounded_full()
        .border_1()
        .border_color(colors.text.opacity(0.10))
        .bg(colors.text.opacity(0.05))
}

/// A button with only an icon. `label` is its tooltip and what a screen reader says.
pub fn icon_button(
    id: impl Into<ElementId>,
    name: &str,
    size: f32,
    label: impl Into<SharedString>,
    colors: Colors,
) -> Stateful<Div> {
    let label = label.into();
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(size))
        .rounded(px(7.0))
        .hover(|style| style.bg(colors.text.opacity(0.09)))
        .active(|style| style.bg(colors.text.opacity(0.14)))
        .tooltip(move |window, cx| Tooltip::new(label.clone()).build(window, cx))
        .child(icon(name, size * 0.54, colors.text.opacity(0.8)))
}

/// A panel over the window (SPEC.md, section 5.2).
pub fn floating(id: &'static str, colors: Colors) -> Stateful<Div> {
    div()
        .id(id)
        .absolute()
        .w(px(420.0))
        .occlude()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .p(px(14.0))
        .rounded(px(16.0))
        .border_1()
        .border_color(colors.text.opacity(0.16))
        .bg(colors.surface)
        .shadow(vec![
            BoxShadow::new(px(0.0), px(12.0), black().opacity(0.28)).blur_radius(px(24.0)),
        ])
}
