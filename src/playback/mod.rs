//! Playback state, persistence and ordering shared by the UI and audio layer.

mod mode;
mod queue;
mod store;

pub(crate) use mode::{PlaybackMode, shuffle_random};
pub(crate) use queue::{PlaybackQueue, QueueRemoval};
pub(crate) use store::{
    DEFAULT_VOLUME, PlaybackPersistence, PlaybackSnapshot, PlaybackStore, normalize_volume,
};
