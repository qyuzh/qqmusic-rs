//! Playback queue and ordering operations.
//!
//! This module is a pure state machine with no GPUI, network or disk access.
//! Snapshotting and persistence belong to [`crate::playback::store`], so every
//! index transition can be tested independently.

use std::ops::Index;

use crate::playback::mode::{PlaybackMode, shuffled_next_index};
use crate::qqmusic::Track;

/// Action the controller should take after removing an item from the queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum QueueRemoval {
    NoPlaybackChange,
    PlayCurrent,
    Stop,
}

/// Queue contents plus current index, playback mode and shuffle back-history.
#[derive(Debug, Clone)]
pub(crate) struct PlaybackQueue {
    tracks: Vec<Track>,
    current: usize,
    mode: PlaybackMode,
    shuffle_history: Vec<usize>,
}

impl PlaybackQueue {
    pub(crate) fn new(mode: PlaybackMode) -> Self {
        Self {
            tracks: Vec::new(),
            current: 0,
            mode,
            shuffle_history: Vec::new(),
        }
    }

    pub(crate) fn len(&self) -> usize {
        self.tracks.len()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.tracks.is_empty()
    }

    pub(crate) fn tracks(&self) -> &[Track] {
        &self.tracks
    }

    pub(crate) fn current_index(&self) -> usize {
        self.current
    }

    pub(crate) fn current_track(&self) -> Option<&Track> {
        self.tracks.get(self.current)
    }

    pub(crate) fn mode(&self) -> PlaybackMode {
        self.mode
    }

    pub(crate) fn set_mode(&mut self, mode: PlaybackMode) {
        self.mode = mode;
        self.shuffle_history.clear();
    }

    pub(crate) fn cycle_mode(&mut self) -> PlaybackMode {
        self.set_mode(self.mode.next());
        self.mode
    }

    pub(crate) fn replace(&mut self, tracks: Vec<Track>, index: usize) {
        let current = if tracks.is_empty() {
            0
        } else {
            index.min(tracks.len() - 1)
        };
        self.tracks = tracks;
        self.current = current;
        self.shuffle_history.clear();
    }

    pub(crate) fn select(&mut self, index: usize) -> Option<Track> {
        self.select_inner(index, true)
    }

    pub(crate) fn select_keeping_history(&mut self, index: usize) -> Option<Track> {
        self.select_inner(index, false)
    }

    fn select_inner(&mut self, index: usize, clear_shuffle_history: bool) -> Option<Track> {
        let track = self.tracks.get(index)?.clone();
        if clear_shuffle_history {
            self.shuffle_history.clear();
        }
        self.current = index;
        Some(track)
    }

    pub(crate) fn move_after_current(&mut self, index: usize, active: bool) -> bool {
        if index >= self.tracks.len() || (active && index == self.current) {
            return false;
        }
        let track = self.tracks.remove(index);
        if active && index < self.current {
            self.current = self.current.saturating_sub(1);
        }
        let insert_at = if active {
            (self.current + 1).min(self.tracks.len())
        } else {
            0
        };
        self.tracks.insert(insert_at, track);
        self.shuffle_history.clear();
        true
    }

    pub(crate) fn reorder(&mut self, from: usize, to: usize) -> bool {
        if from >= self.tracks.len() || to >= self.tracks.len() || from == to {
            return false;
        }
        let item = self.tracks.remove(from);
        self.tracks.insert(to.min(self.tracks.len()), item);
        self.current = index_after_reorder(self.current, from, to);
        self.shuffle_history.clear();
        true
    }

    pub(crate) fn remove(&mut self, index: usize, active: bool) -> QueueRemoval {
        if index >= self.tracks.len() {
            return QueueRemoval::NoPlaybackChange;
        }
        let was_current = active && index == self.current;
        self.tracks.remove(index);
        self.shuffle_history.clear();
        if was_current {
            if index < self.tracks.len() {
                self.current = index;
                QueueRemoval::PlayCurrent
            } else {
                self.current = self.tracks.len().saturating_sub(1);
                QueueRemoval::Stop
            }
        } else {
            if index < self.current {
                self.current = self.current.saturating_sub(1);
            }
            QueueRemoval::NoPlaybackChange
        }
    }

    pub(crate) fn clear(&mut self) {
        self.tracks.clear();
        self.current = 0;
        self.shuffle_history.clear();
    }

    pub(crate) fn manual_next(&mut self, random: u64) -> Option<Track> {
        if self.tracks.is_empty() {
            return None;
        }
        match self.mode {
            PlaybackMode::Shuffle => self.next_shuffled(random),
            PlaybackMode::Sequential | PlaybackMode::RepeatOne => {
                let next = (self.current + 1) % self.tracks.len();
                self.select_inner(next, true)
            }
        }
    }

    pub(crate) fn manual_previous(&mut self, random: u64) -> Option<Track> {
        if self.tracks.is_empty() {
            return None;
        }
        match self.mode {
            PlaybackMode::Shuffle => {
                while let Some(previous) = self.shuffle_history.pop() {
                    if previous < self.tracks.len() && previous != self.current {
                        return self.select_inner(previous, false);
                    }
                }
                let previous = shuffled_next_index(self.current, self.tracks.len(), random)?;
                self.select_inner(previous, false)
            }
            PlaybackMode::Sequential | PlaybackMode::RepeatOne => {
                let previous = if self.current == 0 {
                    self.tracks.len() - 1
                } else {
                    self.current - 1
                };
                self.select_inner(previous, true)
            }
        }
    }

    pub(crate) fn automatic_next(&mut self, random: u64) -> Option<Track> {
        if self.tracks.is_empty() {
            return None;
        }
        match self.mode {
            PlaybackMode::Sequential => {
                let next = self.current.saturating_add(1);
                (next < self.tracks.len()).then(|| self.select_inner(next, true))?
            }
            PlaybackMode::Shuffle => self.next_shuffled(random),
            PlaybackMode::RepeatOne => {
                self.select_inner(self.current.min(self.tracks.len() - 1), true)
            }
        }
    }

    pub(crate) fn replay_current(&mut self) -> Option<Track> {
        self.current_track().cloned()
    }

    fn next_shuffled(&mut self, random: u64) -> Option<Track> {
        let current = self.current.min(self.tracks.len().saturating_sub(1));
        let next = shuffled_next_index(current, self.tracks.len(), random)?;
        if next != current {
            self.shuffle_history.push(current);
        }
        self.select_inner(next, false)
    }
}

impl Index<usize> for PlaybackQueue {
    type Output = Track;

    fn index(&self, index: usize) -> &Self::Output {
        &self.tracks[index]
    }
}

fn index_after_reorder(current: usize, from: usize, to: usize) -> usize {
    if from == current {
        to
    } else if from < current && to >= current {
        current.saturating_sub(1)
    } else if from > current && to <= current {
        current.saturating_add(1)
    } else {
        current
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::playback::mode::shuffle_random;

    fn track(mid: &str) -> Track {
        Track {
            mid: mid.into(),
            title: mid.into(),
            ..Track::default()
        }
    }

    fn queue(mids: &[&str], index: usize, mode: PlaybackMode) -> PlaybackQueue {
        let mut queue = PlaybackQueue::new(mode);
        queue.replace(mids.iter().map(|mid| track(mid)).collect(), index);
        queue
    }

    #[test]
    fn reorder_tracks_current_index() {
        let mut queue = queue(&["a", "b", "c", "d"], 2, PlaybackMode::Sequential);
        assert!(queue.reorder(0, 2));
        assert_eq!(
            queue
                .tracks
                .iter()
                .map(|t| t.mid.as_str())
                .collect::<Vec<_>>(),
            vec!["b", "c", "a", "d"]
        );
        assert_eq!(queue.current_index(), 1);
        assert!(queue.reorder(3, 0));
        assert_eq!(queue.current_index(), 2);
    }

    #[test]
    fn remove_adjusts_current_for_non_current_items() {
        let mut queue = queue(&["a", "b", "c", "d"], 3, PlaybackMode::Sequential);
        assert_eq!(queue.remove(1, true), QueueRemoval::NoPlaybackChange);
        assert_eq!(queue.current_index(), 2);
        assert_eq!(queue.remove(3, true), QueueRemoval::NoPlaybackChange);
        assert_eq!(queue.current_index(), 2);
    }

    #[test]
    fn removing_current_item_selects_next_or_stops() {
        let mut queue = queue(&["a", "b", "c"], 1, PlaybackMode::Sequential);
        assert_eq!(queue.remove(1, true), QueueRemoval::PlayCurrent);
        assert_eq!(queue.current_track().unwrap().mid, "c");
        assert_eq!(queue.remove(1, true), QueueRemoval::Stop);
        assert_eq!(queue.current_index(), 0);
    }

    #[test]
    fn move_after_current_reorders_around_active_item() {
        let mut queue = queue(&["a", "b", "c", "d"], 2, PlaybackMode::Sequential);
        assert!(queue.move_after_current(0, true));
        assert_eq!(
            queue
                .tracks
                .iter()
                .map(|t| t.mid.as_str())
                .collect::<Vec<_>>(),
            vec!["b", "c", "a", "d"]
        );
        assert_eq!(queue.current_index(), 1);
        assert!(!queue.move_after_current(1, true));
    }

    #[test]
    fn shuffle_history_supports_previous_without_repeating_current() {
        let mut queue = queue(&["a", "b", "c", "d", "e"], 2, PlaybackMode::Shuffle);
        let first = queue.manual_next(0).unwrap();
        let second = queue.manual_next(0).unwrap();
        let previous = queue.manual_previous(0).unwrap();
        assert_ne!(first.mid, "c");
        assert_ne!(second.mid, first.mid);
        assert_eq!(previous.mid, first.mid);
    }

    #[test]
    fn sequential_advance_stops_at_end() {
        let mut queue = queue(&["a", "b"], 1, PlaybackMode::Sequential);
        assert!(queue.automatic_next(shuffle_random()).is_none());
        assert_eq!(queue.manual_next(shuffle_random()).unwrap().mid, "a");
    }

    #[test]
    fn repeat_one_automatic_advance_keeps_current_track() {
        let mut queue = queue(&["a", "b", "c"], 1, PlaybackMode::RepeatOne);
        let replayed = queue.automatic_next(123).unwrap();
        assert_eq!(replayed.mid, "b");
        assert_eq!(queue.current_index(), 1);
    }

    #[test]
    fn shuffle_automatic_advance_picks_a_different_track_and_records_history() {
        let mut queue = queue(&["a", "b", "c", "d"], 2, PlaybackMode::Shuffle);
        let next = queue.automatic_next(0).unwrap();
        assert_ne!(next.mid, "c");
        assert_eq!(queue.current_track().unwrap().mid, next.mid);
        let previous = queue.manual_previous(0).unwrap();
        assert_eq!(previous.mid, "c");
    }
}
