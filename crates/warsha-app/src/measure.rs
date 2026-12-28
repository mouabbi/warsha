//! Times for `scripts/bench.ps1`. Off unless `WARSHA_MEASURE` names the file for the result.
//!
//! A time ends when the app has given its picture to GPUI. What the graphics card and the screen
//! add is not in it.

use std::path::PathBuf;
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

static MEASURE: LazyLock<Option<Mutex<Measure>>> = LazyLock::new(|| {
    let file = std::env::var_os("WARSHA_MEASURE")?.into();
    Some(Mutex::new(Measure {
        file,
        ..Measure::default()
    }))
});

#[derive(Default)]
struct Measure {
    file: PathBuf,
    /// Milliseconds since 1970, to compare with the start time that Windows knows.
    first_picture: Option<u128>,
    pictures: u32,
    /// Without the first picture, which also looks for the fonts and starts the shell.
    longest_drawing: Duration,
    /// Since when output waits for its picture.
    waiting: Option<Instant>,
    longest_wait: Duration,
    /// What the app needed to send the last key.
    key: Option<Duration>,
    keys: Vec<Duration>,
    has_ended: bool,
}

fn measure() -> Option<MutexGuard<'static, Measure>> {
    let measure = MEASURE.as_ref()?;
    Some(measure.lock().unwrap_or_else(PoisonError::into_inner))
}

/// Whether a script measures this run.
pub fn is_on() -> bool {
    MEASURE.is_some()
}

/// A key was pressed at this moment, and is now sent.
pub fn key(pressed: Instant) {
    if let Some(mut measure) = measure() {
        measure.key = Some(pressed.elapsed());
    }
}

pub fn output() {
    if let Some(mut measure) = measure() {
        measure.waiting.get_or_insert_with(Instant::now);
    }
}

/// The program ended. The next picture is the last one that counts.
pub fn ended() {
    output();
    if let Some(mut measure) = measure() {
        measure.has_ended = true;
    }
}

/// A picture is complete. The work on it began at this moment.
pub fn painted(began: Instant) {
    let Some(mut measure) = measure() else {
        return;
    };
    let is_first = measure.first_picture.is_none();
    if is_first {
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        measure.first_picture = Some(now.unwrap_or_default().as_millis());
    } else {
        measure.longest_drawing = measure.longest_drawing.max(began.elapsed());
    }
    measure.pictures += 1;
    // Output that came during the drawing waits for the next picture, and counts from there.
    if let Some(since) = measure.waiting.take_if(|since| *since <= began) {
        let wait = since.elapsed();
        measure.longest_wait = measure.longest_wait.max(wait);
        if let Some(sending) = measure.key.take() {
            measure.keys.push(sending + wait);
        }
    }
    if is_first || measure.has_ended {
        measure.has_ended = false;
        measure.write();
    }
}

impl Measure {
    fn write(&self) {
        let milliseconds = |time: Duration| time.as_secs_f64() * 1000.0;
        let keys: Vec<_> = self
            .keys
            .iter()
            .map(|key| format!("{:.3}", milliseconds(*key)))
            .collect();
        let text = format!(
            "{{\"first_picture\": {}, \"pictures\": {}, \"longest_drawing_ms\": {:.3}, \"longest_wait_ms\": {:.3}, \"keys_ms\": [{}]}}\n",
            self.first_picture.unwrap_or_default(),
            self.pictures,
            milliseconds(self.longest_drawing),
            milliseconds(self.longest_wait),
            keys.join(", "),
        );
        // The script waits for the whole file, so it appears at once.
        let draft = self.file.with_extension("draft");
        let written =
            std::fs::write(&draft, text).and_then(|()| std::fs::rename(&draft, &self.file));
        if let Err(error) = written {
            eprintln!("The times could not be saved: {error}");
        }
    }
}
