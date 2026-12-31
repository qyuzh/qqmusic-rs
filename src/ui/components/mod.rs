use super::QqMusicApp;
use super::events::RightPanelTab;
use super::theme::*;
use crate::gpui::prelude::*;
use crate::gpui::{AnyElement, Context, ObjectFit, div, img, px, rgb, rgba};
use crate::qqmusic::{Album, Artist, Track};
use std::path::PathBuf;

mod cover;
mod layout;
mod metadata;
mod track_row;

pub(super) use track_row::TrackRowSource;
