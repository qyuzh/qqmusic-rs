use std::path::PathBuf;

use crate::gpui::{App, Rgba};
use gpui_kit::component::{Theme, ThemeMode};

pub(super) const fn hex_color(hex: u32) -> Rgba {
    let [_, r, g, b] = hex.to_be_bytes();
    Rgba {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a: 1.0,
    }
}

pub(super) const BG: Rgba = hex_color(0x090d12);
pub(super) const SIDEBAR: Rgba = hex_color(0x0d131b);
pub(super) const PANEL: Rgba = hex_color(0x111923);
pub(super) const CARD: Rgba = hex_color(0x162230);
pub(super) const CARD_HOVER: Rgba = hex_color(0x1c2b3d);
pub(super) const BORDER: Rgba = hex_color(0x223246);
pub(super) const TEXT: Rgba = hex_color(0xe8eef6);
pub(super) const MUTED: Rgba = hex_color(0x8ea0b7);
pub(super) const FAINT: Rgba = hex_color(0x60758d);
pub(super) const ACCENT: Rgba = hex_color(0x31c48d);
pub(super) const ACCENT_DARK: Rgba = hex_color(0x163a2d);
pub(super) const WARN: Rgba = hex_color(0xf8b84a);
pub(super) const DANGER: Rgba = hex_color(0xef6a6a);
pub(super) const PLAYER: Rgba = hex_color(0x0b1118);

pub(super) fn app_icon_path() -> PathBuf {
    let installed = PathBuf::from("/usr/share/icons/hicolor/128x128/apps/qqmusic-rs.png");
    if installed.exists() {
        installed
    } else {
        PathBuf::from(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/assets/icons/png/qqmusic-rs-128.png"
        ))
    }
}

pub(crate) fn configure_theme(cx: &mut App) {
    Theme::change(ThemeMode::Dark, None, cx);
    #[cfg(target_os = "linux")]
    {
        Theme::global_mut(cx).font_family = "Noto Sans CJK SC".into();
    }
    #[cfg(target_os = "macos")]
    {
        Theme::global_mut(cx).font_family = "PingFang SC".into();
    }
    #[cfg(target_os = "windows")]
    {
        Theme::global_mut(cx).font_family = "Microsoft YaHei".into();
    }
}
