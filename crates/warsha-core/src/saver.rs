//! Saves a document soon after it changes, away from the interface thread.

use std::io;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::document::{Document, DocumentFile, SaveError};

/// How long to wait for more changes after the first one. It leaves time to write within the
/// second that SPEC.md section 7 allows.
const WAIT: Duration = Duration::from_millis(400);

/// How long to wait after an error. Each further error doubles it.
const RETRY: Duration = Duration::from_secs(1);
const LONGEST_RETRY: Duration = Duration::from_secs(30);

/// Dropping it writes the last change first.
#[derive(Debug)]
pub struct Saver<D> {
    changes: Option<Sender<D>>,
    thread: Option<JoinHandle<()>>,
}

impl<D: Document + Send + 'static> Saver<D> {
    /// `on_error` runs on the saving thread. After an error, the content is tried again until it
    /// is saved. Of errors that follow each other, only the first is reported.
    pub fn new(
        file: DocumentFile,
        on_error: impl FnMut(SaveError) + Send + 'static,
    ) -> io::Result<Self> {
        let (changes, receiver) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("saver".into())
            .spawn(move || run(file, &receiver, on_error))?;
        Ok(Self {
            changes: Some(changes),
            thread: Some(thread),
        })
    }

    /// Never waits. Of several changes in a short time, only the last is written.
    pub fn save(&self, content: D) {
        if let Some(changes) = &self.changes {
            // The thread only ends after `changes` is dropped.
            let _ = changes.send(content);
        }
    }
}

impl<D> Drop for Saver<D> {
    fn drop(&mut self) {
        drop(self.changes.take());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn run<D: Document>(
    mut file: DocumentFile,
    changes: &Receiver<D>,
    mut on_error: impl FnMut(SaveError),
) {
    // Whether the last try had an error, and whether the last save kept no older version.
    let (mut failing, mut not_kept) = (false, false);
    // The app ends when `changes` is closed. Everything until then is written before.
    while let Ok(mut content) = changes.recv() {
        let mut wait = WAIT;
        let mut retry = RETRY;
        loop {
            let open = collect(changes, &mut content, wait);
            match file.save_and_keep_older(&content) {
                Ok(()) => (failing, not_kept) = (false, false),
                Err(error @ SaveError::OlderNotKept(_)) => {
                    failing = false;
                    if !std::mem::replace(&mut not_kept, true) {
                        on_error(error);
                    }
                }
                Err(error) => {
                    if !std::mem::replace(&mut failing, true) {
                        on_error(error);
                    }
                }
            }
            if !failing {
                break;
            }
            if !open {
                return;
            }
            wait = retry;
            retry = (retry * 2).min(LONGEST_RETRY);
        }
    }
}

/// Waits, and keeps the last change that comes meanwhile. Returns whether more can come.
fn collect<D>(changes: &Receiver<D>, content: &mut D, wait: Duration) -> bool {
    let mut end = Instant::now() + wait;
    loop {
        match changes.recv_timeout(end.saturating_duration_since(Instant::now())) {
            Ok(newer) => {
                *content = newer;
                // Counted from the first change, so that steady changes cannot put off the
                // writing. After an error, a change also ends a long wait.
                end = end.min(Instant::now() + WAIT);
            }
            Err(RecvTimeoutError::Timeout) => return true,
            Err(RecvTimeoutError::Disconnected) => return false,
        }
    }
}
