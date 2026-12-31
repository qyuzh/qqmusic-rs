//! Playback mode definitions and queue ordering helpers.

use serde::{Deserialize, Serialize};

/// How automatic track advancement treats the current playback queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum PlaybackMode {
    /// Play the queue in order, stopping after its last track.
    #[default]
    Sequential,
    /// Pick a different queue entry at random.
    Shuffle,
    /// Replay the current track when it ends.
    RepeatOne,
}

impl PlaybackMode {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Sequential => "顺序播放",
            Self::Shuffle => "随机播放",
            Self::RepeatOne => "单曲循环",
        }
    }

    pub(crate) fn next(self) -> Self {
        match self {
            Self::Sequential => Self::Shuffle,
            Self::Shuffle => Self::RepeatOne,
            Self::RepeatOne => Self::Sequential,
        }
    }
}

/// Returns a fresh non-deterministic value for random queue selection.
pub(crate) fn shuffle_random() -> u64 {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};

    let mut hasher = RandomState::new().build_hasher();
    hasher.write_usize(std::process::id() as usize);
    hasher.finish()
}

/// Picks an index different from `current` whenever the queue has multiple entries.
pub(crate) fn shuffled_next_index(current: usize, len: usize, random: u64) -> Option<usize> {
    match len {
        0 => None,
        1 => Some(0),
        _ => {
            let offset = 1 + (random as usize % (len - 1));
            Some((current % len + offset) % len)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_mode_is_sequential_and_cycles_through_all_modes() {
        let mode = PlaybackMode::default();
        assert_eq!(mode, PlaybackMode::Sequential);
        assert_eq!(mode.label(), "顺序播放");
        assert_eq!(mode.next(), PlaybackMode::Shuffle);
        assert_eq!(mode.next().label(), "随机播放");
        assert_eq!(mode.next().next(), PlaybackMode::RepeatOne);
        assert_eq!(mode.next().next().label(), "单曲循环");
        assert_eq!(mode.next().next().next(), PlaybackMode::Sequential);
    }

    #[test]
    fn shuffle_never_selects_the_current_index_unless_only_one_exists() {
        assert_eq!(shuffled_next_index(0, 0, 0), None);
        assert_eq!(shuffled_next_index(0, 1, 42), Some(0));
        for random in [0, 1, 2, 7, u64::MAX] {
            let next = shuffled_next_index(2, 5, random).unwrap();
            assert!(next < 5);
            assert_ne!(next, 2);
        }
    }
}
