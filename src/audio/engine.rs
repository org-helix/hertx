//! The audio engine: sequencer, one instrument per channel, mixer. Pure DSP — no device,
//! no file, no clock but the frames it renders — so the sound card, the WAV export and
//! the tests all run exactly the same code.
//!
//! Signal path: channel (volume, pan) → mixer track (volume, pan, mute/solo) → master
//! (volume, soft clip). Track 0 is the master: a channel routed there skips the inserts.

use super::commands::{Command, Shared};
use super::instrument::{Instrument, Sampler};
use super::sample::SampleData;
use super::sequencer::Sequencer;
use super::{MAX_BLOCK, MAX_CHANNELS, MAX_TRACKS};
use crate::model::{PlayMode, Project, SampleSource};
use std::sync::Arc;
use std::sync::atomic::Ordering;

/// Everything the engine needs to play, built from the [`Project`] by the interface.
/// Gains are precomputed (volume × pan, mute and solo resolved).
pub struct EngineState {
    pub bpm: f64,
    /// 0 (straight) to 1 (odd sixteenths pushed half a step late).
    pub swing: f64,
    pub master_gain: f32,
    pub mode: PlayMode,
    pub current_pattern: usize,
    pub song: Vec<usize>,
    pub channels: Vec<ChannelState>,
    /// Never empty.
    pub patterns: Vec<PatternState>,
    /// 0 is the master (its gains are unused: see `master_gain`), then the inserts.
    pub tracks: [TrackState; MAX_TRACKS + 1],
}

pub struct ChannelState {
    /// Stable across edits, so a channel keeps its sounding notes when others move.
    pub id: u32,
    pub sample: Option<Arc<SampleData>>,
    pub pitch: f32,
    pub gain_l: f32,
    pub gain_r: f32,
    pub audible: bool,
    pub track: usize,
}

pub struct PatternState {
    pub len: usize,
    /// `steps[channel][step]`: velocity, 0 when the step is off.
    pub steps: Vec<Vec<f32>>,
}

#[derive(Clone, Copy)]
pub struct TrackState {
    pub gain_l: f32,
    pub gain_r: f32,
    pub audible: bool,
}

impl Default for TrackState {
    fn default() -> Self {
        Self {
            gain_l: 1.0,
            gain_r: 1.0,
            audible: true,
        }
    }
}

/// Left and right gains for a volume and a pan in -1..=1 (balance law: the centre keeps
/// both sides at full volume, panning only turns the other side down).
pub fn pan_gains(volume: f32, pan: f32) -> (f32, f32) {
    let pan = pan.clamp(-1.0, 1.0);
    (volume * (1.0 - pan).min(1.0), volume * (1.0 + pan).min(1.0))
}

impl EngineState {
    pub fn empty() -> Self {
        Self {
            bpm: 120.0,
            swing: 0.0,
            master_gain: 1.0,
            mode: PlayMode::Pattern,
            current_pattern: 0,
            song: Vec::new(),
            channels: Vec::new(),
            patterns: vec![PatternState {
                len: 16,
                steps: Vec::new(),
            }],
            tracks: [TrackState::default(); MAX_TRACKS + 1],
        }
    }

    /// `lookup` gives the decoded sample of a source (None when it is missing).
    pub fn from_project(
        p: &Project,
        mut lookup: impl FnMut(&SampleSource) -> Option<Arc<SampleData>>,
    ) -> Box<Self> {
        let channels: Vec<_> = p.channels.iter().take(MAX_CHANNELS).collect();
        let any_solo = p.mixer.iter().any(|t| t.solo);
        let mut tracks = [TrackState::default(); MAX_TRACKS + 1];
        for (i, t) in p.mixer.iter().take(MAX_TRACKS).enumerate() {
            let (gain_l, gain_r) = pan_gains(t.volume, t.pan);
            tracks[i + 1] = TrackState {
                gain_l,
                gain_r,
                audible: !t.mute && (!any_solo || t.solo),
            };
        }
        let patterns = p
            .patterns
            .iter()
            .map(|pat| PatternState {
                len: pat.length,
                steps: channels
                    .iter()
                    .map(|ch| {
                        let mut v = pat.steps.get(&ch.id).cloned().unwrap_or_default();
                        v.resize(pat.length, 0.0);
                        v
                    })
                    .collect(),
            })
            .collect::<Vec<_>>();
        let mut state = Self {
            bpm: f64::from(p.bpm),
            swing: f64::from(p.swing),
            master_gain: p.master_volume,
            mode: p.view.mode,
            current_pattern: p.view.current_pattern,
            song: p.song.clone(),
            channels: channels
                .iter()
                .map(|ch| {
                    let (gain_l, gain_r) = pan_gains(ch.volume, ch.pan);
                    ChannelState {
                        id: ch.id,
                        sample: ch.source.as_ref().and_then(&mut lookup),
                        pitch: ch.pitch,
                        gain_l,
                        gain_r,
                        audible: !ch.mute,
                        track: ch.track.min(MAX_TRACKS),
                    }
                })
                .collect(),
            patterns,
            tracks,
        };
        if state.patterns.is_empty() {
            state.patterns = Self::empty().patterns;
        }
        state.current_pattern = state.current_pattern.min(state.patterns.len() - 1);
        Box::new(state)
    }

    fn plays_song(&self) -> bool {
        self.mode == PlayMode::Song && !self.song.is_empty()
    }

    /// Steps in one pass of what play would play: the song in song mode, else the
    /// current pattern.
    pub fn arrangement_steps(&self) -> u64 {
        let len = |p: usize| self.patterns[p.min(self.patterns.len() - 1)].len as u64;
        if self.plays_song() {
            self.song.iter().map(|&p| len(p)).sum()
        } else {
            len(self.current_pattern)
        }
    }
}

struct Slot {
    /// The channel this slot plays, by id.
    id: Option<u32>,
    sampler: Sampler,
    gain_l: f32,
    gain_r: f32,
    audible: bool,
    track: usize,
}

pub struct Engine {
    /// Frames rendered since the engine started.
    clock: u64,
    state: Box<EngineState>,
    seq: Sequencer,
    /// One per possible channel, allocated up front.
    slots: Vec<Slot>,
    preview: Sampler,
    channel_buf: Vec<f32>,
    /// One stereo buffer per track, master first.
    track_bufs: Vec<Vec<f32>>,
    shared: Arc<Shared>,
}

impl Engine {
    pub fn new(rate: u32, shared: Arc<Shared>) -> Self {
        Self {
            clock: 0,
            state: Box::new(EngineState::empty()),
            seq: Sequencer::new(rate),
            slots: (0..MAX_CHANNELS)
                .map(|_| Slot {
                    id: None,
                    sampler: Sampler::new(rate),
                    gain_l: 0.0,
                    gain_r: 0.0,
                    audible: false,
                    track: 0,
                })
                .collect(),
            preview: Sampler::new(rate),
            channel_buf: vec![0.0; MAX_BLOCK * 2],
            track_bufs: vec![vec![0.0; MAX_BLOCK * 2]; MAX_TRACKS + 1],
            shared,
        }
    }

    /// Applies a command. A replaced state comes back, to be freed off the audio thread.
    pub fn handle(&mut self, command: Command) -> Option<Box<EngineState>> {
        match command {
            Command::State(state) => return Some(self.set_state(state)),
            Command::Play => self.play(),
            Command::Stop => self.stop(),
            Command::Preview(sample) => self.preview(&sample),
            Command::Audition(channel) => self.audition(channel),
        }
        None
    }

    pub fn set_state(&mut self, state: Box<EngineState>) -> Box<EngineState> {
        let old = std::mem::replace(&mut self.state, state);
        self.assign_slots();
        self.seq.retime(&self.state);
        old
    }

    /// Gives each channel its slot back (by id), so moving or deleting a channel doesn't
    /// hand a sounding note to another one. No allocation: slots are only swapped.
    fn assign_slots(&mut self) {
        let Self { state, slots, .. } = self;
        let channels = &state.channels[..state.channels.len().min(MAX_CHANNELS)];
        let wanted = |id: u32| channels.iter().any(|c| c.id == id);
        for (i, ch) in channels.iter().enumerate() {
            if slots[i].id != Some(ch.id) {
                let found = (i + 1..MAX_CHANNELS).find(|&j| slots[j].id == Some(ch.id));
                let free = || (i..MAX_CHANNELS).find(|&j| slots[j].id.is_none_or(|o| !wanted(o)));
                if let Some(j) = found.or_else(free) {
                    slots.swap(i, j);
                }
                if slots[i].id != Some(ch.id) {
                    // A new channel in a free (or removed channel's) slot.
                    slots[i].sampler.all_notes_off();
                    slots[i].id = Some(ch.id);
                }
            }
            let slot = &mut slots[i];
            slot.gain_l = ch.gain_l;
            slot.gain_r = ch.gain_r;
            slot.audible = ch.audible;
            slot.track = ch.track;
            slot.sampler.configure(ch.sample.as_ref(), ch.pitch);
        }
        for slot in &mut slots[channels.len()..] {
            if slot.id.is_some_and(|id| !wanted(id)) {
                // Removed channel: let its notes fade out with its last settings.
                slot.id = None;
                slot.sampler.all_notes_off();
            }
        }
    }

    pub fn play(&mut self) {
        self.seq.start(self.clock, &self.state);
        self.shared.playing.store(true, Ordering::Relaxed);
        self.shared.set_position(self.seq.last);
    }

    pub fn stop(&mut self) {
        self.seq.stop();
        for slot in &mut self.slots {
            slot.sampler.all_notes_off();
        }
        self.shared.playing.store(false, Ordering::Relaxed);
    }

    /// Stops triggering steps but lets the notes ring (the tail of an export).
    pub fn halt_sequencer(&mut self) {
        self.seq.stop();
    }

    pub fn audition(&mut self, channel: usize) {
        if channel < self.state.channels.len().min(MAX_CHANNELS) {
            self.slots[channel].sampler.note_on(1.0);
        }
    }

    pub fn preview(&mut self, sample: &Arc<SampleData>) {
        self.preview.configure(Some(sample), 0.0);
        self.preview.note_on(0.9);
    }

    pub fn is_silent(&self) -> bool {
        self.preview.is_silent() && self.slots.iter().all(|s| s.sampler.is_silent())
    }

    /// Renders interleaved stereo frames into `out`, triggering steps on the exact frame
    /// they fall on.
    pub fn process(&mut self, out: &mut [f32]) {
        out.fill(0.0);
        let frames = out.len() / 2;
        let mut done = 0;
        while done < frames {
            if self.seq.playing && self.clock as f64 >= self.seq.next_time {
                self.fire_step();
                continue;
            }
            let mut n = (frames - done).min(MAX_BLOCK);
            if self.seq.playing {
                let until = (self.seq.next_time - self.clock as f64).ceil().max(1.0);
                n = n.min(until as usize);
            }
            self.render(&mut out[done * 2..(done + n) * 2]);
            done += n;
            self.clock += n as u64;
        }
    }

    fn fire_step(&mut self) {
        let (pattern, step) = self.seq.fire(&self.state);
        let steps = &self.state.patterns[pattern].steps;
        for (slot, channel_steps) in self.slots.iter_mut().zip(steps) {
            let velocity = channel_steps.get(step).copied().unwrap_or(0.0);
            if velocity > 0.0 {
                slot.sampler.note_on(velocity);
            }
        }
        self.shared.set_position(self.seq.last);
    }

    fn render(&mut self, out: &mut [f32]) {
        let len = out.len();
        let Self {
            slots,
            channel_buf,
            track_bufs,
            preview,
            state,
            shared,
            ..
        } = self;
        for buf in track_bufs.iter_mut() {
            buf[..len].fill(0.0);
        }

        // Channels into their tracks.
        let channel_buf = &mut channel_buf[..len];
        for slot in slots.iter_mut() {
            if slot.sampler.is_silent() {
                continue;
            }
            channel_buf.fill(0.0);
            slot.sampler.render(channel_buf);
            if !slot.audible {
                continue;
            }
            let track = &mut track_bufs[slot.track.min(MAX_TRACKS)][..len];
            for (o, [l, r]) in frames_mut(track).iter_mut().zip(frames(channel_buf)) {
                o[0] += l * slot.gain_l;
                o[1] += r * slot.gain_r;
            }
        }

        // Inserts into the master.
        let (master, inserts) = track_bufs.split_at_mut(1);
        let master = &mut master[0][..len];
        for (k, buf) in inserts.iter_mut().enumerate() {
            let t = state.tracks[k + 1];
            if !t.audible {
                continue;
            }
            let (mut peak_l, mut peak_r) = (0.0_f32, 0.0_f32);
            for (m, [l, r]) in frames_mut(master).iter_mut().zip(frames(&buf[..len])) {
                let (l, r) = (l * t.gain_l, r * t.gain_r);
                peak_l = peak_l.max(l.abs());
                peak_r = peak_r.max(r.abs());
                m[0] += l;
                m[1] += r;
            }
            shared.raise_peak(k + 1, 0, peak_l);
            shared.raise_peak(k + 1, 1, peak_r);
        }
        if !preview.is_silent() {
            preview.render(master);
        }

        // Master volume and soft clip into the output.
        let gain = state.master_gain;
        let (mut peak_l, mut peak_r) = (0.0_f32, 0.0_f32);
        for (o, [l, r]) in frames_mut(out).iter_mut().zip(frames(master)) {
            let (l, r) = (l * gain, r * gain);
            peak_l = peak_l.max(l.abs());
            peak_r = peak_r.max(r.abs());
            o[0] = soft_clip(l);
            o[1] = soft_clip(r);
        }
        shared.raise_peak(0, 0, peak_l);
        shared.raise_peak(0, 1, peak_r);
    }
}

/// Interleaved stereo samples as `[left, right]` frames.
pub fn frames(buf: &[f32]) -> &[[f32; 2]] {
    buf.as_chunks::<2>().0
}

pub fn frames_mut(buf: &mut [f32]) -> &mut [[f32; 2]] {
    buf.as_chunks_mut::<2>().0
}

/// Transparent up to 0.8, then rounds off so the output never exceeds full scale.
fn soft_clip(x: f32) -> f32 {
    const KNEE: f32 = 0.8;
    let a = x.abs();
    if a <= KNEE {
        x
    } else {
        x.signum() * (KNEE + (1.0 - KNEE) * ((a - KNEE) / (1.0 - KNEE)).tanh())
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::audio::sequencer::step_len;

    pub const RATE: u32 = 44_100;

    /// A one-frame click: easy to find in the output.
    pub fn impulse() -> Arc<SampleData> {
        Arc::new(SampleData::from_mono(RATE, &[1.0]))
    }

    pub fn channel(id: u32, sample: &Arc<SampleData>) -> ChannelState {
        ChannelState {
            id,
            sample: Some(Arc::clone(sample)),
            pitch: 0.0,
            gain_l: 1.0,
            gain_r: 1.0,
            audible: true,
            track: 1,
        }
    }

    /// One channel playing `steps` (indices) of a 16-step pattern.
    pub fn one_channel(bpm: f64, steps: &[usize]) -> Box<EngineState> {
        let mut s = EngineState::empty();
        s.bpm = bpm;
        s.channels.push(channel(1, &impulse()));
        let mut row = vec![0.0; 16];
        for &i in steps {
            row[i] = 1.0;
        }
        s.patterns[0].steps = vec![row];
        Box::new(s)
    }

    pub fn render_frames(engine: &mut Engine, frames: usize) -> Vec<f32> {
        let mut out = vec![0.0; frames * 2];
        // Odd chunk sizes, as a sound card might ask for.
        for chunk in out.chunks_mut(2 * 437) {
            engine.process(chunk);
        }
        out
    }

    pub fn onsets(out: &[f32]) -> Vec<usize> {
        frames(out)
            .iter()
            .enumerate()
            .filter(|(_, f)| f[0].abs() > 0.5)
            .map(|(i, _)| i)
            .collect()
    }

    fn engine(state: Box<EngineState>) -> Engine {
        let mut e = Engine::new(RATE, Arc::new(Shared::default()));
        e.set_state(state);
        e
    }

    #[test]
    fn steps_land_on_the_exact_frame_without_drift_over_64_bars() {
        let mut e = engine(one_channel(120.0, &(0..16).collect::<Vec<_>>()));
        let len = step_len(f64::from(RATE), 120.0);
        assert_eq!(len, 5512.5);
        e.play();
        let steps = 64 * 16;
        let out = render_frames(&mut e, (steps as f64 * len) as usize);
        let expected: Vec<usize> = (0..steps)
            .map(|k| (k as f64 * len).ceil() as usize)
            .collect();
        assert_eq!(onsets(&out), expected);
    }

    #[test]
    fn swing_delays_odd_steps_by_up_to_half_a_step() {
        let mut state = one_channel(120.0, &[0, 1, 2, 3]);
        state.swing = 0.5;
        let mut e = engine(state);
        e.play();
        let len = 5512.5_f64;
        let out = render_frames(&mut e, 4 * 5513);
        let expected = vec![
            0,
            (len + 0.25 * len).ceil() as usize,
            (2.0 * len) as usize,
            (3.0 * len + 0.25 * len).ceil() as usize,
        ];
        assert_eq!(onsets(&out), expected);
    }

    #[test]
    fn muted_channels_and_tracks_are_silent() {
        let mut state = one_channel(120.0, &[0]);
        state.channels[0].audible = false;
        let mut e = engine(state);
        e.play();
        assert!(onsets(&render_frames(&mut e, 1000)).is_empty());

        let mut state = one_channel(120.0, &[0]);
        state.tracks[1].audible = false;
        let mut e = engine(state);
        e.play();
        assert!(onsets(&render_frames(&mut e, 1000)).is_empty());
    }

    #[test]
    fn channels_on_the_master_track_skip_the_inserts() {
        let mut state = one_channel(120.0, &[0]);
        state.channels[0].track = 0;
        state.tracks[1].audible = false;
        let mut e = engine(state);
        e.play();
        assert_eq!(onsets(&render_frames(&mut e, 1000)), vec![0]);
    }

    #[test]
    fn song_mode_chains_patterns_and_loops() {
        let click = impulse();
        let mut s = EngineState::empty();
        s.channels = vec![channel(1, &click), channel(2, &click)];
        s.channels[1].gain_l = 0.6; // tell the channels apart: 1.0 vs 0.6 on the left
        let mut a = vec![vec![0.0; 16], vec![0.0; 16]];
        a[0][0] = 1.0;
        let mut b = vec![vec![0.0; 32], vec![0.0; 32]];
        b[1][0] = 1.0;
        s.patterns = vec![
            PatternState { len: 16, steps: a },
            PatternState { len: 32, steps: b },
        ];
        s.mode = PlayMode::Song;
        s.song = vec![0, 1, 0];
        assert_eq!(s.arrangement_steps(), 64);
        let mut e = engine(Box::new(s));
        e.play();
        let len = 5512.5_f64;
        let out = render_frames(&mut e, (65.0 * len) as usize);
        let at = |step: f64| (step * len).ceil() as usize;
        assert_eq!(onsets(&out), vec![at(0.0), at(16.0), at(48.0), at(64.0)]);
        assert!((out[at(16.0) * 2] - 0.6).abs() < 1e-6);
    }

    #[test]
    fn a_tempo_change_keeps_the_next_step_in_place() {
        let mut e = engine(one_channel(120.0, &(0..16).collect::<Vec<_>>()));
        e.play();
        let first = render_frames(&mut e, 6000); // steps 0 and 1 (at 5512.5)
        assert_eq!(onsets(&first), vec![0, 5513]);
        // Twice as fast from step 2 on: step 2 stays at 11025, then every 2756.25.
        e.set_state(one_channel(240.0, &(0..16).collect::<Vec<_>>()));
        let rest = render_frames(&mut e, 12_000);
        let got: Vec<usize> = onsets(&rest).iter().map(|i| i + 6000).collect();
        assert_eq!(got, vec![11_025, 13_782, 16_538]);
    }

    #[test]
    fn soft_clip_never_exceeds_full_scale() {
        assert_eq!(soft_clip(0.5), 0.5);
        assert!(soft_clip(10.0) <= 1.0);
        assert!(soft_clip(-10.0) >= -1.0);
        assert!(soft_clip(0.9) > 0.8 && soft_clip(0.9) < 0.9);
    }

    #[test]
    fn stop_silences_quickly_and_reports_not_playing() {
        let shared = Arc::new(Shared::default());
        let mut e = Engine::new(RATE, Arc::clone(&shared));
        e.set_state(one_channel(120.0, &[0]));
        e.play();
        assert!(shared.playing.load(Ordering::Relaxed));
        e.stop();
        assert!(!shared.playing.load(Ordering::Relaxed));
        let _ = render_frames(&mut e, 1000);
        assert!(e.is_silent());
    }

    #[test]
    fn meters_report_the_level_once() {
        let shared = Arc::new(Shared::default());
        let mut e = Engine::new(RATE, Arc::clone(&shared));
        e.set_state(one_channel(120.0, &[0]));
        e.play();
        let _ = render_frames(&mut e, 100);
        assert_eq!(shared.take_peak(1, 0), 1.0);
        assert_eq!(shared.take_peak(0, 1), 1.0);
        assert_eq!(shared.take_peak(1, 0), 0.0);
    }
}
