#[cfg(feature = "desktop")]
extern crate gpui_kit as gpui;

pub mod app_services;
pub mod audio;
pub mod audio_cache;
pub mod lyrics;
// The headless build only uses the async cache persistence helpers; these sync
// helpers are consumed by desktop preferences and unit tests.
#[cfg_attr(not(feature = "desktop"), allow(dead_code))]
mod persistence;
// Playback state is covered by unit tests and consumed by the desktop UI; a
// headless non-test build intentionally leaves that surface unused.
#[cfg_attr(not(feature = "desktop"), allow(dead_code, unused_imports))]
pub mod playback;
pub mod qqmusic;
pub mod session;
pub mod session_manager;
pub mod session_supervisor;
pub mod track_audio;
pub mod wechat_login;

#[cfg(feature = "desktop")]
pub mod app_command;
#[cfg(feature = "desktop")]
pub mod bootstrap;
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
