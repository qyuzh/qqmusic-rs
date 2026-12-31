#[cfg(feature = "desktop")]
extern crate gpui_kit as gpui;

pub mod app_services;
pub mod audio;
pub mod audio_cache;
pub mod lyrics;
pub mod qqmusic;
pub mod session;
pub mod session_supervisor;

#[cfg(feature = "desktop")]
pub mod bootstrap;
#[cfg(feature = "desktop")]
mod playback_mode;
#[cfg(feature = "desktop")]
pub mod single_instance;
#[cfg(feature = "desktop")]
pub mod tray;
#[cfg(feature = "desktop")]
pub mod ui;
#[cfg(feature = "desktop")]
mod user_history;
#[cfg(feature = "desktop")]
mod window_layout;
