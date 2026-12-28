//! What runs in a terminal.

use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Clone, Debug, Default)]
pub struct Program {
    /// A path, or a name to find in PATH.
    pub program: String,
    pub arguments: Vec<String>,
    /// `None` is the folder of the app.
    pub folder: Option<PathBuf>,
    /// Added to the environment of the app.
    pub environment: HashMap<String, String>,
}
