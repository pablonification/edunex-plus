//! The app's own log (`src/engine/app-log.ts`, ADR 0014): what it did in the last hour, so a problem report
//! says what led up to it. In memory only, 300 entries at most; a report takes it scrubbed.

use crate::clock::{Clock, Millis};
use crate::errors::EngineError;
use edunex_core::models::{LogEntry, LogLevel};
use std::sync::{Arc, Mutex};

/// As long as a report looks back.
const KEEP_MS: Millis = 60 * 60_000;
const MAX_ENTRIES: usize = 300;
const MAX_MESSAGE: usize = 500;
const MAX_AREA: usize = 40;

type ErrorWatcher = Box<dyn Fn(&str) + Send + Sync>;

pub struct AppLog {
    clock: Arc<dyn Clock>,
    kept: Mutex<Vec<LogEntry>>,
    error_watchers: Mutex<Vec<ErrorWatcher>>,
}

/// One line, at most `max` UTF-16 units as JS counts them (whitespace runs as one space, an ellipsis when cut).
fn cut(text: &str, max: usize) -> String {
    let one = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.encode_utf16().count() <= max {
        return one;
    }
    let units: Vec<u16> = one.encode_utf16().take(max - 1).collect();
    format!("{}…", String::from_utf16_lossy(&units))
}

impl AppLog {
    pub fn new(clock: Arc<dyn Clock>) -> Self {
        Self {
            clock,
            kept: Mutex::default(),
            error_watchers: Mutex::default(),
        }
    }

    /// What happened, in a line: `area` is what it's about ("six.bills", "sign-in", "window").
    pub fn add(&self, level: LogLevel, area: &str, message: &str) {
        {
            let mut kept = self.kept.lock().expect("log");
            kept.push(LogEntry {
                at: self.clock.now() as f64,
                level,
                area: cut(area, MAX_AREA),
                message: cut(message, MAX_MESSAGE),
            });
            self.drop_old(&mut kept);
        }
        if level == LogLevel::Error {
            for watcher in self.error_watchers.lock().expect("watchers").iter() {
                watcher(area);
            }
        }
    }

    /// Told the area of every error as it's logged, never its message (usage data counts them, ADR 0016).
    pub fn on_error(&self, watcher: impl Fn(&str) + Send + Sync + 'static) {
        self.error_watchers
            .lock()
            .expect("watchers")
            .push(Box::new(watcher));
    }

    /// Signing out, or another Student's data arriving: what the app did for the last one isn't this one's.
    pub fn clear(&self) {
        self.kept.lock().expect("log").clear();
    }

    /// The last hour, the oldest first.
    pub fn entries(&self) -> Vec<LogEntry> {
        let mut kept = self.kept.lock().expect("log");
        self.drop_old(&mut kept);
        kept.clone()
    }

    fn drop_old(&self, kept: &mut Vec<LogEntry>) {
        let since = (self.clock.now() - KEEP_MS) as f64;
        let mut old = 0;
        while old < kept.len() && (kept[old].at < since || kept.len() - old > MAX_ENTRIES) {
            old += 1;
        }
        kept.drain(..old);
    }
}

/// An error as a line of the log: its kind, then its message. Never a stack.
pub fn error_line(error: &EngineError) -> String {
    format!("{:?}: {}", error.kind, error.message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::FakeClock;

    #[test]
    fn keeps_the_last_hour_and_at_most_300_lines_each_one_line_and_short() {
        let clock = FakeClock::new(0);
        let log = AppLog::new(Arc::new(clock.clone()));
        log.add(LogLevel::Info, "six.bills", "first\n  line");
        assert_eq!(log.entries()[0].message, "first line");
        clock.advance(KEEP_MS + 1);
        log.add(LogLevel::Warn, &"a".repeat(50), &"x".repeat(600));
        let entries = log.entries();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].area.encode_utf16().count(), MAX_AREA);
        assert!(entries[0].message.ends_with('…'));
        for _ in 0..400 {
            log.add(LogLevel::Info, "x", "y");
        }
        assert_eq!(log.entries().len(), MAX_ENTRIES);
        let errors = Arc::new(Mutex::new(Vec::new()));
        let seen = errors.clone();
        log.on_error(move |area| seen.lock().unwrap().push(area.to_string()));
        log.add(LogLevel::Error, "six.krs", "VendorChanged: x");
        assert_eq!(*errors.lock().unwrap(), ["six.krs"]);
    }
}
