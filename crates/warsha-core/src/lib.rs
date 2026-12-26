//! Rules of the app that need no window: layouts, projects, status, restore, settings and themes.

/// The product name. Windows, folders and messages take it from here, so that a rename is one
/// change.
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
