//! Workspace page renderers.

use super::*;
use crate::audio_cache::AudioCacheEntry;
use crate::gpui::{AnyElement, Context, ObjectFit, div, img, px, rgb, rgba, uniform_list};
use gpui_kit::component::button::{Button, ButtonVariants as _};

mod album;
mod artist;
mod cache;
mod daily;
mod library;
mod search;
