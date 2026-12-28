#[cfg(feature = "desktop")]
extern crate gpui_kit as gpui;

pub mod audio;
pub mod lyrics;
pub mod qqmusic;
pub mod session;

#[cfg(feature = "desktop")]
pub mod bootstrap;
#[cfg(feature = "desktop")]
pub mod ui;
