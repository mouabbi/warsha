//! JSON files with a version, which are never lost by a crash, a mistake or an older app
//! (SPEC.md, section 9).
//!
//! These functions wait for the disk, so call them away from the interface thread.

use std::fs::{self, File, TryLockError};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// How many versions [`DocumentFile::save_and_keep_older`] keeps beside the current one.
pub const OLDER_VERSIONS: u8 = 3;

/// How long another running copy of the app may take to save the same file.
const LOCK_WAIT: Duration = Duration::from_secs(1);

pub trait Document: Serialize + DeserializeOwned + Default {
    /// Raise it when older apps could misread the file, and add the step to [`Self::migrate`].
    /// A new value with a default needs no new version.
    const VERSION: u32;

    /// Changes the content from version `from` to the next one.
    fn migrate(from: u32, content: Value) -> Value {
        let _ = from;
        content
    }

    /// Corrects small faults, or refuses content that makes no sense, with the reason.
    fn tidy(&mut self) -> Result<(), String> {
        Ok(())
    }
}

/// Why the content of a file is not used. The app starts without it and tells the user.
#[derive(Debug)]
pub enum Problem {
    /// The file makes no sense. It stays until the next save, and also as a copy. With
    /// `recovered`, an older version was used instead of the defaults.
    Damaged {
        reason: String,
        copy: PathBuf,
        recovered: bool,
    },
    /// The file is gone, and an older version was used.
    Missing,
    /// A newer app wrote the file. Nothing is saved over it.
    Newer { version: u32 },
    /// The file cannot be read or copied. Nothing is saved over it.
    Unreadable(io::Error),
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Damaged {
                reason,
                copy,
                recovered,
            } => {
                let used = if *recovered {
                    "An older version is used"
                } else {
                    "The defaults are used"
                };
                let copy = copy.display();
                write!(
                    f,
                    "The file makes no sense ({reason}). {used}, and {copy} keeps it."
                )
            }
            Self::Missing => write!(f, "The file is gone. An older version is used."),
            Self::Newer { version } => write!(
                f,
                "A newer app wrote the file (version {version}). Nothing is saved over it."
            ),
            Self::Unreadable(error) => {
                write!(
                    f,
                    "The file cannot be read ({error}). Nothing is saved over it."
                )
            }
        }
    }
}

#[derive(Debug)]
pub enum SaveError {
    /// The file holds something that this app cannot read, such as the settings of a newer
    /// version, so it is not replaced.
    NotReplaced,
    /// Somebody else changed the file. Load it again, and repeat the change of the user.
    Changed,
    /// The content is saved, but the version before it could not be kept.
    OlderNotKept(io::Error),
    Io(io::Error),
}

impl From<io::Error> for SaveError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl std::fmt::Display for SaveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotReplaced => {
                write!(
                    f,
                    "the file holds something this version cannot read, so it was kept"
                )
            }
            Self::Changed => write!(f, "another program changed the file"),
            Self::OlderNotKept(error) => write!(f, "the older version was not kept: {error}"),
            Self::Io(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for SaveError {}

#[derive(Debug)]
pub struct Loaded<D> {
    pub content: D,
    pub problem: Option<Problem>,
    pub file: DocumentFile,
}

/// The place where a document is saved.
#[derive(Debug)]
pub struct DocumentFile {
    path: PathBuf,
    /// What we last read or wrote there.
    known: Option<Vec<u8>>,
    read_only: bool,
}

/// Reads a document. A missing file gives the defaults, without a problem.
pub fn load<D: Document>(path: impl Into<PathBuf>) -> Loaded<D> {
    let path = path.into();
    let read = patiently(|| fs::read(&path));
    let (content, problem) = match &read {
        Ok(bytes) => match parse::<D>(bytes) {
            Ok(content) => (content, None),
            Err(ParseError::Newer(version)) => (D::default(), Some(Problem::Newer { version })),
            Err(ParseError::Damaged(reason)) => {
                let kept = keep_copy(&path, "damaged", bytes);
                match (newest_older::<D>(&path), kept) {
                    (Ok(older), Ok(copy)) => {
                        let recovered = older.is_some();
                        let problem = Problem::Damaged {
                            reason,
                            copy,
                            recovered,
                        };
                        (older.unwrap_or_default(), Some(problem))
                    }
                    // Without a copy, nothing may replace the damaged file.
                    (Ok(older), Err(error)) => {
                        (older.unwrap_or_default(), Some(Problem::Unreadable(error)))
                    }
                    (Err(problem), _) => (D::default(), Some(problem)),
                }
            }
        },
        Err(error) if is_missing(error) => match newest_older::<D>(&path) {
            Ok(Some(older)) => (older, Some(Problem::Missing)),
            Ok(None) => (D::default(), None),
            Err(problem) => (D::default(), Some(problem)),
        },
        Err(error) => (D::default(), Some(Problem::Unreadable(error.kind().into()))),
    };
    let read_only = matches!(
        problem,
        Some(Problem::Newer { .. } | Problem::Unreadable(_))
    );
    Loaded {
        content,
        problem,
        file: DocumentFile {
            path,
            known: read.ok(),
            read_only,
        },
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum ParseError {
    Damaged(String),
    Newer(u32),
}

/// Reads the bytes of a file, and migrates older versions.
pub fn parse<D: Document>(bytes: &[u8]) -> Result<D, ParseError> {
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
    content.tidy().map_err(ParseError::Damaged)?;
    Ok(content)
}

/// The place of an older version: 1 is the one before the current file.
fn older(path: &Path, n: u8) -> PathBuf {
    with_suffix(path, &format!(".older-{n}"))
}

/// The newest older version that makes sense. One that is newer than the app, or that cannot be
/// read while no good one is there, is a problem: the app must not start empty and push out what
/// it did not understand.
fn newest_older<D: Document>(path: &Path) -> Result<Option<D>, Problem> {
    let mut unreadable = None;
    for n in 1..=OLDER_VERSIONS {
        match patiently(|| fs::read(older(path, n))) {
            Ok(bytes) => match parse(&bytes) {
                Ok(content) => return Ok(Some(content)),
                Err(ParseError::Newer(version)) => return Err(Problem::Newer { version }),
                Err(ParseError::Damaged(_)) => {}
            },
            Err(error) if is_missing(&error) => {}
            Err(error) => unreadable = Some(error),
        }
    }
    unreadable.map_or(Ok(None), |error| Err(Problem::Unreadable(error)))
}

/// Whether there is no such file. On Windows, Rust also says "not found" for a network drive
/// that does not answer, and then a file may well be there.
fn is_missing(error: &io::Error) -> bool {
    // ERROR_FILE_NOT_FOUND and ERROR_PATH_NOT_FOUND. On Linux, 2 is ENOENT.
    error.kind() == io::ErrorKind::NotFound && matches!(error.raw_os_error(), None | Some(2 | 3))
}

/// Copies content beside its file. The same content is copied only once.
fn keep_copy(path: &Path, name: &str, bytes: &[u8]) -> io::Result<PathBuf> {
    for n in 1..=99 {
        let copy = with_suffix(path, &format!(".{name}-{n}"));
        match fs::read(&copy) {
            Ok(earlier) if earlier == bytes => return Ok(copy),
            Ok(_) => {}
            Err(error) if is_missing(&error) => {
                if let Err(error) = write_through(&copy, bytes) {
                    // A cut copy helps nobody, and many of them would use up the numbers.
                    let _ = fs::remove_file(&copy);
                    return Err(error);
                }
                return Ok(copy);
            }
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::other("too many copies of this file"))
}

/// Writes a file and waits until the disk has it. Otherwise a power cut could leave an empty
/// file under the name that it gets next.
fn write_through(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = patiently(|| File::create(path))?;
    file.write_all(bytes)?;
    file.sync_all()
}

fn has_no_locks(error: &io::Error) -> bool {
    // ERROR_INVALID_FUNCTION and ERROR_NOT_SUPPORTED, which Rust does not call "unsupported".
    let code = cfg!(windows) && matches!(error.raw_os_error(), Some(1 | 50));
    code || error.kind() == io::ErrorKind::Unsupported
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

/// Tries again for a third of a second. On Windows, a virus scanner or a backup program can
/// hold a file for a moment.
fn patiently<T>(mut attempt: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    let mut wait = Duration::from_millis(10);
    loop {
        match attempt() {
            Err(error)
                if error.kind() != io::ErrorKind::NotFound && wait < Duration::from_millis(200) =>
            {
                std::thread::sleep(wait);
                wait *= 2;
            }
            result => return result,
        }
    }
}

impl DocumentFile {
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Whether saving is refused, because the file holds something this app cannot read.
    pub fn is_read_only(&self) -> bool {
        self.read_only
    }

    /// Replaces the file in one step: after a crash, it holds either the old content or the new.
    /// Changes that a person made to the file meanwhile are not lost: see [`SaveError::Changed`].
    pub fn save<D: Document>(&mut self, content: &D) -> Result<(), SaveError> {
        self.replace(content, false)
    }

    /// Like [`Self::save`] for a file that people do not edit: it replaces changes from outside,
    /// and keeps the last [`OLDER_VERSIONS`] contents. [`load`] uses them when the file is
    /// damaged or gone. Saving the same content again does nothing.
    pub fn save_and_keep_older<D: Document>(&mut self, content: &D) -> Result<(), SaveError> {
        self.replace(content, true)
    }

    fn replace<D: Document>(&mut self, content: &D, keep_older: bool) -> Result<(), SaveError> {
        #[derive(Serialize)]
        struct WithVersion<'a, D> {
            version: u32,
            #[serde(flatten)]
            content: &'a D,
        }
        if self.read_only {
            return Err(SaveError::NotReplaced);
        }
        let mut json = serde_json::to_vec_pretty(&WithVersion {
            version: D::VERSION,
            content,
        })
        .map_err(io::Error::from)?;
        json.push(b'\n');
        if let Some(folder) = self.path.parent() {
            fs::create_dir_all(folder)?;
        }
        let _lock = self.lock()?;
        let current = match patiently(|| fs::read(&self.path)) {
            Ok(bytes) => Some(bytes),
            Err(error) if is_missing(&error) => None,
            Err(error) => return Err(error.into()),
        };
        if current.as_ref() == Some(&json) {
            self.known = current;
            return Ok(());
        }
        // Another version of the app may have written the file since we loaded it.
        let good = match current.as_deref().map(parse::<D>) {
            Some(Err(ParseError::Newer(_))) => {
                self.read_only = true;
                return Err(SaveError::NotReplaced);
            }
            Some(Ok(_)) => current.as_deref(),
            Some(Err(ParseError::Damaged(_))) | None => None,
        };
        if !keep_older && current.is_some() && current != self.known {
            return Err(SaveError::Changed);
        }
        if let (None, Some(found)) = (&self.known, &current) {
            // It was not there when we loaded. The older versions would soon lose it.
            keep_copy(&self.path, "found", found)?;
        }
        let new = with_suffix(&self.path, ".new");
        write_through(&new, &json)?;
        // Only now, when the disk had room for the new content.
        let older = match good {
            Some(bytes) if keep_older => self.keep_older(bytes),
            _ => Ok(()),
        };
        patiently(|| fs::rename(&new, &self.path))?;
        self.known = Some(json);
        older.map_err(SaveError::OlderNotKept)
    }

    fn keep_older(&self, current: &[u8]) -> io::Result<()> {
        let first = older(&self.path, 1);
        if fs::read(&first).is_ok_and(|bytes| bytes == current) {
            // An earlier try came this far. Moving again would push the older ones out.
            return Ok(());
        }
        // The disk may be full. Nothing moves before the copy is complete.
        let copy = with_suffix(&self.path, ".older-new");
        let kept = write_through(&copy, current).and_then(|()| self.rotate(&copy));
        if kept.is_err() {
            let _ = fs::remove_file(&copy);
        }
        kept
    }

    /// Makes `new` the first older version, and the last one goes.
    fn rotate(&self, new: &Path) -> io::Result<()> {
        for n in (1..OLDER_VERSIONS).rev() {
            let (from, to) = (older(&self.path, n), older(&self.path, n + 1));
            match patiently(|| fs::rename(&from, &to)) {
                Err(error) if !is_missing(&error) => return Err(error),
                _ => {}
            }
        }
        patiently(|| fs::rename(new, older(&self.path, 1)))
    }

    /// Makes other running copies of the app wait. The lock ends with the returned file.
    fn lock(&self) -> io::Result<Option<File>> {
        let path = with_suffix(&self.path, ".lock");
        let open = || {
            File::options()
                .create(true)
                .truncate(false)
                .write(true)
                .open(&path)
        };
        let file = patiently(open)?;
        let start = Instant::now();
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(Some(file)),
                Err(TryLockError::WouldBlock) if start.elapsed() < LOCK_WAIT => {
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(TryLockError::WouldBlock) => return Err(io::ErrorKind::WouldBlock.into()),
                // Some network drives have no locks. Saving matters more.
                Err(TryLockError::Error(error)) if has_no_locks(&error) => {
                    return Ok(None);
                }
                Err(TryLockError::Error(error)) => return Err(error),
            }
        }
    }
}
