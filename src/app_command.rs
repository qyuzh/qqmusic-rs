use std::sync::mpsc::SyncSender;

/// Commands delivered to the primary desktop process by external UI adapters.
///
/// Tray actions and single-instance activation both use this type, keeping their
/// transport details out of the bootstrap command loop and window lifecycle.
#[derive(Debug)]
pub enum AppCommand {
    /// Show and activate the main window, creating it when necessary.
    ShowWindow {
        /// Optional one-shot acknowledgement sent after the window has been
        /// shown and activated. Single-instance forwarding waits for this so it
        /// does not report success before the window actually exists.
        acknowledged: Option<SyncSender<()>>,
    },
    TogglePlayback,
    PreviousTrack,
    NextTrack,
    /// Stop application services and exit the process.
    Quit,
}
