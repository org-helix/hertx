//! Decoded samples, kept for the whole session.
//!
//! Keeping every sample handed to the engine alive here is what lets the audio thread
//! drop its references without ever freeing memory (the last reference is always this
//! cache). Previews of browser files, which aren't in the project, are kept in a short
//! ring instead: a new preview cuts the previous one, so only the latest few can still
//! be sounding.

use crate::audio::sample::{SampleData, decode_file};
use crate::model::SampleSource;
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

const PREVIEWS_KEPT: usize = 8;

#[derive(Default)]
pub struct SampleCache {
    loaded: HashMap<SampleSource, Result<Arc<SampleData>, String>>,
    previews: VecDeque<Arc<SampleData>>,
}

impl SampleCache {
    /// The decoded sample, loading it on first use. None when it can't be read (see
    /// [`error`](Self::error)).
    pub fn get(&mut self, source: &SampleSource) -> Option<Arc<SampleData>> {
        self.loaded
            .entry(source.clone())
            .or_insert_with(|| match source {
                SampleSource::Builtin(drum) => Ok(Arc::new(drum.render())),
                SampleSource::File(path) => decode_file(path).map(Arc::new),
            })
            .as_ref()
            .ok()
            .cloned()
    }

    /// Why a source couldn't be loaded, once [`get`](Self::get) has tried.
    pub fn error(&self, source: &SampleSource) -> Option<&str> {
        self.loaded.get(source)?.as_ref().err().map(String::as_str)
    }

    /// Forgets a failed load, so the next `get` tries again (file restored, moved back).
    pub fn retry_failed(&mut self) {
        self.loaded.retain(|_, v| v.is_ok());
    }

    /// A sample for a one-off preview. Samples already in the project come from the
    /// cache; others are kept in the preview ring.
    pub fn preview(&mut self, source: &SampleSource) -> Result<Arc<SampleData>, String> {
        if let Some(Ok(s)) = self.loaded.get(source) {
            return Ok(Arc::clone(s));
        }
        let sample = match source {
            SampleSource::Builtin(_) => {
                return self.get(source).ok_or_else(|| "unavailable".to_owned());
            }
            SampleSource::File(path) => Arc::new(decode_file(path)?),
        };
        if self.previews.len() == PREVIEWS_KEPT {
            self.previews.pop_front();
        }
        self.previews.push_back(Arc::clone(&sample));
        Ok(sample)
    }
}
