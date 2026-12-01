//! Offline rendering: runs the same engine as playback, as fast as possible, into a
//! WAV file.

use crate::audio::commands::Shared;
use crate::audio::engine::{Engine, EngineState};
use crate::audio::sequencer::step_len;
use std::path::Path;
use std::sync::Arc;

/// Longest ring-out after the last step, in seconds (an open hat or an 808 tail).
pub const TAIL_SECS: f64 = 4.0;
const CHUNK: usize = 4096;

/// Renders one pass of what play would play (the song in song mode, else the current
/// pattern) as interleaved stereo, then lets the last notes ring for up to `tail_secs`.
pub fn render(state: Box<EngineState>, rate: u32, tail_secs: f64) -> Vec<f32> {
    let steps = state.arrangement_steps();
    let frames = (step_len(f64::from(rate), state.bpm) * steps as f64).round() as usize;
    let mut engine = Engine::new(rate, Arc::new(Shared::default()));
    engine.set_state(state);
    engine.play();
    let mut out = vec![0.0; frames * 2];
    for chunk in out.chunks_mut(CHUNK * 2) {
        engine.process(chunk);
    }
    engine.halt_sequencer();
    let tail_frames = (tail_secs * f64::from(rate)) as usize;
    let mut chunk = vec![0.0; CHUNK * 2];
    let mut rendered = 0;
    while rendered < tail_frames && !engine.is_silent() {
        let n = CHUNK.min(tail_frames - rendered);
        engine.process(&mut chunk[..n * 2]);
        out.extend_from_slice(&chunk[..n * 2]);
        rendered += n;
    }
    out
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BitDepth {
    Int16,
    Int24,
    Float32,
}

pub fn write_wav(path: &Path, samples: &[f32], rate: u32, depth: BitDepth) -> Result<(), String> {
    let (bits_per_sample, sample_format) = match depth {
        BitDepth::Int16 => (16, hound::SampleFormat::Int),
        BitDepth::Int24 => (24, hound::SampleFormat::Int),
        BitDepth::Float32 => (32, hound::SampleFormat::Float),
    };
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: rate,
        bits_per_sample,
        sample_format,
    };
    let err = |e: hound::Error| e.to_string();
    let mut w = hound::WavWriter::create(path, spec).map_err(err)?;
    for &s in samples {
        let s = s.clamp(-1.0, 1.0);
        match depth {
            BitDepth::Int16 => w.write_sample((s * 32_767.0).round() as i16),
            BitDepth::Int24 => w.write_sample((s * 8_388_607.0).round() as i32),
            BitDepth::Float32 => w.write_sample(s),
        }
        .map_err(err)?;
    }
    w.finalize().map_err(err)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::engine::tests::{RATE, one_channel, onsets};
    use crate::audio::sample::decode_file;
    use crate::model::{PlayMode, Project};
    use crate::samples::SampleCache;

    #[test]
    fn length_is_the_arrangement_plus_the_tail() {
        // 16 steps at 120 BPM = one bar = 2 s.
        let out = render(one_channel(120.0, &[0, 4, 8, 12]), RATE, 0.0);
        assert_eq!(out.len(), 2 * 88_200);
        assert_eq!(onsets(&out), vec![0, 22_050, 44_100, 66_150]);
        // The click is one frame: the tail stops as soon as everything is silent.
        let out = render(one_channel(120.0, &[0]), RATE, TAIL_SECS);
        assert_eq!(out.len(), 2 * 88_200);
    }

    #[test]
    fn renders_the_starter_song_with_its_tail() {
        let mut p = Project::starter();
        p.view.mode = PlayMode::Song;
        let mut cache = SampleCache::default();
        let state = EngineState::from_project(&p, |s| cache.get(s));
        let out = render(state, RATE, TAIL_SECS);
        let bar = (60.0 / 130.0 * 4.0 * f64::from(RATE)).round() as usize;
        assert!(out.len() / 2 > bar, "the open hat rings past the bar");
        assert!(out.len() / 2 <= bar + 4 * RATE as usize);
        // The kick opens the beat: loud from the first frames, never clipping.
        let start = out[..2 * 2000].iter().fold(0.0_f32, |m, s| m.max(s.abs()));
        assert!(start > 0.3, "{start}");
        assert!(out.iter().all(|s| s.abs() <= 1.0));
    }

    #[test]
    fn writes_a_readable_wav() {
        let dir = std::env::temp_dir().join(format!("hertx-wav-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let out = render(one_channel(120.0, &[0, 8]), RATE, 0.0);
        for depth in [BitDepth::Int16, BitDepth::Int24, BitDepth::Float32] {
            let path = dir.join(format!("{depth:?}.wav"));
            write_wav(&path, &out, RATE, depth).unwrap();
            let back = decode_file(&path).unwrap();
            assert_eq!(back.rate, RATE);
            assert_eq!(back.frames(), out.len() / 2);
            assert!(back.read(44_100.0).0 > 0.5);
        }
        std::fs::remove_dir_all(&dir).ok();
    }
}
