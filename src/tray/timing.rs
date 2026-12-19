//! The tray only queues playback deadlines. No keys or input timestamps.
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

const MIN_MS: u64 = 12;
const MAX_MS: u64 = 82;
const FOLLOW_UP_MIN_MS: u64 = 55;
const FOLLOW_UP_MAX_MS: u64 = 125;
const CAPACITY: usize = 16;

pub(super) struct Timing {
    pending: VecDeque<Instant>,
    follow_ups: VecDeque<Instant>,
    resume_at: Option<Instant>,
    rng: fastrand::Rng,
}

impl Timing {
    pub(super) fn new() -> Self {
        Self {
            pending: VecDeque::with_capacity(CAPACITY),
            follow_ups: VecDeque::with_capacity(2 * CAPACITY),
            resume_at: None,
            rng: fastrand::Rng::new(),
        }
    }

    pub(super) fn clear(&mut self) {
        self.pending.clear();
        self.follow_ups.clear();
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

    fn schedule_follow_ups(&mut self, now: Instant) {
        let mut due = now;
        let count = self.rng.usize(1..=3);
        for _ in 1..count {
            if self.follow_ups.len() == 2 * CAPACITY {
                break;
            }
            due += Duration::from_millis(self.rng.u64(FOLLOW_UP_MIN_MS..=FOLLOW_UP_MAX_MS));
            let index = self.follow_ups.partition_point(|&t| t <= due);
            self.follow_ups.insert(index, due);
        }
    }

    fn next(&self) -> Option<Instant> {
        // Reserve space for the first strike of a new press, even if another
        // key's follow-up would otherwise play just before it.
        let ready = |&due: &Instant| self.resume_at.map_or(due, |resume| due.max(resume));
        let press = self.pending.front().map(ready);
        let extra = self.follow_ups.front().map(ready);
        match (press, extra) {
            (Some(p), Some(e)) if e + Duration::from_millis(MIN_MS) <= p => Some(e),
            _ => press.or(extra),
        }
    }

    pub(super) fn wait_ms(&self, now: Instant) -> Option<u32> {
        let wait = self.next()?.saturating_duration_since(now);
        Some(wait.as_nanos().div_ceil(1_000_000) as u32)
    }

    pub(super) fn pop_due(&mut self, now: Instant) -> bool {
        // Discard stale sounds after sleep or a blocked desktop.
        for queue in [&mut self.pending, &mut self.follow_ups] {
            while queue
                .front()
                .is_some_and(|t| now.saturating_duration_since(*t) > Duration::from_millis(250))
            {
                queue.pop_front();
            }
        }
        if self.next().is_none_or(|due| due > now) {
            return false;
        }
        if self.pending.front().is_some_and(|&t| t <= now) {
            self.pending.pop_front();
            // Only the first strike starts a group. Extras never spawn more.
            self.schedule_follow_ups(now);
        } else if self
            .pending
            .front()
            .is_some_and(|&t| t < now + Duration::from_millis(MIN_MS))
        {
            // Waking late can close a gap that was available at scheduling time.
            self.resume_at = self.pending.front().copied();
            return false;
        } else {
            self.follow_ups.pop_front();
        }
        // Avoid delivering a late batch in a single audio callback.
        self.resume_at = Some(now + Duration::from_millis(MIN_MS));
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
    fn single_press_plays_one_to_three_separate_strikes() {
        let mut timing = fixture();
        let start = Instant::now();
        let mut counts = [0; 3];
        for i in 0..300 {
            let input = start + Duration::from_secs(i);
            timing.push(input);
            let mut previous = input;
            let mut count = 0;
            while let Some(due) = timing.next() {
                let delay = (due - previous).as_millis() as u64;
                let expected = if count == 0 {
                    MIN_MS..=MAX_MS
                } else {
                    FOLLOW_UP_MIN_MS..=FOLLOW_UP_MAX_MS
                };
                assert!(expected.contains(&delay));
                assert!(timing.pop_due(due));
                previous = due;
                count += 1;
                assert!(count <= 3);
            }
            assert!(count >= 1);
            counts[count - 1] += 1;
        }
        assert!(counts.iter().all(|&n| n > 0));
    }

    #[test]
    fn late_follow_up_never_delays_a_new_press() {
        let mut timing = fixture();
        let now = Instant::now();
        let press = now + Duration::from_millis(20);
        timing.follow_ups.push_back(now);
        timing.pending.push_back(press);
        assert!(!timing.pop_due(now + Duration::from_millis(15)));
        assert_eq!(timing.next(), Some(press));
        assert!(timing.pop_due(press));
        assert!(timing.pending.is_empty());
        assert_eq!(timing.next(), Some(press + Duration::from_millis(MIN_MS)));
    }

    #[test]
    fn pending_follow_ups_can_be_cancelled_or_expire() {
        let mut timing = fixture();
        let now = Instant::now();
        timing.follow_ups.push_back(now);
        timing.clear();
        assert_eq!(timing.wait_ms(now), None);
        timing.follow_ups.push_back(now);
        assert!(!timing.pop_due(now + Duration::from_secs(2)));
        assert!(timing.follow_ups.is_empty());
    }

    #[test]
    fn regular_input_changes_rhythm_without_drift() {
        let start = Instant::now();
        for interval in [33u64, 65, 100, 170] {
            let mut timing = fixture();
            let mut output = Vec::new();
            let mut previous = None;
            let mut play = |timing: &mut Timing, due: Instant| {
                let pending = timing.pending.len();
                assert!(timing.pop_due(due));
                if let Some(last) = previous {
                    assert!(due.duration_since(last) >= Duration::from_millis(MIN_MS));
                }
                previous = Some(due);
                if timing.pending.len() < pending {
                    output.push(due);
                }
            };
            for i in 0..200 {
                let now = start + Duration::from_millis(i * interval);
                while let Some(due) = timing.next().filter(|t| *t <= now) {
                    play(&mut timing, due);
                }
                timing.push(now);
            }
            while let Some(due) = timing.next() {
                play(&mut timing, due);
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
        assert!(timing.pending.is_empty());
        assert!(timing.follow_ups.iter().is_sorted());
        let extras = timing.follow_ups.len();
        assert!(extras <= 2 * CAPACITY);
        for _ in 0..extras {
            assert!(timing.pop_due(timing.next().unwrap()));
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
