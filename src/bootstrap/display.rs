use std::ffi::OsStr;

use crate::gpui::{GraphicalEnvironment, WindowingRequest};

const DISPLAY_BACKEND_ENV: &str = "QQMUSIC_DISPLAY_BACKEND";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BackendPreference {
    Auto,
    Wayland,
    X11,
}

/// Applies an explicit display-backend override while leaving auto mode on Wayland first.
pub(super) fn preferred_windowing_request() -> Option<WindowingRequest> {
    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    {
        let mut environment = GraphicalEnvironment::detect();
        let has_x11 = non_empty(&environment.x11_display);
        match backend_preference(std::env::var_os(DISPLAY_BACKEND_ENV).as_deref()) {
            BackendPreference::Auto => None,
            BackendPreference::Wayland => Some(WindowingRequest::Windowed(environment)),
            BackendPreference::X11 if has_x11 => {
                if non_empty(&environment.wayland_display) {
                    tracing::info!("using explicitly requested X11 display backend");
                }
                environment.wayland_display = None;
                Some(WindowingRequest::Windowed(environment))
            }
            BackendPreference::X11 => {
                tracing::warn!("X11 display backend requested but DISPLAY is unavailable");
                None
            }
        }
    }

    #[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
    {
        let _ = DISPLAY_BACKEND_ENV;
        None
    }
}

/// Returns an X11 environment when auto mode can retry after Wayland surface failure.
pub(super) fn x11_fallback_request() -> Option<WindowingRequest> {
    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    {
        let mut environment = GraphicalEnvironment::detect();
        let requested = std::env::var_os(DISPLAY_BACKEND_ENV);
        if !should_fallback_to_x11(
            non_empty(&environment.wayland_display),
            non_empty(&environment.x11_display),
            requested.as_deref(),
        ) {
            return None;
        }
        environment.wayland_display = None;
        Some(WindowingRequest::Windowed(environment))
    }

    #[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
    {
        None
    }
}

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
fn non_empty(value: &Option<std::ffi::OsString>) -> bool {
    value.as_deref().is_some_and(|value| !value.is_empty())
}

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
fn backend_preference(requested: Option<&OsStr>) -> BackendPreference {
    match requested.and_then(OsStr::to_str).map(str::trim) {
        Some(value) if value.eq_ignore_ascii_case("wayland") => BackendPreference::Wayland,
        Some(value) if value.eq_ignore_ascii_case("x11") => BackendPreference::X11,
        _ => BackendPreference::Auto,
    }
}

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
fn should_fallback_to_x11(has_wayland: bool, has_x11: bool, requested: Option<&OsStr>) -> bool {
    has_wayland && has_x11 && backend_preference(requested) == BackendPreference::Auto
}

#[cfg(all(test, any(target_os = "linux", target_os = "freebsd")))]
mod tests {
    use super::*;

    #[test]
    fn auto_mode_keeps_wayland_first_and_only_falls_back_when_x11_exists() {
        assert_eq!(backend_preference(None), BackendPreference::Auto);
        assert!(should_fallback_to_x11(true, true, None));
        assert!(!should_fallback_to_x11(true, false, None));
        assert!(!should_fallback_to_x11(false, true, None));
    }

    #[test]
    fn explicit_backend_disables_automatic_fallback() {
        assert!(!should_fallback_to_x11(
            true,
            true,
            Some(OsStr::new("wayland"))
        ));
        assert!(!should_fallback_to_x11(true, true, Some(OsStr::new("x11"))));
    }
}
