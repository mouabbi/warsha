//! Saves changes to a file that people also edit by hand, away from the interface thread.

use std::io;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::document::{Document, DocumentFile, Loaded, Problem, SaveError, load};

/// Changes that come within this time are written together.
const WAIT: Duration = Duration::from_millis(300);
/// After an error, the same changes are tried again.
const RETRY: Duration = Duration::from_secs(5);

/// One change of the user. It can run again, on what another program wrote meanwhile.
type Edit<D> = Box<dyn Fn(&mut D) + Send>;

/// Dropping it writes the last changes first.
#[derive(Debug)]
pub struct Edits<D> {
    edits: Option<Sender<Edit<D>>>,
    thread: Option<JoinHandle<()>>,
}

impl<D: Document + Send + 'static> Edits<D> {
    /// `content` is what `file` holds. `report` runs on the saving thread, with a sentence for
    /// the user. The same trouble again is not reported until a save has worked.
    pub fn new(
        content: D,
        file: DocumentFile,
        report: impl FnMut(String) + Send + 'static,
    ) -> io::Result<Self> {
        let (edits, receiver) = mpsc::channel();
        let state = State {
            content,
            file,
            report,
            last: None,
        };
        let thread = std::thread::Builder::new()
            .name("settings".into())
            .spawn(move || state.run(&receiver))?;
        Ok(Self {
            edits: Some(edits),
            thread: Some(thread),
        })
    }

    /// Never waits.
    pub fn change(&self, edit: impl Fn(&mut D) + Send + 'static) {
        if let Some(edits) = &self.edits {
            // The thread only ends after `edits` is dropped.
            let _ = edits.send(Box::new(edit));
        }
    }
}

impl<D> Drop for Edits<D> {
    fn drop(&mut self) {
        drop(self.edits.take());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct State<D, R> {
    content: D,
    file: DocumentFile,
    report: R,
    /// The trouble that was reported last.
    last: Option<String>,
}

impl<D: Document, R: FnMut(String)> State<D, R> {
    fn run(mut self, receiver: &Receiver<Edit<D>>) {
        while let Ok(first) = receiver.recv() {
            let mut edits = vec![first];
            let mut wait = WAIT;
            loop {
                let is_open = collect(receiver, &mut edits, wait);
                if self.save(&edits) {
                    break;
                }
                if !is_open {
                    return;
                }
                wait = RETRY;
            }
        }
    }

    /// Whether nothing is left to do for these changes.
    fn save(&mut self, edits: &[Edit<D>]) -> bool {
        self.apply(edits);
        let mut result = self.file.save(&self.content);
        if matches!(result, Err(SaveError::Changed)) {
            self.take_changes_from_outside();
            self.apply(edits);
            result = self.file.save(&self.content);
        }
        match result {
            Ok(()) => {
                self.last = None;
                true
            }
            Err(error) => {
                // Trying again does not help when the file must not be replaced.
                let is_final = matches!(error, SaveError::NotReplaced);
                let next = if is_final {
                    "They last until the app ends."
                } else {
                    "The app keeps trying."
                };
                self.tell(format!(
                    "Your changes to the settings could not be saved: {error}. {next}"
                ));
                is_final
            }
        }
    }

    fn apply(&mut self, edits: &[Edit<D>]) {
        for edit in edits {
            edit(&mut self.content);
        }
    }

    fn take_changes_from_outside(&mut self) {
        let Loaded {
            content,
            problem,
            file,
        } = load::<D>(self.file.path());
        self.file = file;
        match problem {
            None => self.content = content,
            // What we have is better than the defaults.
            Some(Problem::Damaged { reason, copy, .. }) => self.tell(format!(
                "The settings file was changed and makes no sense ({reason}). The settings from \
                 before are used, and the changed file is kept as {}.",
                copy.display()
            )),
            // Saving says why the file is not replaced.
            Some(Problem::Missing | Problem::Newer { .. } | Problem::Unreadable(_)) => {}
        }
    }

    fn tell(&mut self, trouble: String) {
        if self.last.as_ref() != Some(&trouble) {
            self.last = Some(trouble.clone());
            (self.report)(trouble);
        }
    }
}

/// Waits for more changes. Returns whether more can come.
fn collect<D>(receiver: &Receiver<Edit<D>>, edits: &mut Vec<Edit<D>>, wait: Duration) -> bool {
    let mut end = Instant::now() + wait;
    loop {
        match receiver.recv_timeout(end.saturating_duration_since(Instant::now())) {
            Ok(edit) => {
                edits.push(edit);
                // A new change also ends the long wait after an error.
                end = end.min(Instant::now() + WAIT);
            }
            Err(RecvTimeoutError::Timeout) => return true,
            Err(RecvTimeoutError::Disconnected) => return false,
        }
    }
}
