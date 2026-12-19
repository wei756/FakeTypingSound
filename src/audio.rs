use crate::{
    denoise,
    sound::{Bank, Mixer, RECORD_SECS},
};
use anyhow::{Context, Result, bail, ensure};
use cpal::{
    BufferSize, Device, ErrorKind, FromSample, SampleFormat, SizedSample, Stream, StreamConfig,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};

mod monitor;
mod waveform;
pub use monitor::Monitor;
pub use waveform::Waveform;

const QUIET_SECS: usize = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Quiet,
    Typing,
}

impl Phase {
    pub const COUNTDOWN: u8 = 3;

    pub fn duration(self) -> usize {
        match self {
            Self::Quiet => QUIET_SECS,
            Self::Typing => RECORD_SECS,
        }
    }
}

pub struct Input {
    pub id: String,
    pub label: String,
    device: Device,
}

pub fn inputs() -> Result<Vec<Input>> {
    let host = cpal::default_host();
    let default_id = host.default_input_device().and_then(|d| d.id().ok());
    let mut inputs = Vec::new();
    for device in host.input_devices()? {
        let Ok(id) = device.id() else { continue };
        let Ok(desc) = device.description() else {
            continue;
        };
        let label = if Some(&id) == default_id.as_ref() {
            format!("{}  (기본)", desc.name())
        } else {
            desc.name().to_owned()
        };
        inputs.push(Input {
            id: id.to_string(),
            label,
            device,
        });
    }
    if let Some(default_id) = default_id {
        let default_id = default_id.to_string();
        inputs.sort_by_key(|d| d.id != default_id);
    }
    Ok(inputs)
}

fn watch_errors(flag: Arc<AtomicBool>) -> impl FnMut(cpal::Error) + Send + 'static {
    move |err| {
        if !matches!(
            err.kind(),
            ErrorKind::Xrun | ErrorKind::RealtimeDenied | ErrorKind::DeviceChanged
        ) {
            flag.store(true, Relaxed);
        }
    }
}

fn mono_frames<T: SizedSample>(input: &[T], channels: usize) -> impl Iterator<Item = f32> + '_
where
    f32: FromSample<T>,
{
    input.chunks_exact(channels).map(move |frame| {
        let mono = frame.iter().map(|s| s.to_sample::<f32>()).sum::<f32>() / channels as f32;
        if mono.is_finite() {
            mono.clamp(-1., 1.)
        } else {
            0.
        }
    })
}

impl Input {
    fn format(&self) -> Result<cpal::SupportedStreamConfig> {
        let format = self.device.default_input_config()?;
        ensure!(
            format.channels() > 0 && (8000..=192000).contains(&format.sample_rate()),
            "지원하지 않는 마이크 형식입니다."
        );
        Ok(format)
    }

    fn stream(
        &self,
        format: &cpal::SupportedStreamConfig,
        failed: &Arc<AtomicBool>,
        mut receive: impl FnMut(&mut dyn Iterator<Item = f32>) + Send + 'static,
    ) -> Result<Stream> {
        let config = format.config();
        let channels = config.channels as usize;
        let errors = watch_errors(failed.clone());
        macro_rules! stream {
            ($ty:ty) => {
                self.device.build_input_stream(
                    config,
                    move |s: &[$ty], _| receive(&mut mono_frames(s, channels)),
                    errors,
                    None,
                )?
            };
        }
        Ok(match format.sample_format() {
            SampleFormat::F32 => stream!(f32),
            SampleFormat::I16 => stream!(i16),
            SampleFormat::I24 => stream!(cpal::I24),
            SampleFormat::I32 => stream!(i32),
            SampleFormat::U16 => stream!(u16),
            SampleFormat::F64 => stream!(f64),
            _ => bail!("지원하지 않는 마이크 형식입니다."),
        })
    }
}

fn mono_output(
    rate: u32,
    failed: &Arc<AtomicBool>,
    mut render: impl FnMut(&mut [f32]) + Send + 'static,
) -> Result<Stream> {
    let device = cpal::default_host()
        .default_output_device()
        .context("기본 출력 장치가 없습니다.")?;
    // WASAPI shared mode routes one mono channel to the speaker layout.
    let config = StreamConfig {
        channels: 1,
        sample_rate: rate,
        buffer_size: BufferSize::Default,
    };
    Ok(device.build_output_stream(
        config,
        move |dst: &mut [f32], _| render(dst),
        watch_errors(failed.clone()),
        None,
    )?)
}

#[derive(Default)]
struct Take {
    samples: Mutex<Vec<f32>>,
    frames: AtomicU32,
    peak: AtomicU32,
}

impl Take {
    fn append(&self, input: impl Iterator<Item = f32>, limit: usize) {
        // The UI never locks the sample buffer while recording.
        let Ok(mut samples) = self.samples.lock() else {
            return;
        };
        let mut peak = 0.0_f32;
        for mono in input.take(limit - samples.len()) {
            peak = peak.max(mono.abs());
            samples.push(mono);
        }
        self.frames.store(samples.len() as u32, Relaxed);
        self.peak.fetch_max(peak.to_bits(), Relaxed);
    }
}

pub struct Capture {
    stream: Stream,
    take: Arc<Take>,
    waveform: waveform::Reader,
    rate: u32,
    phase: Phase,
    failed: Arc<AtomicBool>,
    started: Instant,
}

// Each pass owns a separate stream. The microphone is closed while the user
// reads the instructions and decides when to start the second countdown.
pub struct Recording {
    samples: Vec<f32>,
    rate: u32,
}

impl Recording {
    pub fn process(self, typing: Self) -> Result<Bank> {
        ensure!(
            self.rate == typing.rate,
            "마이크의 샘플레이트가 바뀌었습니다. 처음부터 다시 녹음해 주세요."
        );
        ensure!(
            self.samples.len() == self.rate as usize * QUIET_SECS,
            "묵음 녹음이 중단되었습니다. 다시 녹음해 주세요."
        );
        ensure!(
            typing.samples.len() == self.rate as usize * RECORD_SECS,
            "타건음 녹음이 중단되었습니다. 다시 녹음해 주세요."
        );
        let filtered = denoise::reduce(&self.samples, &typing.samples, self.rate)
            .context("배경 소음을 처리할 수 없습니다. 다시 녹음해 주세요.")?;
        Bank::extract(filtered, self.rate)
    }
}

impl Capture {
    pub fn start(input: &Input, phase: Phase) -> Result<Self> {
        let format = input.format()?;
        let rate = format.sample_rate();
        let limit = rate as usize * phase.duration();
        let take = Arc::new(Take {
            samples: Mutex::new(Vec::with_capacity(limit)),
            ..Default::default()
        });
        let data = take.clone();
        let failed = Arc::new(AtomicBool::new(false));
        let (mut observe, waveform) = waveform::channel(rate, phase.duration());
        let stream = input.stream(&format, &failed, move |frames| {
            data.append(frames.inspect(&mut observe), limit)
        })?;
        stream.play()?;
        Ok(Self {
            stream,
            take,
            waveform,
            rate,
            phase,
            failed,
            started: Instant::now(),
        })
    }

    pub fn update_waveform(&mut self, history: &mut Waveform) {
        self.waveform.drain(history);
    }

    pub fn remaining(&self) -> (usize, f32) {
        let total = self.phase.duration() * self.rate as usize;
        let left = total.saturating_sub(self.take.frames.load(Relaxed) as usize);
        (
            left.div_ceil(self.rate as usize),
            left as f32 / total as f32,
        )
    }

    pub fn peak(&self) -> f32 {
        f32::from_bits(self.take.peak.swap(0, Relaxed))
    }

    pub fn failed(&self) -> bool {
        self.failed.load(Relaxed)
            || self.started.elapsed() > Duration::from_secs(self.phase.duration() as u64 + 2)
    }

    pub fn finish(self) -> Recording {
        drop(self.stream);
        let samples = std::mem::take(&mut *self.take.samples.lock().unwrap());
        Recording {
            samples,
            rate: self.rate,
        }
    }
}

#[derive(Default)]
struct Control {
    pending: AtomicU8,
    volume: AtomicU8,
}

pub struct Player {
    stream: Stream,
    control: Arc<Control>,
    failed: Arc<AtomicBool>,
    playing: bool,
}

impl Player {
    pub fn open(bank: Arc<Bank>, volume: u8) -> Result<Self> {
        let control = Arc::new(Control::default());
        control.volume.store(volume, Relaxed);
        let events = control.clone();
        let failed = Arc::new(AtomicBool::new(false));
        let rate = bank.rate;
        let mut mixer = Mixer::new(bank, volume);
        let stream = mono_output(rate, &failed, move |dst| {
            for _ in 0..events.pending.swap(0, Relaxed) {
                mixer.strike();
            }
            mixer.render(dst, events.volume.load(Relaxed));
        })?;
        Ok(Self {
            stream,
            control,
            failed,
            playing: false,
        })
    }

    pub fn set_volume(&self, volume: u8) {
        self.control.volume.store(volume, Relaxed);
    }

    pub fn failed(&self) -> bool {
        self.failed.load(Relaxed)
    }

    pub fn strike(&mut self) -> Result<()> {
        ensure!(!self.failed(), "출력 장치를 다시 연결해 주세요.");
        let _ = self
            .control
            .pending
            .try_update(Relaxed, Relaxed, |n| Some((n + 1).min(16)));
        if !self.playing {
            self.stream.play()?;
            self.playing = true;
        }
        Ok(())
    }

    pub fn pause(&mut self) {
        if self.playing {
            if self.stream.pause().is_err() {
                self.failed.store(true, Relaxed);
            }
            self.playing = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TAKE_SECS: usize = QUIET_SECS + RECORD_SECS;

    fn process_fixture(mut samples: Vec<f32>, rate: usize) -> Result<Bank> {
        let typing = samples.split_off((rate * QUIET_SECS).min(samples.len()));
        let rate = rate as u32;
        Recording { samples, rate }.process(Recording {
            samples: typing,
            rate,
        })
    }

    #[test]
    fn separate_passes_have_distinct_timers_and_require_matching_rates() {
        assert_eq!((Phase::COUNTDOWN, Phase::Quiet.duration()), (3, 5));
        assert_eq!((Phase::COUNTDOWN, Phase::Typing.duration()), (3, 8));
        let quiet = Recording {
            samples: vec![0.; 48000 * QUIET_SECS],
            rate: 48000,
        };
        let typing = Recording {
            samples: vec![0.; 44100 * RECORD_SECS],
            rate: 44100,
        };
        assert!(
            quiet
                .process(typing)
                .unwrap_err()
                .to_string()
                .contains("샘플레이트")
        );
    }

    #[test]
    fn noisy_stereo_take_survives_save_and_mono_playback() {
        let rate = 48000;
        let take = Take::default();
        let mut rng = fastrand::Rng::with_seed(725);
        let mut data = Vec::new();
        for frame in 0..TAKE_SECS * rate {
            let t = (frame % (rate / 2)) as f32 / rate as f32;
            let tone = if frame >= QUIET_SECS * rate {
                (t * 7400.).sin() * (-t * 105.).exp() * 0.45
            } else {
                0.
            };
            let noise = (rng.f32() - 0.5) * 0.003;
            data.extend([tone + noise, 0.5 * tone + noise]);
        }
        for chunk in data.chunks(960) {
            take.append(mono_frames(chunk, 2), rate * TAKE_SECS);
        }
        let bank = process_fixture(take.samples.into_inner().unwrap(), rate).unwrap();
        // The first attack is in the short noise baseline interval.
        assert_eq!(bank.clips.len(), 15);
        let restored = Arc::new(Bank::decode(&bank.encode()).unwrap());
        let mut mixer = Mixer::new(restored, 80);
        let mut out = vec![0.; rate / 2];
        mixer.strike();
        mixer.render(&mut out, 80);
        assert!(out.iter().any(|x| x.abs() > 0.25));
        assert!(out[rate / 4..].iter().all(|x| *x == 0.));
    }

    #[test]
    fn filtered_clip_tails_remain_quieter_after_normalization_and_save() {
        let rate = 48000usize;
        let mut rng = fastrand::Rng::with_seed(67);
        let mut samples: Vec<_> = (0..TAKE_SECS * rate)
            .map(|n| {
                let phase = std::f32::consts::TAU * (n % rate) as f32 / rate as f32;
                0.012 * (180. * phase).sin() + 0.025 * (rng.f32() - 0.5)
            })
            .collect();
        // No strikes during either interval.
        assert!(process_fixture(samples.clone(), rate).is_err());
        let typing = &mut samples[QUIET_SECS * rate..];
        for part in typing.chunks_exact_mut(rate / 2) {
            for (i, s) in part[rate / 4..].iter_mut().enumerate().take(rate / 10) {
                let t = i as f32 / rate as f32;
                *s += 0.35 * (-100. * t).exp() * (10500. * t).sin();
            }
        }
        let original = Bank::extract(typing.to_vec(), rate as u32).unwrap();
        let filtered = process_fixture(samples, rate).unwrap();
        let restored = Bank::decode(&filtered.encode()).unwrap();
        assert_eq!(restored.clips.len(), 16);
        assert_eq!(restored.clips.len(), original.clips.len());
        let tail_power = |bank: &Bank| -> f32 {
            bank.clips
                .iter()
                .flat_map(|s| &s[rate * 13 / 100..rate * 17 / 100])
                .map(|s| s * s)
                .sum()
        };
        let reduction = 10.0 * (tail_power(&original) / tail_power(&restored)).log10();
        println!("Noise reduction after saving normalized clips: {reduction:.1} dB");
        assert!(reduction > 10.);
    }

    #[test]
    fn rejects_incomplete_quiet_pass_and_no_keystrokes() {
        let rate = 48000;
        for frames in [rate, rate * QUIET_SECS, rate * TAKE_SECS] {
            let mut samples = vec![0.; frames];
            // Loud events in the reference must not be saved as strikes.
            for i in 1..=4 {
                samples[i * rate / 5] = 0.75;
            }
            assert!(process_fixture(samples, rate).is_err());
        }
    }

    #[test]
    fn capture_downmix_meter_and_cap() {
        let take = Take::default();
        take.append(mono_frames(&[0.2f32, 0.6, 0.3, -0.3, 1., 1.], 2), 2);
        assert_eq!(*take.samples.lock().unwrap(), vec![0.4, 0.]);
        assert_eq!(f32::from_bits(take.peak.load(Relaxed)), 0.4);
        assert_eq!(take.frames.load(Relaxed), 2);
    }
}
