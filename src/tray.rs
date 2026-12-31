use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::SyncSender;
use std::sync::{Arc, LazyLock};

use anyhow::{Context as _, Result, ensure};
use image::GenericImageView as _;
use ksni::{Icon, MenuItem, Orientation, Tray, TrayMethods, menu::StandardItem};

#[cfg(target_os = "linux")]
use x11rb::{
    connection::Connection as _,
    protocol::xproto::{
        Atom, ClientMessageEvent, ConnectionExt as _, CreateWindowAux, EventMask, Window,
        WindowClass,
    },
    rust_connection::RustConnection,
};

#[derive(Debug)]
pub enum TrayCommand {
    ShowWindow {
        /// Optional one-shot acknowledgement sent after the UI has shown and
        /// activated the main window. Single-instance wake requests use this
        /// to avoid reporting success before the window actually exists.
        acknowledged: Option<SyncSender<()>>,
    },
    TogglePlayback,
    PreviousTrack,
    NextTrack,
    Quit,
}

struct QqMusicTray {
    command_tx: async_channel::Sender<TrayCommand>,
    quitting: Arc<AtomicBool>,
    startup_notifications: Option<StartupNotificationCompleter>,
}

impl QqMusicTray {
    fn send(&self, command: TrayCommand) {
        let _ = self.command_tx.try_send(command);
    }

    /// Ends the launch-feedback sequence GNOME Shell creates for tray clicks.
    ///
    /// The AppIndicator extension asks us to accept an activation token before
    /// dispatching every menu item, including "Quit". Under GNOME on Wayland
    /// that token is an X11 startup-notification ID. Unless the sequence is
    /// completed, Mutter keeps a global `WAIT` cursor and shell app state
    /// `STARTING` for the 15-second startup timeout, so a later launch is
    /// ignored even after this process exits.
    fn complete_activation_token(&mut self, xdg_token: Option<String>) {
        let Some(token) = xdg_token else {
            return;
        };
        if self.startup_notifications.is_none() {
            match StartupNotificationCompleter::connect() {
                Ok(completer) => self.startup_notifications = Some(completer),
                Err(error) => {
                    tracing::warn!(
                        error = %error,
                        "failed to connect to X11 for tray startup notification"
                    );
                    return;
                }
            }
        }
        if let Some(completer) = self.startup_notifications.as_ref() {
            match completer.complete(&token) {
                Ok(()) => tracing::info!("completed tray startup notification"),
                Err(error) => {
                    tracing::warn!(error = %error, "failed to complete tray startup notification");
                    self.startup_notifications = None;
                }
            }
        }
    }
}

impl Tray for QqMusicTray {
    const MENU_ON_ACTIVATE: bool = true;

    fn id(&self) -> String {
        "qqmusic-rs".into()
    }

    fn title(&self) -> String {
        "QQ Music RS".into()
    }

    fn icon_pixmap(&self) -> Vec<Icon> {
        static ICON: LazyLock<Icon> = LazyLock::new(|| {
            let image =
                image::load_from_memory(include_bytes!("../assets/icons/png/qqmusic-rs-128.png"))
                    .expect("decode tray icon");
            let (width, height) = image.dimensions();
            let mut data = image.into_rgba8().into_vec();
            for pixel in data.as_chunks_mut::<4>().0 {
                pixel.rotate_right(1); // RGBA -> ARGB, required by StatusNotifierItem
            }
            Icon {
                width: width as i32,
                height: height as i32,
                data,
            }
        });
        vec![ICON.clone()]
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        vec![
            StandardItem {
                label: "显示主窗口".into(),
                activate: Box::new(|tray: &mut Self, token| {
                    tray.complete_activation_token(token);
                    tray.send(TrayCommand::ShowWindow { acknowledged: None })
                }),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: "播放 / 暂停".into(),
                activate: Box::new(|tray: &mut Self, token| {
                    tray.complete_activation_token(token);
                    tray.send(TrayCommand::TogglePlayback);
                }),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: "上一首".into(),
                activate: Box::new(|tray: &mut Self, token| {
                    tray.complete_activation_token(token);
                    tray.send(TrayCommand::PreviousTrack);
                }),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: "下一首".into(),
                activate: Box::new(|tray: &mut Self, token| {
                    tray.complete_activation_token(token);
                    tray.send(TrayCommand::NextTrack);
                }),
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: "退出 QQ Music RS".into(),
                activate: Box::new({
                    let quitting = self.quitting.clone();
                    move |tray: &mut Self, token| {
                        tray.complete_activation_token(token);
                        quitting.store(true, Ordering::SeqCst);
                        tray.send(TrayCommand::Quit);
                    }
                }),
                ..Default::default()
            }
            .into(),
        ]
    }

    fn secondary_activate(&mut self, _x: i32, _y: i32, xdg_token: Option<String>) {
        self.complete_activation_token(xdg_token);
    }

    fn scroll(&mut self, _delta: i32, _orientation: Orientation, xdg_token: Option<String>) {
        self.complete_activation_token(xdg_token);
    }
}

/// Start the Linux StatusNotifierItem service on a dedicated Tokio thread.
/// Failure is non-fatal: the app still runs normally if no tray host exists.
pub fn spawn_tray_service(
    command_tx: async_channel::Sender<TrayCommand>,
    quitting: Arc<AtomicBool>,
) {
    let spawn_result = std::thread::Builder::new()
        .name("qqmusic-tray".into())
        .spawn(move || {
            let runtime = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(runtime) => runtime,
                Err(error) => {
                    tracing::warn!(error = %error, "failed to create tray runtime");
                    return;
                }
            };
            runtime.block_on(async move {
                let tray = QqMusicTray {
                    command_tx,
                    quitting,
                    startup_notifications: None,
                };
                match tray.spawn().await {
                    Ok(_handle) => {
                        tracing::info!("StatusNotifierItem tray service started");
                        std::future::pending::<()>().await;
                    }
                    Err(error) => {
                        tracing::warn!(error = %error, "failed to start tray service");
                    }
                }
            });
        });
    if let Err(error) = spawn_result {
        tracing::warn!(error = %error, "failed to spawn tray thread");
    }
}

/// Completes GNOME's X11 startup-notification sequence for a tray activation.
///
/// The startup-notification protocol carries messages in 20-byte chunks over
/// `_NET_STARTUP_INFO_BEGIN` / `_NET_STARTUP_INFO` client messages sent to the
/// root window. Sending `remove: ID=<token>` makes libsn/Mutter complete the
/// launch feedback without needing a window to focus.
struct StartupNotificationCompleter {
    #[cfg(target_os = "linux")]
    connection: RustConnection,
    #[cfg(target_os = "linux")]
    root: Window,
    #[cfg(target_os = "linux")]
    message_window: Window,
    #[cfg(target_os = "linux")]
    begin_atom: Atom,
    #[cfg(target_os = "linux")]
    info_atom: Atom,
}

impl StartupNotificationCompleter {
    fn connect() -> Result<Self> {
        #[cfg(target_os = "linux")]
        {
            let (connection, screen_num) =
                x11rb::connect(None).context("connect to X11 display")?;
            let screen = connection
                .setup()
                .roots
                .get(screen_num)
                .context("X11 screen index out of range")?;
            let root = screen.root;
            let root_depth = screen.root_depth;
            let root_visual = screen.root_visual;
            let message_window = connection.generate_id().context("allocate X11 window")?;
            let aux = CreateWindowAux::new()
                .override_redirect(1u32)
                .event_mask(EventMask::PROPERTY_CHANGE | EventMask::STRUCTURE_NOTIFY);
            connection
                .create_window(
                    root_depth,
                    message_window,
                    root,
                    -100,
                    -100,
                    1,
                    1,
                    0,
                    WindowClass::COPY_FROM_PARENT,
                    root_visual,
                    &aux,
                )
                .context("create X11 startup notification window")?;
            let begin_atom = connection
                .intern_atom(false, b"_NET_STARTUP_INFO_BEGIN")
                .context("intern _NET_STARTUP_INFO_BEGIN")?
                .reply()
                .context("resolve _NET_STARTUP_INFO_BEGIN")?
                .atom;
            let info_atom = connection
                .intern_atom(false, b"_NET_STARTUP_INFO")
                .context("intern _NET_STARTUP_INFO")?
                .reply()
                .context("resolve _NET_STARTUP_INFO")?
                .atom;
            connection.flush().context("flush X11 setup")?;
            Ok(Self {
                connection,
                root,
                message_window,
                begin_atom,
                info_atom,
            })
        }
        #[cfg(not(target_os = "linux"))]
        {
            Ok(Self {})
        }
    }

    fn complete(&self, token: &str) -> Result<()> {
        ensure!(
            !token.as_bytes().contains(&0),
            "startup notification token contains a NUL byte"
        );
        let message = startup_remove_message(token);
        #[cfg(target_os = "linux")]
        {
            for (index, chunk) in message.chunks(20).enumerate() {
                let mut data = [0u8; 20];
                data[..chunk.len()].copy_from_slice(chunk);
                let atom = if index == 0 {
                    self.begin_atom
                } else {
                    self.info_atom
                };
                let event = ClientMessageEvent::new(8, self.message_window, atom, data);
                self.connection
                    .send_event(false, self.root, EventMask::PROPERTY_CHANGE, event)
                    .context("send X11 startup notification message")?;
            }
            self.connection
                .flush()
                .context("flush X11 startup notification message")?;
        }
        Ok(())
    }
}

fn startup_remove_message(token: &str) -> Vec<u8> {
    let mut message = Vec::with_capacity(b"remove: ID=".len() + token.len() + 1);
    message.extend_from_slice(b"remove: ID=");
    for byte in token.bytes() {
        if matches!(byte, b'\\' | b'"' | b' ') {
            message.push(b'\\');
        }
        message.push(byte);
    }
    message.push(0);
    message
}

#[cfg(test)]
mod tests {
    use super::startup_remove_message;

    #[test]
    fn startup_remove_message_ends_with_nul() {
        assert_eq!(
            startup_remove_message("test-id_SCREEN0_TIME123"),
            b"remove: ID=test-id_SCREEN0_TIME123\0"
        );
    }

    #[test]
    fn startup_remove_message_escapes_spaces_and_quotes() {
        assert_eq!(
            startup_remove_message("hello world\\\"quoted\""),
            b"remove: ID=hello\\ world\\\\\\\"quoted\\\"\0"
        );
    }
}
