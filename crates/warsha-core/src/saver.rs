//! Saves a document soon after it changes, away from the interface thread.

use std::io;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::document::{Document, DocumentFile};

/// How long to wait for more changes after the first one. It leaves time to write within the
/// second that SPEC.md section 7 allows.
const WAIT: Duration = Duration::from_millis(400);

/// Dropping it writes the last change first.
#[derive(Debug)]
pub struct Saver<D> {
    changes: Option<Sender<D>>,
    thread: Option<JoinHandle<()>>,
}

impl<D: Document + Send + 'static> Saver<D> {
    /// `on_error` runs on the saving thread. After an error, the content is tried again with the
    /// next change and at the end.
    pub fn new(
        file: DocumentFile,
        on_error: impl FnMut(io::Error) + Send + 'static,
    ) -> io::Result<Self> {
        let (changes, receiver) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("saver".into())
            .spawn(move || run(&file, &receiver, on_error))?;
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
    file: &DocumentFile,
    changes: &Receiver<D>,
    mut on_error: impl FnMut(io::Error),
) {
    let mut unsaved = None;
    let mut open = true;
    while open {
        match changes.recv() {
            Ok(content) => unsaved = Some(content),
            Err(_) => open = false,
        }
        // Counted from the first change, so that steady changes cannot put off the writing.
        let end = Instant::now() + WAIT;
        while open {
            match changes.recv_timeout(end.saturating_duration_since(Instant::now())) {
                Ok(content) => unsaved = Some(content),
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => open = false,
            }
        }
        if let Some(content) = &unsaved {
            match file.save_and_keep_older(content) {
                Ok(()) => unsaved = None,
                Err(error) => on_error(error),
            }
        }
    }
}
