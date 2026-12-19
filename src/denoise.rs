//! Offline noise reduction. Only the samples after the quiet interval are
//! reconstructed, so calibration audio can never become a playable strike.
use anyhow::{Result, ensure};
use realfft::RealFftPlanner;
use std::f32::consts::TAU;

const BLOCKS: usize = 10;
const REFERENCE_SECS: usize = 2;
const MIN_GAIN: f32 = 0.10;

// For equal-length windows the minimum sum of squares also minimizes RMS.
// Slide one sample at a time, including both ends, without allocating a copy.
fn quietest(ambient: &[f32], rate: u32) -> Result<&[f32]> {
    let len = rate as usize * REFERENCE_SECS;
    ensure!(
        len > 0 && ambient.len() >= len,
        "묵음 녹음이 너무 짧습니다."
    );
    let power = |sample: f32| f64::from(sample).powi(2);
    let mut energy: f64 = ambient[..len].iter().copied().map(power).sum();
    let mut lowest = energy;
    let mut start = 0;
    for end in len..ambient.len() {
        energy += power(ambient[end]) - power(ambient[end - len]);
        if energy < lowest {
            lowest = energy;
            start = end + 1 - len;
        }
    }
    Ok(&ambient[start..start + len])
}

// Combine neighbouring bins to reduce isolated, whistle-like artifacts.
fn local_power(power: &[f32], i: usize) -> f32 {
    0.5 * power[i] + 0.25 * (power[i.saturating_sub(1)] + power[(i + 1).min(power.len() - 1)])
}

pub fn reduce(quiet: &[f32], typing: &[f32], rate: u32) -> Result<Vec<f32>> {
    let quiet = quietest(quiet, rate)?;
    let len = (rate as usize / 48).next_power_of_two();
    let hop = len / 4;
    let bins = len / 2 + 1;
    let mut planner = RealFftPlanner::<f32>::new();
    let forward = planner.plan_fft_forward(len);
    let inverse = planner.plan_fft_inverse(len);
    let mut frame = forward.make_input_vec();
    let mut spectrum = forward.make_output_vec();
    let mut scratch = forward.make_scratch_vec();
    let mut inverse_scratch = inverse.make_scratch_vec();
    let window: Vec<_> = (0..len)
        .map(|i| 0.5 - 0.5 * (TAU * i as f32 / len as f32).cos())
        .collect();

    // Trim per-frequency outliers within the chosen two seconds.
    ensure!(quiet.len() >= BLOCKS * len, "묵음 녹음이 너무 짧습니다.");
    let block_len = quiet.len() / BLOCKS;
    let mut blocks = vec![[0.0; BLOCKS]; bins];
    let frames_per_block = 1 + (block_len - len) / hop;
    for (block, samples) in quiet.chunks_exact(block_len).take(BLOCKS).enumerate() {
        for input in samples.windows(len).step_by(hop) {
            for ((s, x), w) in frame.iter_mut().zip(input).zip(&window) {
                *s = x * w;
            }
            forward.process_with_scratch(&mut frame, &mut spectrum, &mut scratch)?;
            for (powers, value) in blocks.iter_mut().zip(&spectrum) {
                powers[block] += value.norm_sqr();
            }
        }
    }
    let profile: Vec<_> = blocks
        .iter_mut()
        .map(|powers| {
            powers.sort_unstable_by(f32::total_cmp);
            powers[1..BLOCKS - 2].iter().sum::<f32>() / ((BLOCKS - 3) * frames_per_block) as f32
        })
        .collect();
    if profile.iter().all(|&p| p <= 1e-14) {
        return Ok(typing.to_vec());
    }
    let noise: Vec<_> = (0..bins).map(|i| local_power(&profile, i)).collect();

    // 75% overlap with Hann windows on analysis and synthesis. Their
    // squared sum is 3/2. Pad both edges for the same gain across the take.
    let scale = 1.0 / (1.5 * len as f32);
    let mut out = vec![0.; typing.len()];
    let mut power = vec![0.; bins];
    let mut gains = vec![MIN_GAIN; bins];
    let pad = len - hop;
    for offset in (0..typing.len() + pad).step_by(hop) {
        let start = offset.saturating_sub(pad);
        let left = pad.saturating_sub(offset);
        let count = (len - left).min(typing.len() - start);
        frame.fill(0.);
        for k in left..left + count {
            frame[k] = typing[start + k - left] * window[k];
        }
        forward.process_with_scratch(&mut frame, &mut spectrum, &mut scratch)?;
        for (p, value) in power.iter_mut().zip(&spectrum) {
            *p = value.norm_sqr();
        }
        for i in 0..bins {
            let floor = noise[i];
            let signal = (local_power(&power, i) - 1.45 * floor).max(0.);
            let target = MIN_GAIN + (1. - MIN_GAIN) * signal / (signal + 2.5 * floor + 1e-16);
            // Open immediately for a key attack, close more slowly for its tail.
            gains[i] = target.max(0.5 * (gains[i] + target));
            spectrum[i] *= gains[i];
        }
        inverse.process_with_scratch(&mut spectrum, &mut frame, &mut inverse_scratch)?;
        for k in left..left + count {
            out[start + k - left] += frame[k] * window[k] * scale;
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selects_two_contiguous_seconds_even_between_second_boundaries() {
        let rate = 8000;
        for start in [0, 9371, 3 * rate] {
            let mut ambient = vec![0.4; 5 * rate];
            let span = start..start + 2 * rate;
            ambient[span.clone()].fill(-0.02);
            let selected = quietest(&ambient, rate as u32).unwrap();
            assert_eq!(selected, &ambient[span]);
            assert_eq!(selected.as_ptr(), ambient[start..].as_ptr());
        }
        assert!(quietest(&vec![0.; 2 * rate - 1], rate as u32).is_err());
    }

    #[test]
    fn louder_parts_of_the_five_second_take_do_not_affect_the_noise_profile() {
        let rate = 8000;
        let mut ambient = vec![0.3; 5 * rate];
        let reference = &mut ambient[997..997 + 2 * rate];
        let mut rng = fastrand::Rng::with_seed(123);
        for sample in reference.iter_mut() {
            *sample = 0.01 * (rng.f32() - 0.5);
        }
        let typing = vec![0.08; rate];
        let expected = reduce(reference, &typing, rate as u32).unwrap();
        assert_eq!(reduce(&ambient, &typing, rate as u32).unwrap(), expected);
    }

    fn rms(samples: &[f32]) -> f32 {
        (samples.iter().map(|x| x * x).sum::<f32>() / samples.len() as f32).sqrt()
    }

    #[test]
    fn suppresses_hum_and_hiss_without_losing_strikes() {
        for rate in [8000, 44100, 48000, 96000, 192000] {
            let n = rate as usize;
            let mut rng = fastrand::Rng::with_seed(31);
            let mut ambient = |i: usize| {
                0.024 * (TAU * 180. * i as f32 / rate as f32).sin() + 0.016 * (rng.f32() - 0.5)
            };
            let mut quiet: Vec<_> = (0..2 * n).map(&mut ambient).collect();
            quiet[n / 2] = 0.9; // accidental tap during calibration
            let mut typing: Vec<_> = (0..n + 37).map(ambient).collect();
            for (i, x) in typing[n / 2..].iter_mut().take(n / 10).enumerate() {
                let t = i as f32 / rate as f32;
                *x += 0.55 * (TAU * 1700. * t).sin() * (-80. * t).exp();
            }
            let out = reduce(&quiet, &typing, rate).unwrap();
            assert_eq!(out.len(), typing.len());
            assert!(out.iter().all(|x| x.is_finite()));
            let background = n / 10..n * 4 / 10;
            let attack = n / 2..n / 2 + n / 100;
            let reduction =
                20. * (rms(&typing[background.clone()]) / rms(&out[background])).log10();
            let retained = rms(&out[attack.clone()]) / rms(&typing[attack]);
            println!(
                "{rate} Hz: noise reduction {reduction:.1} dB, attack RMS ratio {retained:.3}"
            );
            assert!(reduction > 12.);
            assert!((0.90..1.05).contains(&retained));
        }
    }

    #[test]
    fn clean_reference_is_transparent_and_never_leaks_into_output() {
        let quiet = vec![0.; 96000];
        let input = vec![0.02, -0.1, 0.25];
        assert_eq!(reduce(&quiet, &input, 48000).unwrap(), input);
        let loud = vec![0.8; 96000];
        let output = reduce(&loud, &vec![0.; 48000], 48000).unwrap();
        assert!(output.iter().all(|x| *x == 0.));
    }
}
