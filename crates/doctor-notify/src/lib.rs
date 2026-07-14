//! Rate-limited, injectable notifications with no network dependency.

use doctor_core::{FindingCode, Severity};
use std::collections::HashMap;
use std::time::{Duration, Instant};

pub trait NotificationSink {
    fn send(&mut self, title: &str, body: &str);
}

#[derive(Debug)]
pub struct CooldownNotifier<S> {
    sink: S,
    cooldown: Duration,
    last_sent: HashMap<FindingCode, Instant>,
}

impl<S: NotificationSink> CooldownNotifier<S> {
    #[must_use]
    pub fn new(sink: S, cooldown: Duration) -> Self {
        Self {
            sink,
            cooldown,
            last_sent: HashMap::new(),
        }
    }

    pub fn notify(&mut self, code: FindingCode, severity: Severity, message: &str) -> bool {
        if severity < Severity::Warning {
            return false;
        }
        let now = Instant::now();
        if self
            .last_sent
            .get(&code)
            .is_some_and(|last| now.duration_since(*last) < self.cooldown)
        {
            return false;
        }
        self.sink.send("Codex Log Doctor", message);
        self.last_sent.insert(code, now);
        true
    }
}

#[derive(Debug, Default)]
pub struct ConsoleSink;

impl NotificationSink for ConsoleSink {
    fn send(&mut self, title: &str, body: &str) {
        eprintln!("{title}: {body}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Default)]
    struct Counter(usize);
    impl NotificationSink for Counter {
        fn send(&mut self, _title: &str, _body: &str) {
            self.0 += 1;
        }
    }

    #[test]
    fn respects_severity_and_cooldown() {
        let mut notifier = CooldownNotifier::new(Counter::default(), Duration::from_secs(60));
        assert!(!notifier.notify(FindingCode::WalGrowth, Severity::Info, "info"));
        assert!(notifier.notify(FindingCode::WalGrowth, Severity::Warning, "warning"));
        assert!(!notifier.notify(FindingCode::WalGrowth, Severity::Critical, "again"));
    }
}
