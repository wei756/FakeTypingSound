//! Mono strike extraction and a bounded, allocation-free polyphonic mixer.
use anyhow::{Result, ensure};
use std::sync::Arc;

pub const RECORD_SECS: usize = 8;
const MAX_CLIPS: usize = 32;
const TAIL_MS: usize = 210;
const VOICES: usize = 16;

#[derive(Debug)]
pub struct Bank {
    pub rate: u32,
    pub clips: Vec<Vec<f32>>,
}

fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0_f32, |m, s| m.max(s.abs()))
}

impl Bank {
    pub fn extract(mut samples: Vec<f32>, rate: u32) -> Result<Self> {
        ensure!(
            (8000..=192000).contains(&rate),
            "지원하지 않는 녹음 주파수입니다."
        );
        let ms = |n: usize| rate as usize * n / 1000;
        ensure!(samples.len() > ms(700), "조금 더 길게 녹음해 주세요.");

        // DC blocker and high pass to suppress desk rumble.
        let pole = (-std::f32::consts::TAU * 85.0 / rate as f32).exp();
        let (mut prev, mut out) = (0., 0.);
        for s in &mut samples {
            out = *s - prev + pole * out;
            prev = *s;
            *s = out;
        }
        // Ignore the initial click. Estimate the noise floor across the take so
        // a loud click or an early keystroke cannot set the threshold alone.
        let step = ms(4);
        let levels: Vec<_> = samples.chunks(step).map(peak).collect();
        let mut sorted = levels.clone();
        sorted.sort_unstable_by(f32::total_cmp);
        let floor = sorted[sorted.len() / 3];
        let gate = (floor * 3.2)
            .max(sorted[sorted.len() * 98 / 100] * 0.10)
            .max(0.001);
        let mut starts = Vec::new();
        let mut i = ms(280) / step;
        while i + ms(60) / step < levels.len() && starts.len() < MAX_CLIPS {
            let before = peak(&levels[i - 8..i - 1]);
            let attack = peak(&levels[i..i + 4]);
            if levels[i] >= gate && attack > before * 1.8 {
                starts.push((i * step).saturating_sub(ms(7)));
                // Keep the bottom-out and key return in one sample.
                i += ms(185) / step;
            } else {
                i += 1;
            }
        }
        ensure!(
            starts.len() >= 3,
            "타건음이 부족해요. 마이크 가까이에서 3번 이상 천천히 눌러 주세요."
        );
        let mut clips = Vec::with_capacity(starts.len());
        for (idx, &start) in starts.iter().enumerate() {
            let next = starts.get(idx + 1).copied().unwrap_or(samples.len());
            let end = next.min(start + ms(TAIL_MS));
            let mut clip = samples[start..end].to_vec();
            let gain = (0.77 / peak(&clip)).min(100.);
            for (n, s) in clip.iter_mut().enumerate() {
                let fade_in = (n as f32 / ms(4) as f32).min(1.);
                let fade_out = ((end - start - 1 - n) as f32 / ms(24) as f32).min(1.);
                *s *= fade_in * fade_out * gain;
            }
            clips.push(clip);
        }
        Ok(Self { rate, clips })
    }

    // Persist just the individual mono PCM16 clips. Never write the raw take.
    pub fn encode(&self) -> Vec<u8> {
        let mut bytes = b"FTS1".to_vec();
        bytes.extend(self.rate.to_le_bytes());
        for clip in &self.clips {
            bytes.extend((clip.len() as u32).to_le_bytes());
            for s in clip {
                bytes.extend(((s * 32767.).round() as i16).to_le_bytes());
            }
        }
        bytes
    }

    pub fn decode(mut data: &[u8]) -> Result<Self> {
        let invalid = "저장된 타건음을 읽을 수 없습니다. 다시 녹음해 주세요.";
        ensure!(data.starts_with(b"FTS1") && data.len() >= 8, invalid);
        let rate = u32::from_le_bytes(data[4..8].try_into()?);
        ensure!((8000..=192000).contains(&rate), invalid);
        data = &data[8..];
        let mut clips = Vec::new();
        while !data.is_empty() {
            ensure!(data.len() >= 4 && clips.len() < MAX_CLIPS, invalid);
            let n = u32::from_le_bytes(data[..4].try_into()?) as usize;
            ensure!(
                (2..=rate as usize * TAIL_MS / 1000).contains(&n) && data.len() >= 4 + 2 * n,
                invalid
            );
            clips.push(
                data[4..4 + 2 * n]
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|s| i16::from_le_bytes(*s) as f32 / 32768.)
                    .collect(),
            );
            data = &data[4 + 2 * n..];
        }
        ensure!(clips.len() >= 3, invalid);
        Ok(Self { rate, clips })
    }
}

#[derive(Clone, Copy, Default)]
struct Voice {
    index: usize,
    offset: f32,
    speed: f32,
    gain: f32,
}

pub struct Mixer {
    bank: Arc<Bank>,
    voices: [Voice; VOICES],
    cursor: usize,
    previous: Option<usize>,
    rng: fastrand::Rng,
    volume: f32,
}

impl Mixer {
    pub fn new(bank: Arc<Bank>, volume: u8) -> Self {
        Self {
            bank,
            voices: [Voice::default(); VOICES],
            cursor: 0,
            previous: None,
            rng: fastrand::Rng::new(),
            volume: volume as f32 / 100.,
        }
    }

    pub fn strike(&mut self) {
        let count = self.bank.clips.len();
        let index = match self.previous {
            None => self.rng.usize(..count),
            Some(last) => (last + self.rng.usize(1..count)) % count,
        };
        self.previous = Some(index);
        self.voices[self.cursor] = Voice {
            index,
            offset: 0.,
            speed: 0.96 + 0.08 * self.rng.f32(),
            gain: 0.82 + 0.18 * self.rng.f32(),
        };
        self.cursor = (self.cursor + 1) % VOICES;
    }

    pub fn render(&mut self, dst: &mut [f32], volume: u8) {
        dst.fill(0.);
        let target = volume as f32 / 100.;
        if self.voices.iter().all(|v| v.gain == 0.) {
            self.volume = target;
            return;
        }
        for voice in &mut self.voices {
            if voice.gain == 0. {
                continue;
            }
            let clip = &self.bank.clips[voice.index];
            for sample in dst.iter_mut() {
                let pos = voice.offset as usize;
                if pos + 1 >= clip.len() {
                    voice.gain = 0.;
                    break;
                }
                let mix = voice.offset - pos as f32;
                *sample += (clip[pos] + mix * (clip[pos + 1] - clip[pos])) * voice.gain;
                voice.offset += voice.speed;
            }
        }
        for s in dst {
            self.volume += (target - self.volume) * 0.01;
            let x = *s * self.volume;
            // Soft knee above -2 dB, preserving the attack at normal levels.
            *s = if x.abs() <= 0.8 {
                x
            } else {
                x.signum() * (1. - 0.04 / (x.abs() - 0.6))
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn take(rate: u32) -> Bank {
        let mut data = vec![0.0002; rate as usize * 4];
        for i in 1..=9 {
            let pos = i * rate as usize / 3;
            data[pos] = 0.8;
            data[pos + rate as usize / 13] = 0.4;
        }
        Bank::extract(data, rate).unwrap()
    }

    #[test]
    fn separate_strikes_and_keep_returns() {
        for rate in [8000, 44100, 48000, 96000, 192000] {
            let bank = take(rate);
            assert_eq!(bank.clips.len(), 9);
            for clip in &bank.clips {
                assert_eq!(clip[0], 0.);
                assert_eq!(*clip.last().unwrap(), 0.);
                assert!(peak(clip) > 0.7);
            }
            let bytes = bank.encode();
            let copy = Bank::decode(&bytes).unwrap();
            assert_eq!(copy.rate, rate);
            assert_eq!(copy.clips.len(), 9);
            assert!(Bank::decode(&bytes[..bytes.len() - 1]).is_err());
        }
    }

    #[test]
    fn reject_silence_and_bad_files() {
        assert!(Bank::extract(vec![0.; 48000], 48000).is_err());
        for bytes in [
            &b""[..],
            b"FTS1",
            b"FTS1xxxx",
            b"FTS1\x80\xbb\0\0\xff\xff\xff\xff",
        ] {
            assert!(Bank::decode(bytes).is_err());
        }
    }

    #[test]
    fn overlapping_playback_is_bounded_and_varied() {
        let mut mixer = Mixer::new(Arc::new(take(48000)), 100);
        let mut audio = [0.; 512];
        let mut heard = false;
        for _ in 0..100 {
            let last = mixer.previous;
            mixer.strike();
            assert_ne!(last, mixer.previous);
            mixer.render(&mut audio, 100);
            heard |= peak(&audio) > 0.1;
            assert!(audio.iter().all(|s| s.is_finite() && s.abs() <= 1.));
        }
        assert!(heard);
        mixer.render(&mut vec![0.; 20000], 0);
        mixer.render(&mut audio, 0);
        assert_eq!(peak(&audio), 0.);
    }
}
