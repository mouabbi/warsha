//! A window with a GPUI pane at the left and a web page at the right, for `run.ps1`.
//!
//! F2 shows a menu over both panes. F3 does the same, but hides the page meanwhile. What each side
//! notices goes into the file named by `PROBE_LOG`.

use std::io::Write;

use gpui_kit::{
    App, AppContext, Bounds, Context, Entity, FocusHandle, InteractiveElement, IntoElement,
    KeyDownEvent, MouseButton, ParentElement, Render, Styled, TitlebarOptions, Window,
    WindowBounds, WindowOptions, deferred, div, point, px, relative, rgb, size,
};
use gpui_webview::WebView;
use wry::{WebContext, WebViewBuilder};

// `run.ps1` looks for these colours.
const PANE: u32 = 0x204080;
const MENU: u32 = 0x20C040;
const PAGE: &str = r#"<!doctype html><body style="margin:0;background:#C04020"><script>
const say = text => window.ipc.postMessage(text);
const measure = () => say(`size ${innerWidth} ${innerHeight} ${devicePixelRatio}`);
addEventListener('keydown', e => say('key ' + e.key.toLowerCase()));
addEventListener('focus', () => say('focus'));
addEventListener('blur', () => say('blur'));
addEventListener('resize', measure);
say('ready'); measure();
</script>"#;

fn note(text: &str) {
    let Some(path) = std::env::var_os("PROBE_LOG") else {
        return;
    };
    let file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path);
    if let Err(error) = file.and_then(|mut file| writeln!(file, "{text}")) {
        eprintln!("cannot write the log: {error}");
    }
}

struct Probe {
    focus: FocusHandle,
    page: Entity<WebView>,
    menu: bool,
    // The page uses it until it is gone, so it is dropped after `page`.
    _context: WebContext,
}

impl Probe {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut context = WebContext::new(std::env::var_os("PROBE_DATA").map(Into::into));
        let page = cx.new(|cx| {
            let builder = WebViewBuilder::new_with_web_context(&mut context)
                .with_focused(false)
                .with_ipc_handler(|request| note(&format!("page {}", request.body())))
                .with_html(PAGE);
            WebView::build(builder, window, cx).expect("the page cannot be made")
        });
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        note("app ready");
        Self {
            focus,
            page,
            menu: false,
            _context: context,
        }
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        note(&format!("app key {key}"));
        if key == "f2" || key == "f3" {
            self.menu = !self.menu;
            let hide = self.menu && key == "f3";
            if let Err(error) = self.page.read(cx).set_visible(!hide) {
                note(&format!("app error {error}"));
            }
            cx.notify();
        }
    }
}

impl Render for Probe {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let menu = self.menu.then(|| {
            let menu = div()
                .absolute()
                .top(px(100.))
                .left(relative(0.25))
                .w(relative(0.5))
                .h(px(100.))
                .bg(rgb(MENU));
            deferred(menu)
        });
        div()
            .size_full()
            .relative()
            .flex()
            .child(
                div()
                    .w(relative(0.5))
                    .h_full()
                    .bg(rgb(PANE))
                    .track_focus(&self.focus)
                    .on_key_down(cx.listener(Self::key_down))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, window, cx| window.focus(&this.focus, cx)),
                    ),
            )
            .child(div().w(relative(0.5)).h_full().child(self.page.clone()))
            .children(menu)
    }
}

fn main() {
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(|cx: &mut App| {
            gpui_kit::init(cx);
            let bounds = Bounds::new(point(px(40.), px(40.)), size(px(800.), px(500.)));
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("Web page test".into()),
                    ..Default::default()
                }),
                ..Default::default()
            };
            let window = gpui_kit::open_window(options, cx, |window, cx| {
                cx.new(|cx| Probe::new(window, cx))
            });
            cx.spawn(async move |_| {
                if let Err(error) = window.await {
                    eprintln!("no window: {error}");
                    std::process::exit(1);
                }
            })
            .detach();
            cx.activate(true);
        });
}
