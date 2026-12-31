use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::SyncSender;
use std::sync::{Arc, LazyLock};

use image::GenericImageView as _;
use ksni::{Icon, MenuItem, Tray, TrayMethods, menu::StandardItem};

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
}

impl QqMusicTray {
    fn send(&self, command: TrayCommand) {
        let _ = self.command_tx.try_send(command);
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
                activate: Box::new(|tray: &mut Self, _| {
                    tray.send(TrayCommand::ShowWindow { acknowledged: None })
                }),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: "播放 / 暂停".into(),
                activate: Box::new(|tray: &mut Self, _| tray.send(TrayCommand::TogglePlayback)),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: "上一首".into(),
                activate: Box::new(|tray: &mut Self, _| tray.send(TrayCommand::PreviousTrack)),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: "下一首".into(),
                activate: Box::new(|tray: &mut Self, _| tray.send(TrayCommand::NextTrack)),
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: "退出 QQ Music RS".into(),
                activate: Box::new({
                    let quitting = self.quitting.clone();
                    move |tray: &mut Self, _| {
                        quitting.store(true, Ordering::SeqCst);
                        tray.send(TrayCommand::Quit);
                    }
                }),
                ..Default::default()
            }
            .into(),
        ]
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
