//! A short live microphone check. Neither the recorder nor the sample bank is involved.
use super::{Input, mono_output};
use anyhow::{Context, Result};
use cpal::{Stream, traits::StreamTrait};
use rtrb::{Consumer, Producer, RingBuffer};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};

const LIMIT: Duration = Duration::from_secs(10);
const GAIN: f32 = 0.5;

pub struct Monitor {
    _input: Stream,
    _output: Stream,
    peak: Arc<AtomicU32>,
    failed: Arc<AtomicBool>,
    started: Instant,
}

impl Monitor {
    pub fn start(input: &Input) -> Result<Self> {
        let mic_error = "마이크를 열 수 없습니다. 연결 상태와 Windows 마이크 권한을 확인해 주세요.";
        let out_error = "기본 출력 장치를 열 수 없습니다. Windows 소리 설정을 확인해 주세요.";
        let format = input.format().context(mic_error)?;
        let rate = format.sample_rate();
        let (mut tx, mut output) = pipe(rate);
        let failed = Arc::new(AtomicBool::new(false));
        let peak = Arc::new(AtomicU32::new(0));
        let meter = peak.clone();
        let speaker =
            mono_output(rate, &failed, move |dst| output.render(dst)).context(out_error)?;
        let started = Instant::now();
        let mic = input
            .stream(&format, &failed, move |frames| {
                // Stop forwarding even if the settings window stops responding.
                if started.elapsed() < LIMIT {
                    meter.fetch_max(forward(&mut tx, frames).to_bits(), Relaxed);
                }
            })
            .context(mic_error)?;
        speaker.play().context(out_error)?;
        mic.play().context(mic_error)?;
        Ok(Self {
            _input: mic,
            _output: speaker,
            peak,
            failed,
            started,
        })
    }

    pub fn remaining(&self) -> usize {
        LIMIT
            .as_secs()
            .saturating_sub(self.started.elapsed().as_secs()) as usize
    }

    pub fn peak(&self) -> f32 {
        f32::from_bits(self.peak.swap(0, Relaxed))
    }

    pub fn failed(&self) -> bool {
        self.failed.load(Relaxed)
    }
}

// Independent WASAPI callbacks must never wait on each other. Buffer at most
// 125 ms of mono samples and prime 20 ms before playback to absorb jitter.
fn pipe(rate: u32) -> (Producer<f32>, Output) {
    let (tx, rx) = RingBuffer::new(rate as usize / 8);
    (
        tx,
        Output {
            rx,
            preroll: rate as usize / 50,
            playing: false,
        },
    )
}

fn forward(tx: &mut Producer<f32>, frames: impl Iterator<Item = f32>) -> f32 {
    let mut peak = 0.0f32;
    for sample in frames {
        peak = peak.max(sample.abs());
        let _ = tx.push(sample * GAIN);
    }
    peak
}

struct Output {
    rx: Consumer<f32>,
    preroll: usize,
    playing: bool,
}

impl Output {
    fn render(&mut self, dst: &mut [f32]) {
        if !self.playing && self.rx.slots() < self.preroll {
            dst.fill(0.);
            return;
        }
        let (_, empty) = self.rx.pop_partial_slice(dst);
        self.playing = empty.is_empty();
        empty.fill(0.);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::mono_frames;

    #[test]
    fn monitor_plays_the_selected_signal_and_meters_before_attenuation() {
        let (mut tx, mut output) = pipe(48000);
        let block = [0.25f32, 0.75, -1., -0.5].repeat(240);
        let mut dst = [1.; 480];
        for _ in 0..2 {
            assert_eq!(forward(&mut tx, mono_frames(&block, 2)), 0.75);
            output.render(&mut dst);
        }
        assert_eq!(dst, [0.25, -0.375].repeat(240).as_slice());
        output.render(&mut dst);
        assert_eq!(dst, [0.25, -0.375].repeat(240).as_slice());
        output.render(&mut dst);
        assert!(dst.iter().all(|s| *s == 0.));
    }

    #[test]
    fn monitor_buffers_are_bounded_and_never_replay_previous_input() {
        let (mut tx, mut output) = pipe(8000);
        let mut dst = [1.; 1024];
        forward(&mut tx, std::iter::repeat_n(0.25, 80));
        output.render(&mut dst);
        assert_eq!(dst, [0.; 1024]);
        forward(&mut tx, std::iter::repeat_n(0.5, 5000));
        output.render(&mut dst);
        assert_eq!(dst[..80], [0.125; 80]);
        assert_eq!(dst[80..1000], [0.25; 920]);
        assert_eq!(dst[1000..], [0.; 24]);
        let (_, mut new_output) = pipe(8000);
        new_output.render(&mut dst);
        assert_eq!(dst, [0.; 1024]);
    }
}
