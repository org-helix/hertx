//! The project: what the user edits and what a `.hertx` file holds.
//!
//! Steps are stored per channel id (not position), so reordering or deleting channels
//! never shifts a beat onto the wrong sound.

use crate::audio::drumsynth::Drum;
use crate::audio::{MAX_CHANNELS, MAX_TRACKS};
use crate::i18n::tr;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// Step counts a pattern can have.
pub const LENGTHS: [usize; 3] = [16, 32, 64];
pub const BPM_RANGE: std::ops::RangeInclusive<f32> = 40.0..=300.0;
/// Highest volume of a channel or a track (about +1.9 dB).
pub const MAX_GAIN: f32 = 1.25;
pub const PITCH_RANGE: std::ops::RangeInclusive<f32> = -24.0..=24.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PlayMode {
    /// Loops the selected pattern.
    #[default]
    Pattern,
    /// Plays the song (the chain of patterns), then loops.
    Song,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SampleSource {
    Builtin(Drum),
    File(PathBuf),
}

impl SampleSource {
    /// Name for a new channel playing this source.
    pub fn default_name(&self) -> String {
        match self {
            SampleSource::Builtin(drum) => drum.name().to_owned(),
            SampleSource::File(path) => path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| tr("Sample", "Sample").to_owned()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Channel {
    pub id: u32,
    pub name: String,
    pub source: Option<SampleSource>,
    /// Linear gain, 0..=MAX_GAIN.
    pub volume: f32,
    /// -1 (left) ..= 1 (right).
    pub pan: f32,
    /// Semitones.
    pub pitch: f32,
    pub mute: bool,
    /// Mixer track: 0 = master, 1..=MAX_TRACKS = inserts.
    pub track: usize,
}

impl Default for Channel {
    fn default() -> Self {
        Self {
            id: 0,
            name: String::new(),
            source: None,
            volume: 0.8,
            pan: 0.0,
            pitch: 0.0,
            mute: false,
            track: 0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pattern {
    pub name: String,
    pub length: usize,
    /// Velocity per step (0 = off), by channel id. Each list has `length` entries.
    pub steps: BTreeMap<u32, Vec<f32>>,
}

impl Default for Pattern {
    fn default() -> Self {
        Self {
            name: String::new(),
            length: 16,
            steps: BTreeMap::new(),
        }
    }
}

impl Pattern {
    pub fn step(&self, channel: u32, i: usize) -> f32 {
        self.steps
            .get(&channel)
            .and_then(|s| s.get(i))
            .copied()
            .unwrap_or(0.0)
    }

    pub fn set_step(&mut self, channel: u32, i: usize, velocity: f32) {
        if i >= self.length {
            return;
        }
        let length = self.length;
        let row = self
            .steps
            .entry(channel)
            .or_insert_with(|| vec![0.0; length]);
        row.resize(length, 0.0);
        row[i] = velocity.clamp(0.0, 1.0);
    }

    pub fn set_length(&mut self, length: usize) {
        self.length = length;
        for row in self.steps.values_mut() {
            row.resize(length, 0.0);
        }
    }

    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.steps.values().all(|row| row.iter().all(|&v| v == 0.0))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MixerTrack {
    pub name: String,
    pub volume: f32,
    pub pan: f32,
    pub mute: bool,
    pub solo: bool,
}

impl Default for MixerTrack {
    fn default() -> Self {
        Self {
            name: String::new(),
            volume: 1.0,
            pan: 0.0,
            mute: false,
            solo: false,
        }
    }
}

/// What is selected and how play works: saved with the project, but not an edit (no
/// undo step, doesn't mark the file as modified).
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct View {
    pub current_pattern: usize,
    pub mode: PlayMode,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Project {
    pub bpm: f32,
    pub swing: f32,
    pub master_volume: f32,
    pub channels: Vec<Channel>,
    pub patterns: Vec<Pattern>,
    /// Pattern indices, played in order in song mode.
    pub song: Vec<usize>,
    /// The insert tracks (the master is `master_volume`).
    pub mixer: Vec<MixerTrack>,
    pub view: View,
    next_id: u32,
}

impl Default for Project {
    fn default() -> Self {
        Self {
            bpm: 130.0,
            swing: 0.0,
            master_volume: 0.9,
            channels: Vec::new(),
            patterns: vec![Pattern::default()],
            song: Vec::new(),
            mixer: vec![MixerTrack::default(); MAX_TRACKS],
            view: View::default(),
            next_id: 1,
        }
    }
}

impl Project {
    /// A new project: the Helix kit on the rack, each sound on its own mixer track, and
    /// a first beat to start from.
    pub fn starter() -> Self {
        let mut p = Project::default();
        p.patterns[0].name = pattern_name(1);
        for drum in Drum::ALL {
            let source = SampleSource::Builtin(drum);
            p.add_channel(&source);
        }
        let ids: Vec<u32> = p.channels.iter().map(|c| c.id).collect();
        let beat: [&[usize]; 5] = [
            &[0, 6, 10],              // kick
            &[4, 12],                 // clap
            &[],                      // snare
            &[0, 2, 4, 6, 8, 10, 12], // closed hat
            &[14],                    // open hat
        ];
        let pat = &mut p.patterns[0];
        for (row, steps) in beat.iter().enumerate() {
            for &s in *steps {
                let velocity = if row == 3 && s % 4 != 0 { 0.7 } else { 1.0 };
                pat.set_step(ids[row], s, velocity);
            }
        }
        p.song = vec![0];
        p
    }

    pub fn can_add_channel(&self) -> bool {
        self.channels.len() < MAX_CHANNELS
    }

    /// Adds a channel for `source`, on the first mixer track no channel uses yet (or the
    /// master when all are taken). Returns its index.
    pub fn add_channel(&mut self, source: &SampleSource) -> Option<usize> {
        if !self.can_add_channel() {
            return None;
        }
        let track = (1..=MAX_TRACKS)
            .find(|t| self.channels.iter().all(|c| c.track != *t))
            .unwrap_or(0);
        let id = self.next_id;
        self.next_id += 1;
        let name = source.default_name();
        if track > 0 && self.mixer[track - 1].name.is_empty() {
            self.mixer[track - 1].name = name.clone();
        }
        self.channels.push(Channel {
            id,
            name,
            source: Some(source.clone()),
            track,
            ..Default::default()
        });
        Some(self.channels.len() - 1)
    }

    pub fn duplicate_channel(&mut self, index: usize) -> Option<usize> {
        if !self.can_add_channel() || index >= self.channels.len() {
            return None;
        }
        let old = self.channels[index].id;
        let id = self.next_id;
        self.next_id += 1;
        let mut ch = self.channels[index].clone();
        ch.id = id;
        ch.name = format!("{} 2", ch.name);
        self.channels.insert(index + 1, ch);
        for pat in &mut self.patterns {
            if let Some(row) = pat.steps.get(&old).cloned() {
                pat.steps.insert(id, row);
            }
        }
        Some(index + 1)
    }

    pub fn remove_channel(&mut self, index: usize) {
        if index >= self.channels.len() {
            return;
        }
        let id = self.channels.remove(index).id;
        for pat in &mut self.patterns {
            pat.steps.remove(&id);
        }
    }

    pub fn move_channel(&mut self, from: usize, to: usize) {
        if from < self.channels.len() && to < self.channels.len() && from != to {
            let ch = self.channels.remove(from);
            self.channels.insert(to, ch);
        }
    }

    pub fn current_pattern(&self) -> &Pattern {
        &self.patterns[self.view.current_pattern.min(self.patterns.len() - 1)]
    }

    pub fn current_pattern_mut(&mut self) -> &mut Pattern {
        let i = self.view.current_pattern.min(self.patterns.len() - 1);
        &mut self.patterns[i]
    }

    /// Adds an empty pattern after the others and selects it.
    pub fn add_pattern(&mut self) -> usize {
        let length = self.current_pattern().length;
        self.patterns.push(Pattern {
            name: pattern_name(self.patterns.len() + 1),
            length,
            ..Default::default()
        });
        self.view.current_pattern = self.patterns.len() - 1;
        self.view.current_pattern
    }

    pub fn duplicate_pattern(&mut self, index: usize) -> usize {
        let mut pat = self.patterns[index].clone();
        pat.name = format!("{} 2", pat.name);
        self.patterns.insert(index + 1, pat);
        for p in &mut self.song {
            if *p > index {
                *p += 1;
            }
        }
        self.view.current_pattern = index + 1;
        index + 1
    }

    /// Removes a pattern and its places in the song. The last pattern can't be removed.
    pub fn remove_pattern(&mut self, index: usize) {
        if self.patterns.len() <= 1 || index >= self.patterns.len() {
            return;
        }
        self.patterns.remove(index);
        self.song.retain(|&p| p != index);
        for p in &mut self.song {
            if *p > index {
                *p -= 1;
            }
        }
        if self.view.current_pattern >= index && self.view.current_pattern > 0 {
            self.view.current_pattern -= 1;
        }
    }

    /// Steps of one pass through the song.
    pub fn song_steps(&self) -> usize {
        self.song
            .iter()
            .filter_map(|&p| self.patterns.get(p))
            .map(|p| p.length)
            .sum()
    }

    /// Brings values read from a file back into range, so a hand-edited or older file
    /// can't break the engine.
    pub fn sanitize(&mut self) {
        let finite = |v: f32, default: f32| if v.is_finite() { v } else { default };
        self.bpm = finite(self.bpm, 130.0).clamp(*BPM_RANGE.start(), *BPM_RANGE.end());
        self.swing = finite(self.swing, 0.0).clamp(0.0, 1.0);
        self.master_volume = finite(self.master_volume, 0.9).clamp(0.0, MAX_GAIN);
        self.channels.truncate(MAX_CHANNELS);
        let mut seen = std::collections::HashSet::new();
        for ch in &mut self.channels {
            ch.volume = finite(ch.volume, 0.8).clamp(0.0, MAX_GAIN);
            ch.pan = finite(ch.pan, 0.0).clamp(-1.0, 1.0);
            ch.pitch = finite(ch.pitch, 0.0).clamp(*PITCH_RANGE.start(), *PITCH_RANGE.end());
            ch.track = ch.track.min(MAX_TRACKS);
            if !seen.insert(ch.id) {
                ch.id = 0; // duplicate: given a fresh id below
            }
        }
        let max_id = self.channels.iter().map(|c| c.id).max().unwrap_or(0);
        self.next_id = self.next_id.max(max_id + 1);
        for ch in &mut self.channels {
            if ch.id == 0 {
                ch.id = self.next_id;
                self.next_id += 1;
            }
        }
        if self.patterns.is_empty() {
            self.patterns.push(Pattern {
                name: pattern_name(1),
                ..Default::default()
            });
        }
        let ids: std::collections::HashSet<u32> = self.channels.iter().map(|c| c.id).collect();
        for pat in &mut self.patterns {
            if !LENGTHS.contains(&pat.length) {
                pat.length = 16;
            }
            pat.steps.retain(|id, _| ids.contains(id));
            let length = pat.length;
            for row in pat.steps.values_mut() {
                row.resize(length, 0.0);
                for v in row.iter_mut() {
                    *v = finite(*v, 0.0).clamp(0.0, 1.0);
                }
            }
        }
        let n = self.patterns.len();
        self.song.retain(|&p| p < n);
        self.mixer.resize(MAX_TRACKS, MixerTrack::default());
        for t in &mut self.mixer {
            t.volume = finite(t.volume, 1.0).clamp(0.0, MAX_GAIN);
            t.pan = finite(t.pan, 0.0).clamp(-1.0, 1.0);
        }
        self.view.current_pattern = self.view.current_pattern.min(n - 1);
    }

    /// Same content, ignoring the view (selection, play mode).
    pub fn same_content(&self, other: &Project) -> bool {
        if self.view == other.view {
            self == other
        } else {
            let mut other = other.clone();
            other.view = self.view.clone();
            *self == other
        }
    }
}

pub fn pattern_name(n: usize) -> String {
    format!("Pattern {n}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starter_project_has_the_kit_and_a_beat() {
        let p = Project::starter();
        assert_eq!(p.channels.len(), Drum::ALL.len());
        assert!(!p.patterns[0].is_empty());
        let tracks: Vec<usize> = p.channels.iter().map(|c| c.track).collect();
        assert_eq!(tracks, (1..=8).collect::<Vec<_>>());
    }

    #[test]
    fn removing_a_channel_removes_its_steps_only() {
        let mut p = Project::starter();
        let kick = p.channels[0].id;
        let clap = p.channels[1].id;
        p.remove_channel(0);
        assert!(!p.patterns[0].steps.contains_key(&kick));
        assert_eq!(p.patterns[0].step(clap, 4), 1.0);
    }

    #[test]
    fn removing_a_pattern_fixes_the_song() {
        let mut p = Project::starter();
        p.add_pattern();
        p.add_pattern();
        p.song = vec![0, 1, 2, 1];
        p.remove_pattern(1);
        assert_eq!(p.song, vec![0, 1]);
        assert_eq!(p.patterns.len(), 2);
        p.remove_pattern(0);
        p.remove_pattern(0); // the last one stays
        assert_eq!(p.patterns.len(), 1);
    }

    #[test]
    fn changing_the_length_keeps_the_steps_that_fit() {
        let mut pat = Pattern::default();
        pat.set_step(1, 3, 1.0);
        pat.set_length(32);
        pat.set_step(1, 20, 0.5);
        assert_eq!(pat.step(1, 20), 0.5);
        pat.set_length(16);
        assert_eq!(pat.step(1, 3), 1.0);
        assert_eq!(pat.step(1, 20), 0.0);
        assert_eq!(pat.steps[&1].len(), 16);
    }

    #[test]
    fn sanitize_repairs_a_broken_project() {
        let mut p = Project::starter();
        p.bpm = f32::NAN;
        p.patterns[0].length = 7;
        p.song = vec![0, 9];
        p.mixer.clear();
        p.channels[1].id = p.channels[0].id;
        p.view.current_pattern = 40;
        p.sanitize();
        assert_eq!(p.bpm, 130.0);
        assert_eq!(p.patterns[0].length, 16);
        assert_eq!(p.song, vec![0]);
        assert_eq!(p.mixer.len(), MAX_TRACKS);
        assert_ne!(p.channels[0].id, p.channels[1].id);
        assert_eq!(p.view.current_pattern, 0);
    }

    #[test]
    fn the_view_is_not_content() {
        let a = Project::starter();
        let mut b = a.clone();
        b.view.mode = PlayMode::Song;
        assert!(a.same_content(&b));
        b.bpm = 90.0;
        assert!(!a.same_content(&b));
    }
}
