//! Rules of the app that need no window: layouts, projects, status, restore, settings and themes.

pub mod activity;
pub mod agents;
pub mod changes;
pub mod commands;
pub mod document;
pub mod edits;
pub mod history;
pub mod hosts;
pub mod layout;
pub mod paths;
pub mod place;
pub mod saver;
pub mod settings;
pub mod spaces;
pub mod theme;
pub mod titles;
pub mod workspace;

/// The product name shown to users. Everything the running app shows or creates takes it from
/// here. Crate names, the program file and the documents are separate.
pub const APP_NAME: &str = "Warsha";

#[cfg(test)]
mod tests {
    use super::APP_NAME;

    #[test]
    fn app_name_is_a_safe_folder_name() {
        assert!(!APP_NAME.is_empty());
        assert!(APP_NAME.chars().all(|c| c.is_ascii_alphanumeric()));
    }
}
