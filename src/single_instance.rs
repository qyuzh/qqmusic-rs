use crate::tray::TrayCommand;

pub enum Claim {
    Primary(InstanceGuard),
    Existing,
}

#[cfg(unix)]
mod platform {
    use std::fs;
    use std::io::{self, Read as _, Write as _};
    use std::net::Shutdown;
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread::{self, JoinHandle};
    use std::time::Duration;

    use super::Claim;
    use crate::tray::TrayCommand;

    pub struct InstanceGuard {
        socket_path: PathBuf,
        stop: Arc<AtomicBool>,
        thread: Option<JoinHandle<()>>,
    }

    impl Drop for InstanceGuard {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::SeqCst);
            // Wake the blocking accept() call before removing the socket file.
            let _ = UnixStream::connect(&self.socket_path);
            if let Some(thread) = self.thread.take() {
                let _ = thread.join();
            }
            let _ = fs::remove_file(&self.socket_path);
        }
    }

    pub fn claim(command_tx: async_channel::Sender<TrayCommand>) -> io::Result<Claim> {
        let socket_path = socket_path()?;
        if let Some(parent) = socket_path.parent() {
            fs::create_dir_all(parent)?;
        }

        for attempt in 0..5 {
            match UnixListener::bind(&socket_path) {
                Ok(listener) => {
                    let guard = start_listener(listener, socket_path.clone(), command_tx)?;
                    return Ok(Claim::Primary(guard));
                }
                Err(error) if error.kind() == io::ErrorKind::AddrInUse => {
                    if notify_existing(&socket_path).is_ok() {
                        return Ok(Claim::Existing);
                    }
                    if attempt < 4 {
                        thread::sleep(Duration::from_millis(100));
                        continue;
                    }
                    // The socket is stale: nobody answered and bind still failed.
                    let _ = fs::remove_file(&socket_path);
                    let listener = UnixListener::bind(&socket_path)?;
                    let guard = start_listener(listener, socket_path.clone(), command_tx)?;
                    return Ok(Claim::Primary(guard));
                }
                Err(error) => return Err(error),
            }
        }
        unreachable!("single-instance bind loop always returns")
    }

    fn start_listener(
        listener: UnixListener,
        socket_path: PathBuf,
        command_tx: async_channel::Sender<TrayCommand>,
    ) -> io::Result<InstanceGuard> {
        let stop = Arc::new(AtomicBool::new(false));
        let thread_stop = stop.clone();
        let thread = thread::Builder::new()
            .name("qqmusic-single-instance".into())
            .spawn(move || {
                for stream in listener.incoming() {
                    if thread_stop.load(Ordering::SeqCst) {
                        break;
                    }
                    let Ok(mut stream) = stream else {
                        continue;
                    };
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
                    let mut command = String::new();
                    if stream.read_to_string(&mut command).is_err() {
                        continue;
                    }
                    let response = match command.trim() {
                        "SHOW" => {
                            let _ = command_tx.try_send(TrayCommand::ShowWindow);
                            b"OK\n".as_slice()
                        }
                        "PING" => b"OK\n".as_slice(),
                        "QUIT" => {
                            let _ = command_tx.try_send(TrayCommand::Quit);
                            b"OK\n".as_slice()
                        }
                        _ => b"ERR\n".as_slice(),
                    };
                    let _ = stream.write_all(response);
                }
            })?;

        Ok(InstanceGuard {
            socket_path,
            stop,
            thread: Some(thread),
        })
    }

    fn notify_existing(socket_path: &Path) -> io::Result<()> {
        let mut stream = UnixStream::connect(socket_path)?;
        stream.set_read_timeout(Some(Duration::from_secs(2)))?;
        stream.set_write_timeout(Some(Duration::from_secs(2)))?;
        stream.write_all(b"SHOW\n")?;
        stream.shutdown(Shutdown::Write)?;
        let mut response = String::new();
        stream.read_to_string(&mut response)?;
        if response.trim() == "OK" {
            Ok(())
        } else {
            Err(io::Error::other("existing instance rejected wake request"))
        }
    }

    fn socket_path() -> io::Result<PathBuf> {
        let base = dirs::runtime_dir()
            .or_else(|| dirs::cache_dir().map(|path| path.join("run")))
            .unwrap_or_else(std::env::temp_dir);
        Ok(base.join("qqmusic-rs").join("instance.sock"))
    }
}

#[cfg(unix)]
pub use platform::InstanceGuard;

#[cfg(not(unix))]
pub struct InstanceGuard;

#[cfg(unix)]
pub fn claim(command_tx: async_channel::Sender<TrayCommand>) -> std::io::Result<Claim> {
    platform::claim(command_tx)
}

#[cfg(not(unix))]
pub fn claim(_command_tx: async_channel::Sender<TrayCommand>) -> std::io::Result<Claim> {
    Ok(Claim::Primary(InstanceGuard))
}
