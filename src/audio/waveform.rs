//! Short signed peak envelopes for the recording screen.
use rtrb::{Consumer, RingBuffer};

const COLUMNS_PER_SECOND: usize = 120;
const WIDTH: usize = 3 * COLUMNS_PER_SECOND;
type Peaks = (f32, f32);

#[derive(Clone, Copy)]
pub struct Waveform {
    pub columns: [Peaks; WIDTH],
    pub len: usize,
}

impl Default for Waveform {
    fn default() -> Self {
        Self {
            columns: [(0., 0.); WIDTH],
            len: 0,
        }
    }
}

pub(super) struct Reader(Consumer<Peaks>);

pub(super) fn channel(rate: u32, seconds: usize) -> (impl FnMut(&f32), Reader) {
    // A whole take fits even if the window stops painting temporarily.
    let (mut tx, rx) = RingBuffer::new(seconds * COLUMNS_PER_SECOND);
    let mut clock = 0;
    let mut peaks: Peaks = (0., 0.);
    let observe = move |&sample: &f32| {
        peaks.0 = peaks.0.min(sample);
        peaks.1 = peaks.1.max(sample);
        // Carry fractional boundaries across callbacks, e.g. at 44.1 kHz.
        clock += COLUMNS_PER_SECOND as u32;
        if clock >= rate {
            clock -= rate;
            let _ = tx.push(peaks);
            peaks = (0., 0.);
        }
    };
    (observe, Reader(rx))
}

impl Reader {
    pub(super) fn drain(&mut self, history: &mut Waveform) {
        let available = self.0.slots();
        if available == 0 {
            return;
        }
        let count = available.min(WIDTH);
        for _ in count..available {
            let _ = self.0.pop();
        }
        history.columns.rotate_left(count);
        let _ = self
            .0
            .pop_partial_slice(&mut history.columns[WIDTH - count..]);
        history.len = WIDTH.min(history.len + count);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_brief_strike_arrives_on_the_right_and_moves_left_without_changing_samples() {
        let (mut observe, mut reader) = channel(48000, 5);
        let mut history = Waveform::default();
        let mut samples = vec![0.; 400];
        samples[3] = -0.6;
        samples[399] = 0.8;
        let captured: Vec<_> = samples.iter().copied().inspect(&mut observe).collect();
        assert_eq!(captured, samples);
        reader.drain(&mut history);
        assert_eq!(history.len, 1);
        assert_eq!(history.columns[WIDTH - 1], (-0.6, 0.8));
        for _ in 0..2000 {
            observe(&0.);
        }
        reader.drain(&mut history);
        assert_eq!(history.columns[WIDTH - 6], (-0.6, 0.8));
        assert_eq!(history.columns[WIDTH - 1], (0., 0.));
    }

    #[test]
    fn three_seconds_stay_visible_after_a_delayed_refresh_at_any_rate() {
        for rate in [8000, 44100, 48000, 192000] {
            let (mut observe, mut reader) = channel(rate, 5);
            let mut history = Waveform::default();
            for second in 1..=5 {
                for _ in 0..rate {
                    observe(&(second as f32 / 5.));
                }
            }
            reader.drain(&mut history);
            assert_eq!(history.len, WIDTH);
            for (index, &peaks) in history.columns.iter().enumerate() {
                assert_eq!(peaks, (0., (3 + index / COLUMNS_PER_SECOND) as f32 / 5.));
            }
        }
    }
}
