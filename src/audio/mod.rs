//! Everything that makes sound.
//!
//! - [`engine`]: the [`engine::Engine`], pure DSP with no I/O. The same code plays
//!   through the sound card ([`device`]), renders the WAV export ([`crate::render`]) and
//!   runs in the tests.
//! - [`sequencer`]: turns steps into sample-accurate triggers.
//! - [`instrument`]: what a channel of the rack plays (the built-in sampler for now).
//! - [`sample`]: decoded audio files; [`drumsynth`]: the built-in Helix kit.
//!
//! Real-time rule: the audio thread never allocates, locks, or does I/O. The interface
//! sends [`commands::Command`]s through a lock-free queue and gets replaced engine states
//! back through another, so that memory is always freed on the interface thread.

pub mod commands;
pub mod device;
pub mod drumsynth;
pub mod engine;
pub mod instrument;
pub mod sample;
pub mod sequencer;

/// Channels in the rack. The engine preallocates one sampler per channel.
pub const MAX_CHANNELS: usize = 64;
/// Insert tracks of the mixer. Track 0 is the master, inserts are 1..=MAX_TRACKS.
pub const MAX_TRACKS: usize = 8;
/// Longest stretch the engine renders at once; longer buffers are split.
pub const MAX_BLOCK: usize = 512;
/// Sample rate of the built-in kit and the default WAV export.
pub const DEFAULT_RATE: u32 = 44_100;
