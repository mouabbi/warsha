//! Every action of the window, once, for the shortcuts, the buttons and the command palette
//! (SPEC.md, section 5.8).

/// What the user can do. The order is that of the command palette.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Command {
    NewWorkspace,
    RenameWorkspace,
    SplitRight,
    SplitBelow,
    CloseTerminal,
    CloseWorkspace,
    ZoomTerminal,
    FocusLeft,
    FocusRight,
    FocusUp,
    FocusDown,
    Back,
    Forward,
    FindTerminal,
    NextWaiting,
    Notifications,
    Find,
    Changes,
    ToggleSidebar,
    FocusMode,
    LargerText,
    SmallerText,
    UsualText,
    Settings,
    Palette,
}

impl Command {
    pub const ALL: [Self; 25] = [
        Self::NewWorkspace,
        Self::RenameWorkspace,
        Self::SplitRight,
        Self::SplitBelow,
        Self::CloseTerminal,
        Self::CloseWorkspace,
        Self::ZoomTerminal,
        Self::FocusLeft,
        Self::FocusRight,
        Self::FocusUp,
        Self::FocusDown,
        Self::Back,
        Self::Forward,
        Self::FindTerminal,
        Self::NextWaiting,
        Self::Notifications,
        Self::Find,
        Self::Changes,
        Self::ToggleSidebar,
        Self::FocusMode,
        Self::LargerText,
        Self::SmallerText,
        Self::UsualText,
        Self::Settings,
        Self::Palette,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::NewWorkspace => "New workspace",
            Self::RenameWorkspace => "Rename this workspace",
            Self::SplitRight => "Split right",
            Self::SplitBelow => "Split below",
            Self::CloseWorkspace => "Close workspace",
            Self::CloseTerminal => "Close terminal",
            Self::ZoomTerminal => "Fill the window with this terminal, or show all",
            Self::FocusLeft => "Go to the terminal at the left",
            Self::FocusRight => "Go to the terminal at the right",
            Self::FocusUp => "Go to the terminal above",
            Self::FocusDown => "Go to the terminal below",
            Self::Back => "Back to the terminal before",
            Self::Forward => "Forward to the next terminal",
            Self::FindTerminal => "Go to a terminal of any workspace",
            Self::NextWaiting => "Go to the terminal that waits for you the longest",
            Self::Notifications => "Show the terminals that wait for you",
            Self::Find => "Find in the output of this terminal",
            Self::Changes => "Changes since the last commit",
            Self::ToggleSidebar => "Show or hide the sidebar",
            Self::FocusMode => "Focus mode: show only the terminals, or everything",
            Self::LargerText => "Larger text",
            Self::SmallerText => "Smaller text",
            Self::UsualText => "Text in its usual size",
            Self::Settings => "Settings: theme, text and cursor",
            Self::Palette => "Search commands, terminals and themes",
        }
    }

    /// The keys, with names joined by `-`, such as `ctrl-shift-t`.
    pub fn keys(self) -> &'static str {
        match self {
            Self::NewWorkspace => "ctrl-shift-t",
            Self::RenameWorkspace => "ctrl-shift-u",
            Self::SplitRight => "ctrl-shift-d",
            Self::SplitBelow => "ctrl-shift-s",
            Self::CloseWorkspace => "ctrl-shift-q",
            Self::CloseTerminal => "ctrl-shift-w",
            Self::ZoomTerminal => "ctrl-shift-enter",
            Self::FocusLeft => "alt-left",
            Self::FocusRight => "alt-right",
            Self::FocusUp => "alt-up",
            Self::FocusDown => "alt-down",
            // As in Vim, where Ctrl+O and Ctrl+I do this for places in files.
            Self::Back => "ctrl-shift-o",
            Self::Forward => "ctrl-shift-i",
            Self::FindTerminal => "ctrl-shift-p",
            Self::NextWaiting => "ctrl-shift-j",
            Self::Notifications => "ctrl-shift-a",
            Self::Find => "ctrl-shift-f",
            Self::Changes => "ctrl-shift-g",
            Self::ToggleSidebar => "ctrl-shift-l",
            Self::FocusMode => "f11",
            Self::LargerText => "ctrl-=",
            // The second one is the key.
            Self::SmallerText => "ctrl--",
            Self::UsualText => "ctrl-0",
            Self::Settings => "ctrl-,",
            Self::Palette => "ctrl-shift-k",
        }
    }

    /// Other keys that do the same. The number pad has a plus too, and on a French keyboard the key
    /// of the 0 is an `à` without Shift.
    pub fn more_keys(self) -> &'static [&'static str] {
        match self {
            Self::LargerText => &["ctrl-+"],
            Self::UsualText => &["ctrl-à"],
            _ => &[],
        }
    }

    /// The keys as people write them, such as `Ctrl+Shift+T`.
    pub fn shown_keys(self) -> String {
        let keys = self.keys();
        let (mods, key) = match keys.strip_suffix("--") {
            Some(mods) => (mods, "-"),
            None => keys.rsplit_once('-').unwrap_or(("", keys)),
        };
        let mods = mods.split('-').filter(|name| !name.is_empty());
        let names = mods.chain([key]).map(|name| {
            let mut letters = name.chars();
            let first = letters.next().map(|first| first.to_ascii_uppercase());
            first.into_iter().chain(letters).collect::<String>()
        });
        names.collect::<Vec<_>>().join("+")
    }
}

/// The places of the texts that fit what the user typed, the best first. Each typed word must be
/// in the text. Texts that fit equally well keep their order.
pub fn search<T: AsRef<str>>(typed: &str, texts: &[T]) -> Vec<usize> {
    let typed = typed.to_lowercase();
    let words: Vec<&str> = typed.split_whitespace().collect();
    let mut found: Vec<(usize, usize)> = texts
        .iter()
        .enumerate()
        .filter_map(|(place, text)| Some((distance(&words, text.as_ref())?, place)))
        .collect();
    found.sort_unstable();
    found.into_iter().map(|(_, place)| place).collect()
}

/// Lower is better: a word at the start of the text, then at the start of one of its words, then
/// inside a word. `None` when a word is missing.
fn distance(words: &[&str], text: &str) -> Option<usize> {
    let text = text.to_lowercase();
    let mut sum = 0;
    for word in words {
        let mut best = None;
        for (at, _) in text.match_indices(word) {
            let is_start = !text[..at].ends_with(char::is_alphanumeric);
            let rank = match (at, is_start) {
                (0, _) => 0,
                (_, true) => 1,
                (_, false) => 2,
            };
            best = Some(best.map_or(rank, |best: usize| best.min(rank)));
        }
        sum += best?;
    }
    Some(sum)
}
