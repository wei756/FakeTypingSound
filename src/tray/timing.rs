//! The tray only queues playback deadlines. No keys or input timestamps.
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

const MIN_MS: u64 = 12;
const MAX_MS: u64 = 82;
const CAPACITY: usize = 16;

pub(super) struct Timing {
    pending: VecDeque<Instant>,
    resume_at: Option<Instant>,
    rng: fastrand::Rng,
}

impl Timing {
    pub(super) fn new() -> Self {
        Self {
            pending: VecDeque::with_capacity(CAPACITY),
            resume_at: None,
            rng: fastrand::Rng::new(),
        }
    }

    pub(super) fn clear(&mut self) {
        self.pending.clear();
        self.resume_at = None;
    }

    pub(super) fn push(&mut self, now: Instant) {
        if self.pending.len() == CAPACITY {
            return;
        }
        let mut due = now + Duration::from_millis(self.rng.u64(MIN_MS..=MAX_MS));
        if let Some(&last) = self.pending.back() {
            // Keep a small, variable separation between close strikes. A chord
            // can use smaller gaps so the delay never builds up during a run.
            let gap = Duration::from_millis(self.rng.u64(16..=26))
                .min(Duration::from_millis(MAX_MS - MIN_MS) / self.pending.len() as u32);
            let latest = now + Duration::from_millis(MAX_MS);
            due = due.max(last + gap).min(latest);
            if last + gap > latest {
                // Pull only the crowded tail forward. The gap bound keeps any
                // adjusted deadline at least MIN_MS after its original press.
                let mut ceiling = latest;
                for earlier in self.pending.iter_mut().rev() {
                    ceiling -= gap;
                    if *earlier <= ceiling {
                        break;
                    }
                    *earlier = ceiling;
                }
            }
        }
        self.pending.push_back(due);
    }

    fn next(&self) -> Option<Instant> {
        let first = *self.pending.front()?;
        Some(self.resume_at.map_or(first, |resume| first.max(resume)))
    }

    pub(super) fn wait_ms(&self, now: Instant) -> Option<u32> {
        let wait = self.next()?.saturating_duration_since(now);
        Some(wait.as_nanos().div_ceil(1_000_000) as u32)
    }

    pub(super) fn pop_due(&mut self, now: Instant) -> bool {
        // Discard stale sounds after sleep or a blocked desktop.
        while self
            .pending
            .front()
            .is_some_and(|t| now.saturating_duration_since(*t) > Duration::from_millis(250))
        {
            self.pending.pop_front();
        }
        if self.next().is_none_or(|due| due > now) {
            return false;
        }
        self.pending.pop_front();
        // Avoid delivering a late batch in a single audio callback.
        self.resume_at = (!self.pending.is_empty()).then(|| now + Duration::from_millis(MIN_MS));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Timing {
        Timing {
            rng: fastrand::Rng::with_seed(1729),
            ..Timing::new()
        }
    }

    #[test]
    fn regular_input_changes_rhythm_without_drift() {
        let start = Instant::now();
        for interval in [33u64, 65, 100, 170] {
            let mut timing = fixture();
            let mut output = Vec::new();
            for i in 0..200 {
                let now = start + Duration::from_millis(i * interval);
                while let Some(due) = timing.next().filter(|t| *t <= now) {
                    assert!(timing.pop_due(due));
                    output.push(due);
                }
                timing.push(now);
            }
            while let Some(due) = timing.next() {
                assert!(timing.pop_due(due));
                output.push(due);
            }
            assert_eq!(output.len(), 200);
            for (i, &time) in output.iter().enumerate() {
                let input = start + Duration::from_millis(i as u64 * interval);
                assert!(
                    (Duration::from_millis(MIN_MS)..=Duration::from_millis(MAX_MS))
                        .contains(&(time - input))
                );
            }
            let gaps: Vec<_> = output
                .windows(2)
                .map(|pair| (pair[1] - pair[0]).as_millis() as u64)
                .collect();
            assert!(gaps.iter().all(|&gap| gap >= MIN_MS));
            assert!(gaps.iter().any(|&gap| gap + 10 < interval));
            assert!(gaps.iter().any(|&gap| gap > interval + 10));
            println!(
                "Input {interval} ms, first ten output intervals (ms) {:?}",
                &gaps[..10]
            );
        }
    }

    #[test]
    fn simultaneous_presses_stay_ordered_and_bounded_even_after_a_late_wake() {
        let mut timing = fixture();
        let now = Instant::now();
        for _ in 0..100 {
            timing.push(now);
        }
        assert_eq!(timing.pending.len(), CAPACITY);
        assert!(timing.pending.iter().is_sorted());
        assert!(timing.pending[0] >= now + Duration::from_millis(MIN_MS));
        assert!(timing.pending[CAPACITY - 1] <= now + Duration::from_millis(MAX_MS));
        let mut wake = now + Duration::from_millis(90);
        for _ in 0..CAPACITY {
            assert!(timing.pop_due(wake));
            assert!(!timing.pop_due(wake));
            wake += Duration::from_millis(MIN_MS);
        }
        assert_eq!(timing.wait_ms(wake), None);
    }

    #[test]
    fn wait_rounds_up_and_cancellation_and_sleep_leave_no_pending_sound() {
        let now = Instant::now();
        let mut timing = fixture();
        timing.push(now);
        let before = timing.next().unwrap() - Duration::from_micros(200);
        assert_eq!(timing.wait_ms(before), Some(1));
        assert!(!timing.pop_due(before));
        timing.clear();
        assert_eq!(timing.wait_ms(now), None);
        assert!(!timing.pop_due(now + Duration::from_millis(100)));
        timing.push(now);
        assert!(!timing.pop_due(now + Duration::from_secs(2)));
        assert_eq!(timing.wait_ms(now + Duration::from_secs(2)), None);
    }
}
