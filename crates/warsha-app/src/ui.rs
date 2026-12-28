//! What every part of the interface shares: colours, icons and small pieces.

use std::borrow::Cow;

use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::prelude::*;
use gpui_kit::{App, AssetSource, Global, Hsla, Result, SharedString, Svg, px, rgb, svg};
use warsha_core::theme::{self, ChromeMode, ChromePalette, Rgb};

/// The interface colours of the theme (SPEC.md, section 5.3).
#[derive(Clone, Copy)]
pub struct Colors {
    pub canvas: Hsla,
    pub text: Hsla,
    pub muted: Hsla,
}

impl Global for Colors {}

impl Colors {
    pub fn get(cx: &App) -> Self {
        *cx.global::<Self>()
    }
}

/// Gives the interface, and the parts of the component library, the colours of a theme.
pub fn init(cx: &mut App) {
    let theme = theme::preset(theme::DEFAULT_THEME);
    let chrome = ChromePalette::new(
        theme.background,
        theme.foreground,
        ChromeMode::default(),
        false,
    );
    let colors = Colors {
        canvas: hsla(chrome.canvas),
        text: hsla(chrome.foreground),
        muted: hsla(chrome.secondary),
    };
    cx.set_global(colors);
    let mode = if chrome.dark {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    };
    Theme::change(mode, None, cx);
    Theme::update(cx, |theme| {
        theme.colors.background = colors.canvas;
        theme.colors.foreground = colors.text;
        theme.colors.popover = hsla(chrome.surface);
        theme.colors.popover_foreground = colors.text;
        theme.colors.border = hsla(chrome.separator);
    });
}

fn hsla(color: Rgb) -> Hsla {
    rgb(color.value()).into()
}

gpui_kit::assets::icon_assets!(Icons, [Maximize2, Minus, X]);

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
