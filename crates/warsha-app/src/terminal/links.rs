//! Links under the mouse while Ctrl is down. A click opens a web address in the browser, and shows a
//! file in Explorer. The output can come from anybody, so a file is never started.

use std::path::PathBuf;

use gpui_kit::{
    Context, IntoElement, Modifiers, ModifiersChangedEvent, ParentElement, Pixels, Point,
    SharedString, Styled, Task, div, px,
};
use warsha_core::paths::written_file;
use warsha_term::links::{Link, Target};
use warsha_term::select::Selected;

use super::{Terminal, lock};
use crate::ui::Colors;

#[derive(Default)]
pub struct Pointing {
    /// Where the mouse is. `None` when it is not over this terminal.
    mouse: Option<Point<Pixels>>,
    /// What the text under the mouse can mean.
    links: Vec<Link>,
    /// What a click opens.
    ready: Option<(Opens, Vec<Selected>)>,
    looks: Option<Task<()>>,
}

#[derive(Clone)]
enum Opens {
    Web(String),
    File(PathBuf),
}

impl Pointing {
    pub fn is_link(&self) -> bool {
        self.ready.is_some()
    }

    /// The cells of the link that a click opens.
    pub fn cells(&self) -> &[Selected] {
        self.ready.as_ref().map_or(&[], |(_, cells)| cells)
    }

    /// Where the link leads, as its text can say something else.
    pub fn label(&self, colors: Colors) -> Option<impl IntoElement + use<>> {
        let (opens, _) = self.ready.as_ref()?;
        let text = match opens {
            Opens::Web(address) => address.clone(),
            Opens::File(path) => format!("Show in Explorer: {}", path.display()),
        };
        Some(
            div()
                .absolute()
                .left(px(8.0))
                .bottom(px(8.0))
                .max_w_full()
                .px(px(8.0))
                .py(px(4.0))
                .rounded(px(6.0))
                .border_1()
                .border_color(colors.line)
                .bg(colors.surface)
                .text_color(colors.text)
                .text_size(px(12.0))
                .truncate()
                .child(SharedString::from(text)),
        )
    }
}

impl Terminal {
    pub fn keys_changed(&mut self, event: &ModifiersChangedEvent, cx: &mut Context<Self>) {
        if self.look_for_links(event.modifiers, cx) {
            cx.notify();
        }
    }

    pub fn point_at(
        &mut self,
        mouse: Option<Point<Pixels>>,
        modifiers: Modifiers,
        cx: &mut Context<Self>,
    ) {
        self.pointing.mouse = mouse;
        if self.look_for_links(modifiers, cx) {
            cx.notify();
        }
    }

    /// Whether there is another link now. The output moves under the mouse, so this is also called
    /// at each picture.
    pub fn look_for_links(&mut self, modifiers: Modifiers, cx: &mut Context<Self>) -> bool {
        // Ctrl with Alt is AltGr, and Shift selects.
        let is_asking = modifiers.control && !modifiers.alt && !modifiers.shift;
        let place = self.pointing.mouse.filter(|_| is_asking);
        let links = place.map_or_else(Vec::new, |mouse| {
            let (x, row) = self.grid.place_at(mouse);
            match u16::try_from(row) {
                Ok(row) if x >= 0.0 => self.engine().links_at(x as u16, row),
                _ => Vec::new(),
            }
        });
        if links == self.pointing.links {
            return false;
        }
        self.pointing.links = links;
        self.pointing.looks = None;
        self.pointing.ready = None;
        if let [
            Link {
                target: Target::Web(address),
                cells,
            },
            ..,
        ] = &self.pointing.links[..]
        {
            self.pointing.ready = Some((Opens::Web(address.clone()), cells.clone()));
            return true;
        }
        let folder = lock(&self.folder).clone();
        let files: Vec<_> = (self.pointing.links.iter())
            .filter_map(|link| match &link.target {
                Target::File(name) => {
                    let path = written_file(name, folder.as_deref())?;
                    Some((PathBuf::from(path), link.cells.clone()))
                }
                Target::Web(_) => None,
            })
            .collect();
        if files.is_empty() {
            return true;
        }
        // A drive can sleep.
        let looks = cx
            .background_executor()
            .spawn(async move { files.into_iter().find(|(path, _)| path.exists()) });
        self.pointing.looks = Some(cx.spawn(async move |this, cx| {
            if let Some((path, cells)) = looks.await {
                let _ = this.update(cx, |this, cx| {
                    this.pointing.ready = Some((Opens::File(path), cells));
                    cx.notify();
                });
            }
        }));
        true
    }

    /// Returns whether there was a link to open.
    pub fn open_link(&mut self, cx: &mut Context<Self>) -> bool {
        match &self.pointing.ready {
            Some((Opens::Web(address), _)) => cx.open_url(address),
            Some((Opens::File(path), _)) => cx.reveal_path(path),
            None => return false,
        }
        true
    }
}
