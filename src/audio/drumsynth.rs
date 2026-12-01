//! The built-in Helix kit: drum sounds synthesised in code, so hertx makes a beat out of
//! the box and ships no third-party samples (nothing to license).
//!
//! Each sound is rendered once, at [`DEFAULT_RATE`], the first time it is used. The
//! output is deterministic (fixed noise seed), so the same project always sounds the same.

use super::DEFAULT_RATE;
use super::sample::SampleData;
use crate::i18n::tr;
use serde::{Deserialize, Serialize};
use std::f32::consts::TAU;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Drum {
    Kick,
    Snare,
    Clap,
    ClosedHat,
    OpenHat,
    Rim,
    Tom,
    Bass808,
}

impl Drum {
    pub const ALL: [Drum; 8] = [
        Drum::Kick,
        Drum::Clap,
        Drum::Snare,
        Drum::ClosedHat,
        Drum::OpenHat,
        Drum::Rim,
        Drum::Tom,
        Drum::Bass808,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Drum::Kick => "Kick",
            Drum::Snare => "Snare",
            Drum::Clap => "Clap",
            Drum::ClosedHat => tr("Hat fermé", "Closed hat"),
            Drum::OpenHat => tr("Hat ouvert", "Open hat"),
            Drum::Rim => "Rim",
            Drum::Tom => "Tom",
            Drum::Bass808 => "808",
        }
    }

    pub fn render(self) -> SampleData {
        let sr = DEFAULT_RATE as f32;
        let mut out = match self {
            Drum::Kick => kick(sr),
            Drum::Snare => snare(sr),
            Drum::Clap => clap(sr),
            Drum::ClosedHat => hat(sr, 0.035, 0.25),
            Drum::OpenHat => hat(sr, 0.28, 1.1),
            Drum::Rim => rim(sr),
            Drum::Tom => tom(sr),
            Drum::Bass808 => bass808(sr),
        };
        finish(&mut out, sr);
        SampleData::from_mono(DEFAULT_RATE, &out)
    }
}

/// A short fade at the end (no click when the sample stops) and a peak at -1 dBFS.
fn finish(out: &mut [f32], sr: f32) {
    let fade = ((0.005 * sr) as usize).min(out.len());
    let n = out.len();
    for (k, s) in out[n - fade..].iter_mut().enumerate() {
        *s *= 1.0 - k as f32 / fade as f32;
    }
    let peak = out.iter().fold(0.0_f32, |m, s| m.max(s.abs()));
    if peak > 0.0 {
        let gain = 0.891 / peak;
        out.iter_mut().for_each(|s| *s *= gain);
    }
}

fn buffer(sr: f32, secs: f32) -> Vec<f32> {
    vec![0.0; (sr * secs) as usize]
}

/// Deterministic white noise in -1..1 (xorshift32).
struct Noise(u32);

impl Noise {
    fn new() -> Self {
        Self(0x9E37_79B9)
    }
    fn next(&mut self) -> f32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        (x as f32 / u32::MAX as f32) * 2.0 - 1.0
    }
}

/// RBJ biquad filter.
struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    x1: f32,
    x2: f32,
    y1: f32,
    y2: f32,
}

impl Biquad {
    fn new(b: [f32; 3], a: [f32; 3]) -> Self {
        Self {
            b0: b[0] / a[0],
            b1: b[1] / a[0],
            b2: b[2] / a[0],
            a1: a[1] / a[0],
            a2: a[2] / a[0],
            x1: 0.0,
            x2: 0.0,
            y1: 0.0,
            y2: 0.0,
        }
    }

    fn coefficients(sr: f32, freq: f32, q: f32) -> (f32, f32) {
        let w0 = TAU * freq / sr;
        (w0.cos(), w0.sin() / (2.0 * q))
    }

    fn highpass(sr: f32, freq: f32, q: f32) -> Self {
        let (cos, alpha) = Self::coefficients(sr, freq, q);
        Self::new(
            [(1.0 + cos) / 2.0, -(1.0 + cos), (1.0 + cos) / 2.0],
            [1.0 + alpha, -2.0 * cos, 1.0 - alpha],
        )
    }

    /// Band-pass with 0 dB gain at the centre frequency.
    fn bandpass(sr: f32, freq: f32, q: f32) -> Self {
        let (cos, alpha) = Self::coefficients(sr, freq, q);
        Self::new([alpha, 0.0, -alpha], [1.0 + alpha, -2.0 * cos, 1.0 - alpha])
    }

    fn process(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.b1 * self.x1 + self.b2 * self.x2
            - self.a1 * self.y1
            - self.a2 * self.y2;
        self.x2 = self.x1;
        self.x1 = x;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }
}

/// Soft saturation that keeps unity gain for small signals.
fn saturate(x: f32, drive: f32) -> f32 {
    (x * drive).tanh() / drive.tanh()
}

fn kick(sr: f32) -> Vec<f32> {
    let mut out = buffer(sr, 0.7);
    let mut noise = Noise::new();
    let mut phase = 0.0_f32;
    for (i, s) in out.iter_mut().enumerate() {
        let t = i as f32 / sr;
        let freq = 46.0 + 120.0 * (-t / 0.035).exp();
        phase = (phase + freq / sr).fract();
        let body = (phase * TAU).sin() * (-t / 0.30).exp();
        let click = noise.next() * (-t / 0.0015).exp() * 0.25;
        *s = saturate(body + click, 1.6);
    }
    out
}

fn snare(sr: f32) -> Vec<f32> {
    let mut out = buffer(sr, 0.4);
    let mut noise = Noise::new();
    let mut hp = Biquad::highpass(sr, 1500.0, 0.7);
    let (mut p1, mut p2) = (0.0_f32, 0.0_f32);
    for (i, s) in out.iter_mut().enumerate() {
        let t = i as f32 / sr;
        p1 = (p1 + (180.0 + 40.0 * (-t / 0.01).exp()) / sr).fract();
        p2 = (p2 + 330.0 / sr).fract();
        let tone = (p1 * TAU).sin() * (-t / 0.06).exp() * 0.55
            + (p2 * TAU).sin() * (-t / 0.045).exp() * 0.25;
        let rattle = hp.process(noise.next()) * (-t / 0.14).exp() * 0.9;
        *s = tone + rattle;
    }
    out
}

fn clap(sr: f32) -> Vec<f32> {
    let mut out = buffer(sr, 0.45);
    let mut noise = Noise::new();
    let mut bp = Biquad::bandpass(sr, 1200.0, 1.2);
    let mut hp = Biquad::highpass(sr, 600.0, 0.7);
    for (i, s) in out.iter_mut().enumerate() {
        let t = i as f32 / sr;
        // Three quick hand claps, then the room.
        let bursts: f32 = [0.0, 0.011, 0.022]
            .iter()
            .filter(|&&start| t >= start)
            .map(|&start| (-(t - start) / 0.0045).exp())
            .sum();
        let tail = if t >= 0.03 {
            (-(t - 0.03) / 0.11).exp() * 0.8
        } else {
            0.0
        };
        *s = hp.process(bp.process(noise.next())) * (bursts + tail) * 2.5;
    }
    out
}

/// TR-808 style hat: six detuned square waves through a high-pass, plus a little noise.
fn hat(sr: f32, decay: f32, secs: f32) -> Vec<f32> {
    const FREQS: [f32; 6] = [205.3, 304.4, 369.6, 522.7, 540.0, 800.0];
    let mut out = buffer(sr, secs);
    let mut noise = Noise::new();
    let mut hp1 = Biquad::highpass(sr, 7000.0, 0.7);
    let mut hp2 = Biquad::highpass(sr, 7000.0, 0.7);
    let mut bp = Biquad::bandpass(sr, 10_000.0, 0.8);
    let mut phases = [0.0_f32; 6];
    for (i, s) in out.iter_mut().enumerate() {
        let t = i as f32 / sr;
        let mut metal = 0.0;
        for (p, f) in phases.iter_mut().zip(FREQS) {
            *p = (*p + f * 1.7 / sr).fract();
            metal += if *p < 0.5 { 1.0 } else { -1.0 };
        }
        let x = metal / 6.0 + noise.next() * 0.3;
        let y = bp.process(hp2.process(hp1.process(x)));
        *s = y * (-t / decay).exp();
    }
    out
}

fn rim(sr: f32) -> Vec<f32> {
    let mut out = buffer(sr, 0.12);
    let mut hp = Biquad::highpass(sr, 400.0, 0.7);
    let (mut p1, mut p2) = (0.0_f32, 0.0_f32);
    for (i, s) in out.iter_mut().enumerate() {
        let t = i as f32 / sr;
        p1 = (p1 + 1700.0 / sr).fract();
        p2 = (p2 + 480.0 / sr).fract();
        let tone = (p1 * TAU).sin() * 0.6 + (p2 * TAU).sin() * 0.8;
        *s = hp.process(tone * (-t / 0.011).exp());
    }
    out
}

fn tom(sr: f32) -> Vec<f32> {
    let mut out = buffer(sr, 0.6);
    let mut noise = Noise::new();
    let mut phase = 0.0_f32;
    for (i, s) in out.iter_mut().enumerate() {
        let t = i as f32 / sr;
        let freq = 105.0 + 45.0 * (-t / 0.05).exp();
        phase = (phase + freq / sr).fract();
        *s = (phase * TAU).sin() * (-t / 0.22).exp() + noise.next() * (-t / 0.003).exp() * 0.15;
    }
    out
}

/// Long sub bass on A1 (55 Hz), meant to be pitched by the channel's pitch knob.
fn bass808(sr: f32) -> Vec<f32> {
    let mut out = buffer(sr, 1.6);
    let mut phase = 0.0_f32;
    for (i, s) in out.iter_mut().enumerate() {
        let t = i as f32 / sr;
        let freq = 55.0 + 25.0 * (-t / 0.02).exp();
        phase = (phase + freq / sr).fract();
        let attack = (t / 0.002).min(1.0);
        *s = saturate((phase * TAU).sin() * attack * (-t / 0.9).exp(), 2.0);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_drum_renders_a_normalised_clickless_sample() {
        for drum in Drum::ALL {
            let s = drum.render();
            assert_eq!(s.rate, DEFAULT_RATE);
            assert!(s.frames() > 1000, "{drum:?} too short");
            let peak = s.peaks(1)[0];
            assert!((peak - 0.891).abs() < 0.01, "{drum:?} peak {peak}");
            let last = s.read((s.frames() - 1) as f64);
            assert!(last.0.abs() < 1e-3, "{drum:?} ends with a click");
        }
    }

    #[test]
    fn rendering_is_deterministic() {
        let a = Drum::Snare.render();
        let b = Drum::Snare.render();
        assert_eq!(a.peaks(64), b.peaks(64));
    }
}
