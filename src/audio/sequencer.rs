//! Turns the steps of the patterns into sample-accurate trigger times.
//!
//! A step is a sixteenth note. Step times are computed from an anchor rather than by
//! adding up step lengths, so rounding never accumulates: step `n` always starts at
//! `anchor_time + (n - anchor_step) × step_len` (plus the swing offset on odd steps).
//! A tempo change moves the anchor to the next step.

use super::engine::EngineState;
use crate::model::PlayMode;

/// Length of a sixteenth note, in frames.
pub fn step_len(rate: f64, bpm: f64) -> f64 {
    rate * 60.0 / bpm / 4.0
}

/// Where the sequencer is: the step that was triggered last.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Position {
    pub pattern: usize,
    pub step: usize,
    /// Index in the song, in song mode.
    pub song_pos: Option<usize>,
}

pub struct Sequencer {
    pub playing: bool,
    rate: f64,
    step_len: f64,
    anchor_time: f64,
    anchor_step: u64,
    /// Steps triggered since play started.
    abs_step: u64,
    /// When the next step starts, in frames since the engine started.
    pub next_time: f64,
    pattern: usize,
    step: usize,
    song_pos: usize,
    pub last: Position,
}

impl Sequencer {
    pub fn new(rate: u32) -> Self {
        Self {
            playing: false,
            rate: f64::from(rate),
            step_len: step_len(f64::from(rate), 120.0),
            anchor_time: 0.0,
            anchor_step: 0,
            abs_step: 0,
            next_time: 0.0,
            pattern: 0,
            step: 0,
            song_pos: 0,
            last: Position::default(),
        }
    }

    pub fn start(&mut self, clock: u64, state: &EngineState) {
        self.playing = true;
        self.step_len = step_len(self.rate, state.bpm);
        self.anchor_time = clock as f64;
        self.anchor_step = 0;
        self.abs_step = 0;
        self.step = 0;
        self.song_pos = 0;
        self.pattern = match song(state) {
            Some(song) => song[0],
            None => state.current_pattern,
        };
        self.pattern = self.pattern.min(state.patterns.len().saturating_sub(1));
        self.last = Position {
            pattern: self.pattern,
            step: 0,
            song_pos: song(state).map(|_| 0),
        };
        self.next_time = self.time_of(0, state.swing);
    }

    pub fn stop(&mut self) {
        self.playing = false;
    }

    fn time_of(&self, abs: u64, swing: f64) -> f64 {
        let base = self.anchor_time + (abs - self.anchor_step) as f64 * self.step_len;
        if abs % 2 == 1 {
            base + swing * self.step_len * 0.5
        } else {
            base
        }
    }

    /// Follows a new tempo or swing without a jump: the next step keeps its place under
    /// the old tempo, and the steps after it follow the new one.
    pub fn retime(&mut self, state: &EngineState) {
        let new_len = step_len(self.rate, state.bpm);
        if self.playing {
            if (new_len - self.step_len).abs() > 1e-9 {
                self.anchor_time += (self.abs_step - self.anchor_step) as f64 * self.step_len;
                self.anchor_step = self.abs_step;
            }
            self.step_len = new_len;
            self.next_time = self.time_of(self.abs_step, state.swing);
        } else {
            self.step_len = new_len;
        }
    }

    /// The step due now (pattern, step index), then moves on to the next one.
    pub fn fire(&mut self, state: &EngineState) -> (usize, usize) {
        // The pattern may have been shortened or deleted since the last step.
        if self.pattern >= state.patterns.len() || self.step >= state.patterns[self.pattern].len {
            self.wrap(state);
        }
        let now = (self.pattern, self.step);
        self.last = Position {
            pattern: self.pattern,
            step: self.step,
            song_pos: song(state).map(|s| self.song_pos.min(s.len() - 1)),
        };
        self.abs_step += 1;
        self.step += 1;
        if self.step >= state.patterns[self.pattern].len {
            self.wrap(state);
        }
        self.next_time = self.time_of(self.abs_step, state.swing);
        now
    }

    /// End of a pattern: the next one in the song, or the selected one again.
    fn wrap(&mut self, state: &EngineState) {
        self.step = 0;
        self.pattern = match song(state) {
            Some(song) => {
                self.song_pos = (self.song_pos + 1) % song.len();
                song[self.song_pos]
            }
            None => state.current_pattern,
        }
        .min(state.patterns.len() - 1);
    }
}

/// The song, when the engine plays in song mode and the song isn't empty.
fn song(state: &EngineState) -> Option<&[usize]> {
    (state.mode == PlayMode::Song && !state.song.is_empty()).then_some(&state.song[..])
}
