use std::path::PathBuf;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

use rodio::{Decoder, DeviceSinkBuilder, Player, Source as _};

#[derive(Debug, Clone)]
pub enum AudioCommand {
    PlayFile {
        path: PathBuf,
        start_position_ms: u64,
    },
    Toggle,
    Pause,
    Resume,
    Stop,
    SeekMs(u64),
    SetVolume(f32),
}

#[derive(Debug, Clone)]
pub enum AudioEvent {
    Started { duration_ms: u64 },
    Progress { position_ms: u64, duration_ms: u64 },
    Paused,
    Resumed,
    Stopped,
    Ended,
    Error(String),
    Unavailable(String),
}

#[derive(Clone)]
pub struct AudioHandle {
    command_tx: Sender<AudioCommand>,
}

impl AudioHandle {
    pub fn send(&self, command: AudioCommand) {
        let _ = self.command_tx.send(command);
    }
}

/// Start the audio worker on a dedicated OS thread.
///
/// Rodio/cpal playback objects are not meant to live on the GPUI thread. The
/// worker reports progress and lifecycle events through an async channel that
/// the UI can merge into its own event loop.
pub fn spawn_audio_service(event_tx: async_channel::Sender<AudioEvent>) -> AudioHandle {
    let (command_tx, command_rx) = mpsc::channel::<AudioCommand>();
    let thread_event_tx = event_tx.clone();
    let spawn_result = thread::Builder::new()
        .name("qqmusic-audio".into())
        .spawn(move || {
            if let Err(error) = audio_loop(command_rx, thread_event_tx.clone()) {
                let _ = thread_event_tx.try_send(AudioEvent::Unavailable(error));
            }
        });
    if let Err(error) = spawn_result {
        let _ = event_tx.try_send(AudioEvent::Unavailable(format!(
            "failed to start audio thread: {error}"
        )));
    }
    AudioHandle { command_tx }
}

fn audio_loop(
    command_rx: mpsc::Receiver<AudioCommand>,
    event_tx: async_channel::Sender<AudioEvent>,
) -> Result<(), String> {
    let sink = DeviceSinkBuilder::open_default_sink()
        .map_err(|error| format!("audio output unavailable: {error}"))?;
    let mixer = sink.mixer();

    let mut player: Option<Player> = None;
    let mut duration_ms = 0u64;
    let mut ended = false;
    let mut volume = 1.0f32;
    let mut last_progress = Instant::now();

    loop {
        if let Some(active) = player.as_ref() {
            if !ended && active.empty() {
                ended = true;
                let _ = event_tx.try_send(AudioEvent::Ended);
            }
            if last_progress.elapsed() >= Duration::from_millis(200) {
                last_progress = Instant::now();
                let position_ms = active.get_pos().as_millis().min(u64::MAX as u128) as u64;
                let _ = event_tx.try_send(AudioEvent::Progress {
                    position_ms,
                    duration_ms,
                });
            }
        }

        match command_rx.recv_timeout(Duration::from_millis(100)) {
            Ok(AudioCommand::PlayFile {
                path,
                start_position_ms,
            }) => {
                let file = match std::fs::File::open(&path) {
                    Ok(file) => file,
                    Err(error) => {
                        let _ = event_tx.try_send(AudioEvent::Error(format!(
                            "open audio file failed: {error}"
                        )));
                        continue;
                    }
                };
                let decoder = match Decoder::try_from(file) {
                    Ok(decoder) => decoder,
                    Err(error) => {
                        let _ = event_tx
                            .try_send(AudioEvent::Error(format!("decode audio failed: {error}")));
                        continue;
                    }
                };
                duration_ms = decoder
                    .total_duration()
                    .map(|duration| duration.as_millis().min(u64::MAX as u128) as u64)
                    .unwrap_or(0);
                let next_player = Player::connect_new(mixer);
                next_player.pause();
                next_player.set_volume(volume);
                next_player.append(decoder);
                let start_position_ms = if start_position_ms > 0 {
                    match next_player.try_seek(Duration::from_millis(start_position_ms)) {
                        Ok(()) => start_position_ms,
                        Err(error) => {
                            tracing::warn!(
                                error = %error,
                                "failed to resume playback position; starting from beginning"
                            );
                            0
                        }
                    }
                } else {
                    0
                };
                next_player.play();
                player = Some(next_player);
                ended = false;
                last_progress = Instant::now();
                let _ = event_tx.try_send(AudioEvent::Started { duration_ms });
                let _ = event_tx.try_send(AudioEvent::Progress {
                    position_ms: start_position_ms,
                    duration_ms,
                });
            }
            Ok(AudioCommand::Toggle) => match player.as_ref() {
                Some(active) if active.is_paused() => {
                    active.play();
                    let _ = event_tx.try_send(AudioEvent::Resumed);
                }
                Some(active) => {
                    active.pause();
                    let _ = event_tx.try_send(AudioEvent::Paused);
                }
                None => {}
            },
            Ok(AudioCommand::Pause) => {
                if let Some(active) = player.as_ref() {
                    active.pause();
                    let _ = event_tx.try_send(AudioEvent::Paused);
                }
            }
            Ok(AudioCommand::Resume) => {
                if let Some(active) = player.as_ref() {
                    active.play();
                    let _ = event_tx.try_send(AudioEvent::Resumed);
                }
            }
            Ok(AudioCommand::Stop) => {
                player = None;
                duration_ms = 0;
                ended = false;
                let _ = event_tx.try_send(AudioEvent::Stopped);
                let _ = event_tx.try_send(AudioEvent::Progress {
                    position_ms: 0,
                    duration_ms: 0,
                });
            }
            Ok(AudioCommand::SeekMs(position_ms)) => {
                if let Some(active) = player.as_ref() {
                    match active.try_seek(Duration::from_millis(position_ms)) {
                        Ok(()) => {
                            ended = false;
                            let _ = event_tx.try_send(AudioEvent::Progress {
                                position_ms,
                                duration_ms,
                            });
                        }
                        Err(error) => {
                            let _ = event_tx
                                .try_send(AudioEvent::Error(format!("seek failed: {error}")));
                        }
                    }
                }
            }
            Ok(AudioCommand::SetVolume(next_volume)) => {
                volume = next_volume.clamp(0.0, 1.5);
                if let Some(active) = player.as_ref() {
                    active.set_volume(volume);
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    Ok(())
}
