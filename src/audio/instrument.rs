//! What a channel of the rack plays.
//!
//! [`Instrument`] is the boundary between the sequencer/mixer and a sound source. The
//! built-in [`Sampler`] is the only implementation for now; a hosted plugin (CLAP) will
//! be another one, so the engine never needs to know which kind a channel holds.

use super::engine::frames_mut;
use super::sample::SampleData;
use std::sync::Arc;

pub trait Instrument: Send {
    /// Starts a note at the first frame of the next [`render`](Self::render) call.
    /// `velocity` is in 0..=1.
    fn note_on(&mut self, velocity: f32);
    /// Fades every sounding note out quickly (stop, channel removed).
    fn all_notes_off(&mut self);
    /// Adds this instrument's output to `out` (interleaved stereo).
    fn render(&mut self, out: &mut [f32]);
    /// True when nothing is sounding: the engine then skips the channel.
    fn is_silent(&self) -> bool;
}

/// Voices per channel: the sounding note, plus room for notes fading out after a retrigger.
const VOICES: usize = 4;
/// Fade applied when a note is cut by the next one (no click), in seconds.
const CHOKE_SECS: f32 = 0.004;

#[derive(Default)]
struct Voice {
    /// Kept while the voice plays. Never the last reference: the interface keeps every
    /// sample it handed to the engine alive (see `crate::samples`), so a voice ending
    /// never frees memory on the audio thread.
    sample: Option<Arc<SampleData>>,
    pos: f64,
    step: f64,
    gain: f32,
    /// 1 while playing, ramps down to 0 when released.
    fade: f32,
    releasing: bool,
}

impl Voice {
    fn active(&self) -> bool {
        self.sample.is_some()
    }

    fn release(&mut self) {
        if self.active() {
            self.releasing = true;
        }
    }

    fn render(&mut self, out: &mut [f32], fade_step: f32) {
        let Some(sample) = &self.sample else { return };
        let end = sample.frames() as f64;
        let mut finished = false;
        for frame in frames_mut(out) {
            if self.pos >= end {
                finished = true;
                break;
            }
            let (l, r) = sample.read(self.pos);
            let g = self.gain * self.fade;
            frame[0] += l * g;
            frame[1] += r * g;
            self.pos += self.step;
            if self.releasing {
                self.fade -= fade_step;
                if self.fade <= 0.0 {
                    finished = true;
                    break;
                }
            }
        }
        if finished {
            *self = Voice::default();
        }
    }
}

/// Plays one sample, cutting the previous note on each new one (like a drum machine:
/// a new hit of the same sound replaces the last one).
pub struct Sampler {
    engine_rate: f64,
    sample: Option<Arc<SampleData>>,
    pitch_ratio: f64,
    voices: [Voice; VOICES],
    fade_step: f32,
}

impl Sampler {
    pub fn new(engine_rate: u32) -> Self {
        Self {
            engine_rate: f64::from(engine_rate),
            sample: None,
            pitch_ratio: 1.0,
            voices: Default::default(),
            fade_step: 1.0 / (CHOKE_SECS * engine_rate as f32),
        }
    }

    /// Sets what the next notes play. Notes already sounding keep their sample and pitch.
    pub fn configure(&mut self, sample: Option<&Arc<SampleData>>, pitch_semitones: f32) {
        let same = match (&self.sample, sample) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if !same {
            self.sample = sample.cloned();
        }
        self.pitch_ratio = 2.0_f64.powf(f64::from(pitch_semitones) / 12.0);
    }
}

impl Instrument for Sampler {
    fn note_on(&mut self, velocity: f32) {
        let Some(sample) = &self.sample else { return };
        for v in &mut self.voices {
            v.release();
        }
        // A free voice, or else the quietest of the fading ones.
        let index = self
            .voices
            .iter()
            .position(|v| !v.active())
            .unwrap_or_else(|| {
                (0..VOICES)
                    .min_by(|&a, &b| self.voices[a].fade.total_cmp(&self.voices[b].fade))
                    .unwrap_or(0)
            });
        self.voices[index] = Voice {
            sample: Some(Arc::clone(sample)),
            pos: 0.0,
            step: f64::from(sample.rate) / self.engine_rate * self.pitch_ratio,
            gain: velocity.clamp(0.0, 1.0),
            fade: 1.0,
            releasing: false,
        };
    }

    fn all_notes_off(&mut self) {
        for v in &mut self.voices {
            v.release();
        }
    }

    fn render(&mut self, out: &mut [f32]) {
        for v in &mut self.voices {
            v.render(out, self.fade_step);
        }
    }

    fn is_silent(&self) -> bool {
        self.voices.iter().all(|v| !v.active())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::engine::frames;

    fn ones(frames: usize) -> Arc<SampleData> {
        Arc::new(SampleData::from_mono(48_000, &vec![1.0; frames]))
    }

    #[test]
    fn plays_the_sample_once_at_the_velocity() {
        let mut s = Sampler::new(48_000);
        s.configure(Some(&ones(100)), 0.0);
        s.note_on(0.5);
        let mut out = vec![0.0; 2 * 200];
        s.render(&mut out);
        assert_eq!(out[0], 0.5);
        assert_eq!(out[2 * 99 + 1], 0.5);
        assert_eq!(out[2 * 100], 0.0);
        assert!(s.is_silent());
    }

    #[test]
    fn an_octave_up_plays_twice_as_fast() {
        let mut s = Sampler::new(48_000);
        s.configure(Some(&ones(100)), 12.0);
        s.note_on(1.0);
        let mut out = vec![0.0; 2 * 200];
        s.render(&mut out);
        let sounding = frames(&out).iter().filter(|f| f[0] > 0.0).count();
        assert_eq!(sounding, 50);
    }

    #[test]
    fn a_new_hit_cuts_the_previous_one_without_a_click() {
        let mut s = Sampler::new(48_000);
        s.configure(Some(&ones(48_000)), 0.0);
        s.note_on(1.0);
        let mut out = vec![0.0; 2 * 10];
        s.render(&mut out);
        s.note_on(1.0);
        let mut out = vec![0.0; 2 * 1000];
        s.render(&mut out);
        // Old note fading (1 → 0) plus the new one (1): never above 2, settles to 1.
        assert!(frames(&out).iter().all(|f| f[0] <= 2.0));
        assert_eq!(out[2 * 999], 1.0);
    }

    #[test]
    fn without_a_sample_nothing_plays() {
        let mut s = Sampler::new(48_000);
        s.note_on(1.0);
        assert!(s.is_silent());
    }
}
