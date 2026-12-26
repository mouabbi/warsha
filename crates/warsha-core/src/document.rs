//! JSON files with a version, which are never lost by a crash, a mistake or an older app
//! (SPEC.md, section 9).
//!
//! These functions wait for the disk, so call them away from the interface thread.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub trait Document: Serialize + DeserializeOwned + Default {
    /// Raise it when older apps could misread the file, and add the step to [`Self::migrate`].
    /// A new value with a default needs no new version.
    const VERSION: u32;

    /// Changes the content from version `from` to the next one.
    fn migrate(from: u32, content: Value) -> Value {
        let _ = from;
        content
    }

    /// Corrects values that a person may have written out of range.
    fn tidy(&mut self) {}
}

/// Why the content of a file is not used. The app starts with defaults and tells the user.
#[derive(Debug)]
pub enum Problem {
    /// The file made no sense, and is now at `moved_to`.
    Damaged { reason: String, moved_to: PathBuf },
    /// A newer app wrote the file. It is left as it is, and nothing is saved over it.
    Newer { version: u32 },
    /// The file cannot be read or moved. It is left as it is, and nothing is saved over it.
    Unreadable(io::Error),
}

#[derive(Debug)]
pub struct Loaded<D> {
    pub content: D,
    pub problem: Option<Problem>,
    pub file: DocumentFile,
}

/// The place where a document is saved.
#[derive(Clone, Debug)]
pub struct DocumentFile {
    path: PathBuf,
    read_only: bool,
}

/// Reads a document. A missing file gives the defaults, without a problem.
pub fn load<D: Document>(path: impl Into<PathBuf>) -> Loaded<D> {
    let path = path.into();
    let (content, problem) = match fs::read(&path) {
        Ok(bytes) => match parse::<D>(&bytes) {
            Ok(content) => (content, None),
            Err(ParseError::Newer(version)) => (D::default(), Some(Problem::Newer { version })),
            Err(ParseError::Damaged(reason)) => {
                let problem = match move_aside(&path) {
                    Ok(moved_to) => Problem::Damaged { reason, moved_to },
                    Err(error) => Problem::Unreadable(error),
                };
                (D::default(), Some(problem))
            }
        },
        Err(error) if error.kind() == io::ErrorKind::NotFound => (D::default(), None),
        Err(error) => (D::default(), Some(Problem::Unreadable(error))),
    };
    let read_only = matches!(
        problem,
        Some(Problem::Newer { .. } | Problem::Unreadable(_))
    );
    Loaded {
        content,
        problem,
        file: DocumentFile { path, read_only },
    }
}

enum ParseError {
    Damaged(String),
    Newer(u32),
}

fn parse<D: Document>(bytes: &[u8]) -> Result<D, ParseError> {
    #[derive(Deserialize)]
    struct OnlyVersion {
        version: u32,
    }
    let damaged = |error: serde_json::Error| ParseError::Damaged(error.to_string());
    // Some Windows editors put this mark at the start of a file.
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    let mut content: Value = serde_json::from_slice(bytes).map_err(damaged)?;
    let OnlyVersion { version } = OnlyVersion::deserialize(&content).map_err(damaged)?;
    if version > D::VERSION {
        return Err(ParseError::Newer(version));
    }
    if let Some(fields) = content.as_object_mut() {
        fields.remove("version");
    }
    for from in version..D::VERSION {
        content = D::migrate(from, content);
    }
    let mut content: D = serde_json::from_value(content).map_err(damaged)?;
    content.tidy();
    Ok(content)
}

/// Gives a damaged file a free name beside its own.
fn move_aside(path: &Path) -> io::Result<PathBuf> {
    for n in 1..=99 {
        let aside = with_suffix(path, &format!(".damaged-{n}"));
        if !aside.try_exists()? {
            fs::rename(path, &aside)?;
            return Ok(aside);
        }
    }
    Err(io::Error::other("too many damaged copies of this file"))
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

impl DocumentFile {
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Whether [`Self::save`] refuses, because the file holds something this app cannot read.
    pub fn is_read_only(&self) -> bool {
        self.read_only
    }

    /// Replaces the file in one step: after a crash, it holds either the old content or the new.
    pub fn save<D: Document>(&self, content: &D) -> io::Result<()> {
        #[derive(Serialize)]
        struct WithVersion<'a, D> {
            version: u32,
            #[serde(flatten)]
            content: &'a D,
        }
        if self.read_only {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "the file holds something this version cannot read, so it is not replaced",
            ));
        }
        let mut json = serde_json::to_vec_pretty(&WithVersion {
            version: D::VERSION,
            content,
        })?;
        json.push(b'\n');
        if let Some(folder) = self.path.parent() {
            fs::create_dir_all(folder)?;
        }
        let new = with_suffix(&self.path, ".new");
        let mut file = File::create(&new)?;
        file.write_all(&json)?;
        // Without this, a power cut could leave an empty file under the final name.
        file.sync_all()?;
        drop(file);
        fs::rename(&new, &self.path)
    }
}
