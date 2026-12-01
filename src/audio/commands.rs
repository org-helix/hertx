//! Messages between the interface and the audio thread.
//!
//! Interface → audio: [`Command`]s through a lock-free queue.
//! Audio → interface: replaced [`EngineState`]s through another queue (so they are freed
//! on the interface thread), and positions and meter levels through [`Shared`] atomics.

use super::MAX_TRACKS;
use super::engine::EngineState;
use super::sample::SampleData;
use super::sequencer::Position;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

pub enum Command {
    /// The whole playback state: channels, patterns, mixer. Sent after every edit.
    State(Box<EngineState>),
    Play,
    Stop,
    /// Plays a sample once on the master (browser preview).
    Preview(Arc<SampleData>),
    /// Plays channel `n` once (click on its name).
    Audition(usize),
}

/// Values the audio thread publishes for the interface to draw.
pub struct Shared {
    pub playing: AtomicBool,
    pattern: AtomicUsize,
    step: AtomicUsize,
    /// `usize::MAX` outside song mode.
    song_pos: AtomicUsize,
    /// Peak level per track (0 = master) and side since the interface last read it,
    /// as `f32` bits.
    peaks: [AtomicU32; (MAX_TRACKS + 1) * 2],
}

impl Default for Shared {
    fn default() -> Self {
        Self {
            playing: AtomicBool::new(false),
            pattern: AtomicUsize::new(0),
            step: AtomicUsize::new(0),
            song_pos: AtomicUsize::new(usize::MAX),
            peaks: std::array::from_fn(|_| AtomicU32::new(0)),
        }
    }
}

impl Shared {
    pub fn set_position(&self, p: Position) {
        self.pattern.store(p.pattern, Ordering::Relaxed);
        self.step.store(p.step, Ordering::Relaxed);
        self.song_pos
            .store(p.song_pos.unwrap_or(usize::MAX), Ordering::Relaxed);
    }

    pub fn position(&self) -> Position {
        let song_pos = self.song_pos.load(Ordering::Relaxed);
        Position {
            pattern: self.pattern.load(Ordering::Relaxed),
            step: self.step.load(Ordering::Relaxed),
            song_pos: (song_pos != usize::MAX).then_some(song_pos),
        }
    }

    /// Audio thread: keeps the highest level until the interface reads it.
    pub fn raise_peak(&self, track: usize, side: usize, level: f32) {
        let slot = &self.peaks[track * 2 + side];
        if level > f32::from_bits(slot.load(Ordering::Relaxed)) {
            slot.store(level.to_bits(), Ordering::Relaxed);
        }
    }

    /// Interface: the highest level since the last call, and resets it.
    pub fn take_peak(&self, track: usize, side: usize) -> f32 {
        f32::from_bits(self.peaks[track * 2 + side].swap(0, Ordering::Relaxed))
    }
}
