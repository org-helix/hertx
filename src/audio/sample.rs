//! Decoded audio, ready to play: stereo `f32` frames at the file's own sample rate.
//! The sampler converts the rate while playing (see [`SampleData::read`]), so no
//! resampling pass is needed when a file is loaded.

use std::fs::File;
use std::path::Path;

use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::errors::Error;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;

/// File extensions the browser lists and the decoder reads.
pub const EXTENSIONS: [&str; 6] = ["wav", "aif", "aiff", "flac", "mp3", "ogg"];

/// Longest sample accepted (20 minutes at 48 kHz), so a wrong file can't fill memory.
const MAX_FRAMES: usize = 20 * 60 * 48_000;

pub struct SampleData {
    /// Sample rate of `data`, in Hz.
    pub rate: u32,
    /// Interleaved stereo frames (a mono file is copied to both sides).
    data: Vec<f32>,
}

impl SampleData {
    pub fn from_mono(rate: u32, mono: &[f32]) -> Self {
        let mut data = Vec::with_capacity(mono.len() * 2);
        for &s in mono {
            data.extend_from_slice(&[s, s]);
        }
        Self { rate, data }
    }

    /// From interleaved samples with any channel count: mono is doubled, more than two
    /// channels keep the first two (front left and right).
    pub fn from_interleaved(rate: u32, channels: usize, samples: &[f32]) -> Self {
        let channels = channels.max(1);
        let mut data = Vec::with_capacity(samples.len() / channels * 2);
        for frame in samples.chunks_exact(channels) {
            let l = frame[0];
            let r = if channels > 1 { frame[1] } else { l };
            data.extend_from_slice(&[l, r]);
        }
        Self { rate, data }
    }

    pub fn frames(&self) -> usize {
        self.data.len() / 2
    }

    #[inline]
    fn frame(&self, i: isize) -> (f32, f32) {
        if i < 0 {
            return (0.0, 0.0);
        }
        let i = i as usize * 2;
        match self.data.get(i..i + 2) {
            Some(f) => (f[0], f[1]),
            None => (0.0, 0.0),
        }
    }

    /// The frame at a fractional position, by 4-point cubic Hermite interpolation.
    /// At whole positions it returns the stored frame exactly.
    #[inline]
    pub fn read(&self, pos: f64) -> (f32, f32) {
        let i = pos.floor();
        let t = (pos - i) as f32;
        let i = i as isize;
        let (l0, r0) = self.frame(i - 1);
        let (l1, r1) = self.frame(i);
        let (l2, r2) = self.frame(i + 1);
        let (l3, r3) = self.frame(i + 2);
        (hermite(l0, l1, l2, l3, t), hermite(r0, r1, r2, r3, t))
    }

    /// Absolute peak per bucket.
    #[cfg(test)]
    pub fn peaks(&self, buckets: usize) -> Vec<f32> {
        let frames = self.frames();
        if frames == 0 || buckets == 0 {
            return vec![0.0; buckets];
        }
        (0..buckets)
            .map(|b| {
                let start = b * frames / buckets;
                let end = ((b + 1) * frames / buckets).max(start + 1).min(frames);
                self.data[start * 2..end * 2]
                    .iter()
                    .fold(0.0_f32, |m, s| m.max(s.abs()))
            })
            .collect()
    }
}

#[inline]
fn hermite(x0: f32, x1: f32, x2: f32, x3: f32, t: f32) -> f32 {
    let c1 = 0.5 * (x2 - x0);
    let c2 = x0 - 2.5 * x1 + 2.0 * x2 - 0.5 * x3;
    let c3 = 0.5 * (x3 - x0) + 1.5 * (x1 - x2);
    ((c3 * t + c2) * t + c1) * t + x1
}

pub fn is_audio_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| EXTENSIONS.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

/// Decodes a whole audio file (WAV, AIFF, FLAC, MP3, Ogg Vorbis).
pub fn decode_file(path: &Path) -> Result<SampleData, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let mut format = symphonia::default::get_probe()
        .probe(
            &hint,
            mss,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .map_err(|e| e.to_string())?;
    let track = format
        .default_track(TrackType::Audio)
        .ok_or_else(|| "no audio track".to_owned())?;
    let track_id = track.id;
    let params = track
        .codec_params
        .as_ref()
        .and_then(|p| p.audio())
        .ok_or_else(|| "not an audio track".to_owned())?;
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(params, &AudioDecoderOptions::default())
        .map_err(|e| e.to_string())?;

    let mut rate = 0;
    let mut channels = 0;
    let mut samples: Vec<f32> = Vec::new();
    let mut packet_samples: Vec<f32> = Vec::new();
    loop {
        let packet = match format.next_packet() {
            Ok(Some(packet)) => packet,
            Ok(None) => break,
            Err(e) if samples.is_empty() => return Err(e.to_string()),
            Err(_) => break, // a truncated file: keep what was decoded
        };
        if packet.track_id != track_id {
            continue;
        }
        match decoder.decode(&packet) {
            Ok(buf) => {
                let spec = buf.spec();
                if channels == 0 {
                    rate = spec.rate();
                    channels = spec.channels().count().max(1);
                }
                if spec.channels().count() != channels {
                    continue;
                }
                packet_samples.resize(buf.samples_interleaved(), 0.0);
                buf.copy_to_slice_interleaved(&mut packet_samples);
                samples.extend_from_slice(&packet_samples);
                if samples.len() / channels > MAX_FRAMES {
                    return Err("file too long".to_owned());
                }
            }
            Err(Error::DecodeError(_)) => continue, // skip a damaged packet
            Err(e) if samples.is_empty() => return Err(e.to_string()),
            Err(_) => break,
        }
    }
    if samples.is_empty() || rate == 0 {
        return Err("no audio".to_owned());
    }
    Ok(SampleData::from_interleaved(rate, channels, &samples))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hermite_is_exact_on_whole_positions_and_smooth_between() {
        let s = SampleData::from_mono(44_100, &[0.0, 1.0, 0.5, -0.5]);
        assert_eq!(s.read(1.0), (1.0, 1.0));
        assert_eq!(s.read(3.0), (-0.5, -0.5));
        let (l, _) = s.read(1.5);
        assert!(l > 0.5 && l < 1.0, "{l}");
        assert_eq!(s.read(10.0), (0.0, 0.0));
    }

    #[test]
    fn decodes_a_wav_file() {
        let dir = std::env::temp_dir().join(format!("hertx-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("tone.wav");
        let spec = hound::WavSpec {
            channels: 2,
            sample_rate: 48_000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut w = hound::WavWriter::create(&path, spec).unwrap();
        for i in 0..4800 {
            let v = ((i as f32 / 48_000.0) * 440.0 * std::f32::consts::TAU).sin();
            w.write_sample((v * 16_000.0) as i16).unwrap();
            w.write_sample(0_i16).unwrap();
        }
        w.finalize().unwrap();

        let s = decode_file(&path).unwrap();
        assert_eq!(s.rate, 48_000);
        assert_eq!(s.frames(), 4800);
        let peak_l = (0..4800)
            .map(|i| s.read(i as f64).0.abs())
            .fold(0.0, f32::max);
        let peak_r = (0..4800)
            .map(|i| s.read(i as f64).1.abs())
            .fold(0.0, f32::max);
        assert!((peak_l - 16_000.0 / 32_768.0).abs() < 0.01, "{peak_l}");
        assert_eq!(peak_r, 0.0);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn rejects_a_file_that_is_not_audio() {
        let dir = std::env::temp_dir().join(format!("hertx-test-bad-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("notes.wav");
        std::fs::write(&path, b"not really a wave file").unwrap();
        assert!(decode_file(&path).is_err());
        std::fs::remove_dir_all(&dir).ok();
    }
}
