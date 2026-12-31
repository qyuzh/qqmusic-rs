use crate::tray::TrayCommand;

/// Outcome of trying to acquire single-instance ownership for this process.
///
/// `Primary` means this process owns the instance lock and must keep its
/// [`InstanceGuard`] alive for the lifetime of the desktop process. `Existing`
/// means a live primary accepted the activation request; the current process
/// should exit instead of starting a second UI.
pub enum Claim {
    /// This process became the single primary instance.
    Primary(InstanceGuard),
    /// An existing primary instance was notified and activated.
    Existing,
}

#[cfg(unix)]
mod platform {
    use std::fs::{self, File, OpenOptions, TryLockError};
    use std::io::{self, Read as _, Write as _};
    use std::net::Shutdown;
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc;
    use std::thread::{self, JoinHandle};
    use std::time::{Duration, Instant};

    use super::Claim;
    use crate::tray::TrayCommand;

    const CLAIM_RETRY_DELAY: Duration = Duration::from_millis(25);
    const CLAIM_TIMEOUT: Duration = Duration::from_secs(3);
    const LISTENER_POLL_INTERVAL: Duration = Duration::from_millis(20);
    const CONNECTION_TIMEOUT: Duration = Duration::from_millis(500);
    const SHOW_ACK_TIMEOUT: Duration = Duration::from_millis(1500);
    // GNOME launches desktop applications inside a transient systemd scope.
    // A forwarding process that exits too quickly can race scope attachment
    // and make the launcher report a failed start even after the primary was
    // activated. Keep it alive briefly; the user-visible activation already
    // happened before this delay.
    const FORWARD_EXIT_GRACE: Duration = Duration::from_millis(100);

    pub struct InstanceGuard {
        socket_path: PathBuf,
        // Held for the lifetime of the primary instance. The kernel releases
        // it automatically on crash, while graceful shutdown releases it only
        // after the socket path has been removed.
        lock_file: Option<File>,
        stop: Arc<AtomicBool>,
        thread: Option<JoinHandle<()>>,
    }

    impl InstanceGuard {
        /// Stops accepting wake requests, removes the socket and releases the
        /// primary-instance lock so a successor can take over immediately.
        pub fn shutdown(&mut self) {
            if self.stop.swap(true, Ordering::SeqCst) {
                return;
            }
            if let Some(thread) = self.thread.take() {
                let _ = thread.join();
            }
            match fs::remove_file(&self.socket_path) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => {
                    tracing::warn!(
                        error = %error,
                        path = %self.socket_path.display(),
                        "failed to remove single-instance socket"
                    );
                }
            }
            // The lock file itself is intentionally kept: unlinking a lock file
            // while other processes are waiting on it creates split-brain locks.
            self.lock_file.take();
        }
    }

    impl Drop for InstanceGuard {
        fn drop(&mut self) {
            self.shutdown();
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum WakeOutcome {
        Activated,
        Retry,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum ProbeResult {
        Absent,
        Live,
        Transitioning,
    }

    pub fn claim(
        command_tx: async_channel::Sender<TrayCommand>,
        quitting: Arc<AtomicBool>,
    ) -> io::Result<Claim> {
        claim_at(socket_path()?, command_tx, quitting)
    }

    fn claim_at(
        socket_path: PathBuf,
        command_tx: async_channel::Sender<TrayCommand>,
        quitting: Arc<AtomicBool>,
    ) -> io::Result<Claim> {
        if let Some(parent) = socket_path.parent() {
            fs::create_dir_all(parent)?;
        }

        let lock_path = socket_path.with_extension("lock");
        let lock_file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&lock_path)?;
        let deadline = Instant::now() + CLAIM_TIMEOUT;

        loop {
            let issue = match probe_listener(&socket_path)? {
                ProbeResult::Live => match notify_existing(&socket_path) {
                    Ok(WakeOutcome::Activated) => {
                        thread::sleep(FORWARD_EXIT_GRACE);
                        return Ok(Claim::Existing);
                    }
                    Ok(WakeOutcome::Retry) => "existing instance was still transitioning".into(),
                    Err(error) => error.to_string(),
                },
                ProbeResult::Transitioning => {
                    "existing instance was still starting or shutting down".into()
                }
                ProbeResult::Absent => match lock_file.try_lock() {
                    Ok(()) => {
                        // A legacy build may still own the socket without using
                        // our lock file. Re-check before replacing the pathname.
                        if probe_listener(&socket_path)? == ProbeResult::Absent {
                            let guard = bind_primary(socket_path, lock_file, command_tx, quitting)?;
                            return Ok(Claim::Primary(guard));
                        }
                        lock_file.unlock()?;
                        "a live instance owns the socket".into()
                    }
                    Err(TryLockError::WouldBlock) => {
                        "primary instance is starting or shutting down".into()
                    }
                    Err(TryLockError::Error(error)) => return Err(error),
                },
            };

            if Instant::now() >= deadline {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    format!("existing instance did not become ready: {issue}"),
                ));
            }
            thread::sleep(CLAIM_RETRY_DELAY);
        }
    }

    fn probe_listener(socket_path: &Path) -> io::Result<ProbeResult> {
        let mut stream = match UnixStream::connect(socket_path) {
            Ok(stream) => stream,
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
                ) =>
            {
                return Ok(ProbeResult::Absent);
            }
            Err(error) => return Err(error),
        };
        stream.set_read_timeout(Some(CONNECTION_TIMEOUT))?;
        stream.set_write_timeout(Some(CONNECTION_TIMEOUT))?;
        stream.write_all(b"PING\n")?;
        stream.shutdown(Shutdown::Write)?;

        let mut response = String::new();
        match stream.read_to_string(&mut response) {
            Ok(_) if response.trim() == "OK" => Ok(ProbeResult::Live),
            Ok(_) => Ok(ProbeResult::Transitioning),
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::ConnectionReset
                        | io::ErrorKind::UnexpectedEof
                        | io::ErrorKind::TimedOut
                        | io::ErrorKind::WouldBlock
                ) =>
            {
                Ok(ProbeResult::Transitioning)
            }
            Err(error) => Err(error),
        }
    }

    fn bind_primary(
        socket_path: PathBuf,
        lock_file: File,
        command_tx: async_channel::Sender<TrayCommand>,
        quitting: Arc<AtomicBool>,
    ) -> io::Result<InstanceGuard> {
        // The lock proves no live primary owns this path. Any socket left here
        // is therefore stale (for example after a crash) and can be replaced.
        match fs::remove_file(&socket_path) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }

        let listener = UnixListener::bind(&socket_path)?;
        listener.set_nonblocking(true)?;
        let stop = Arc::new(AtomicBool::new(false));
        let thread_stop = stop.clone();
        let thread = match thread::Builder::new()
            .name("qqmusic-single-instance".into())
            .spawn(move || listen_loop(listener, command_tx, quitting, thread_stop))
        {
            Ok(thread) => thread,
            Err(error) => {
                let _ = fs::remove_file(&socket_path);
                return Err(error);
            }
        };

        Ok(InstanceGuard {
            socket_path,
            lock_file: Some(lock_file),
            stop,
            thread: Some(thread),
        })
    }

    fn listen_loop(
        listener: UnixListener,
        command_tx: async_channel::Sender<TrayCommand>,
        quitting: Arc<AtomicBool>,
        stop: Arc<AtomicBool>,
    ) {
        while !stop.load(Ordering::SeqCst) {
            match listener.accept() {
                Ok((stream, _)) => {
                    handle_connection(stream, &command_tx, &quitting, &stop);
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    thread::sleep(LISTENER_POLL_INTERVAL);
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => {
                    tracing::warn!(error = %error, "single-instance accept failed");
                    thread::sleep(LISTENER_POLL_INTERVAL);
                }
            }
        }
    }

    fn handle_connection(
        mut stream: UnixStream,
        command_tx: &async_channel::Sender<TrayCommand>,
        quitting: &AtomicBool,
        stop: &AtomicBool,
    ) {
        let _ = stream.set_nonblocking(false);
        let _ = stream.set_read_timeout(Some(CONNECTION_TIMEOUT));
        let _ = stream.set_write_timeout(Some(CONNECTION_TIMEOUT));

        let mut command = String::new();
        if stream.read_to_string(&mut command).is_err() {
            return;
        }

        let response = if stop.load(Ordering::SeqCst) || quitting.load(Ordering::SeqCst) {
            b"RETRY\n".as_slice()
        } else {
            match command.trim() {
                "SHOW" => {
                    let (ack_tx, ack_rx) = mpsc::sync_channel(1);
                    if command_tx
                        .try_send(TrayCommand::ShowWindow {
                            acknowledged: Some(ack_tx),
                        })
                        .is_ok()
                    {
                        match ack_rx.recv_timeout(SHOW_ACK_TIMEOUT) {
                            Ok(()) => b"OK\n".as_slice(),
                            Err(_) => b"RETRY\n".as_slice(),
                        }
                    } else {
                        b"ERR\n".as_slice()
                    }
                }
                "PING" => b"OK\n".as_slice(),
                "QUIT" => {
                    quitting.store(true, Ordering::SeqCst);
                    let _ = command_tx.try_send(TrayCommand::Quit);
                    b"OK\n".as_slice()
                }
                _ => b"ERR\n".as_slice(),
            }
        };
        let _ = stream.write_all(response);
    }

    fn notify_existing(socket_path: &Path) -> io::Result<WakeOutcome> {
        let mut stream = match UnixStream::connect(socket_path) {
            Ok(stream) => stream,
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
                ) =>
            {
                return Ok(WakeOutcome::Retry);
            }
            Err(error) => return Err(error),
        };
        stream.set_read_timeout(Some(Duration::from_secs(2)))?;
        stream.set_write_timeout(Some(Duration::from_secs(2)))?;
        stream.write_all(b"SHOW\n")?;
        stream.shutdown(Shutdown::Write)?;

        let mut response = String::new();
        match stream.read_to_string(&mut response) {
            Ok(_) => match response.trim() {
                "OK" => Ok(WakeOutcome::Activated),
                "" | "RETRY" => Ok(WakeOutcome::Retry),
                other => Err(io::Error::other(format!(
                    "existing instance returned an unexpected response: {other:?}"
                ))),
            },
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::ConnectionReset
                        | io::ErrorKind::UnexpectedEof
                        | io::ErrorKind::TimedOut
                        | io::ErrorKind::WouldBlock
                ) =>
            {
                Ok(WakeOutcome::Retry)
            }
            Err(error) => Err(error),
        }
    }

    fn socket_path() -> io::Result<PathBuf> {
        let base = dirs::runtime_dir()
            .or_else(|| dirs::cache_dir().map(|path| path.join("run")))
            .unwrap_or_else(std::env::temp_dir);
        Ok(base.join("qqmusic-rs").join("instance.sock"))
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn wait_for_command(receiver: &async_channel::Receiver<TrayCommand>) -> TrayCommand {
            let deadline = Instant::now() + Duration::from_secs(2);
            loop {
                match receiver.try_recv() {
                    Ok(command) => return command,
                    Err(async_channel::TryRecvError::Empty) if Instant::now() < deadline => {
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(error) => panic!("single-instance command was not delivered: {error}"),
                }
            }
        }

        fn acknowledge_show(command: TrayCommand) {
            match command {
                TrayCommand::ShowWindow {
                    acknowledged: Some(acknowledged),
                } => acknowledged.send(()).unwrap(),
                other => panic!("expected ShowWindow with acknowledgement, got {other:?}"),
            }
        }

        #[test]
        fn explicit_shutdown_releases_socket_without_clobbering_new_instance() {
            let temp = tempfile::tempdir().unwrap();
            let path = temp.path().join("instance.sock");
            let (command_tx, command_rx) = async_channel::unbounded();
            let quitting = Arc::new(AtomicBool::new(false));

            let Claim::Primary(mut old) =
                claim_at(path.clone(), command_tx.clone(), quitting.clone()).unwrap()
            else {
                panic!("first claim should be primary");
            };
            old.shutdown();
            assert!(!path.exists());

            let Claim::Primary(new) =
                claim_at(path.clone(), command_tx.clone(), quitting.clone()).unwrap()
            else {
                panic!("restarted instance should become primary immediately");
            };
            drop(old);
            assert!(path.exists(), "old guard must not remove the new socket");

            let (result_tx, result_rx) = mpsc::channel();
            let claim_path = path.clone();
            let claim_tx = command_tx;
            let claim_quitting = quitting;
            let claimant = thread::spawn(move || {
                let result = claim_at(claim_path, claim_tx, claim_quitting);
                result_tx.send(result).unwrap();
            });
            acknowledge_show(wait_for_command(&command_rx));
            let claim = result_rx
                .recv_timeout(Duration::from_secs(3))
                .expect("second claim should complete")
                .unwrap();
            assert!(matches!(claim, Claim::Existing));
            claimant.join().unwrap();

            drop(new);
            assert!(!path.exists());
        }

        #[test]
        fn quit_request_immediately_marks_instance_as_shutting_down() {
            let temp = tempfile::tempdir().unwrap();
            let path = temp.path().join("instance.sock");
            let (command_tx, command_rx) = async_channel::unbounded();
            let quitting = Arc::new(AtomicBool::new(false));

            let Claim::Primary(mut guard) =
                claim_at(path.clone(), command_tx, quitting.clone()).unwrap()
            else {
                panic!("first claim should be primary");
            };

            let mut stream = UnixStream::connect(&path).unwrap();
            stream.write_all(b"QUIT\n").unwrap();
            stream.shutdown(Shutdown::Write).unwrap();
            let mut response = String::new();
            stream.read_to_string(&mut response).unwrap();
            assert_eq!(response, "OK\n");
            assert!(quitting.load(Ordering::SeqCst));
            assert!(matches!(wait_for_command(&command_rx), TrayCommand::Quit));
            assert_eq!(notify_existing(&path).unwrap(), WakeOutcome::Retry);

            guard.shutdown();
            assert!(!path.exists());
        }

        #[test]
        fn activation_reply_waits_for_ui_acknowledgement() {
            let temp = tempfile::tempdir().unwrap();
            let path = temp.path().join("instance.sock");
            let (command_tx, command_rx) = async_channel::unbounded();
            let quitting = Arc::new(AtomicBool::new(false));

            let Claim::Primary(_guard) = claim_at(path.clone(), command_tx, quitting).unwrap()
            else {
                panic!("first claim should be primary");
            };

            let (result_tx, result_rx) = mpsc::channel();
            let notify_path = path.clone();
            let notifier = thread::spawn(move || {
                result_tx.send(notify_existing(&notify_path)).unwrap();
            });

            let command = wait_for_command(&command_rx);
            thread::sleep(Duration::from_millis(50));
            assert!(
                matches!(result_rx.try_recv(), Err(mpsc::TryRecvError::Empty)),
                "wake request must not be acknowledged before the UI confirms the window"
            );
            acknowledge_show(command);
            let outcome = result_rx
                .recv_timeout(Duration::from_secs(2))
                .expect("wake request should finish after acknowledgement")
                .unwrap();
            assert_eq!(outcome, WakeOutcome::Activated);
            notifier.join().unwrap();
        }

        #[test]
        fn stale_socket_is_replaced_after_previous_owner_crashed() {
            let temp = tempfile::tempdir().unwrap();
            let path = temp.path().join("instance.sock");
            let stale = UnixListener::bind(&path).unwrap();
            drop(stale);
            assert!(path.exists());

            let (command_tx, command_rx) = async_channel::unbounded();
            let quitting = Arc::new(AtomicBool::new(false));
            let Claim::Primary(mut guard) = claim_at(path.clone(), command_tx, quitting).unwrap()
            else {
                panic!("stale socket should be replaced by a new primary");
            };

            let mut stream = UnixStream::connect(&path).unwrap();
            stream.write_all(b"PING\n").unwrap();
            stream.shutdown(Shutdown::Write).unwrap();
            let mut response = String::new();
            stream.read_to_string(&mut response).unwrap();
            assert_eq!(response, "OK\n");
            assert!(command_rx.try_recv().is_err());
            guard.shutdown();
        }

        #[test]
        fn immediate_restart_waits_for_old_primary_and_keeps_new_socket() {
            let temp = tempfile::tempdir().unwrap();
            let path = temp.path().join("instance.sock");
            let (command_tx, command_rx) = async_channel::unbounded();
            let old_quitting = Arc::new(AtomicBool::new(false));

            let Claim::Primary(mut old) =
                claim_at(path.clone(), command_tx, old_quitting.clone()).unwrap()
            else {
                panic!("first claim should be primary");
            };

            // Simulate the tray quit callback marking the old process as
            // quitting before the GPUI thread has processed TrayCommand::Quit.
            old_quitting.store(true, Ordering::SeqCst);
            let (result_tx, result_rx) = mpsc::channel();
            let claim_path = path.clone();
            let new_quitting = Arc::new(AtomicBool::new(false));
            let claimant = thread::spawn(move || {
                let (command_tx, _command_rx) = async_channel::unbounded();
                let result = claim_at(claim_path, command_tx, new_quitting);
                result_tx.send(result).unwrap();
            });

            thread::sleep(Duration::from_millis(60));
            assert!(
                matches!(result_rx.try_recv(), Err(mpsc::TryRecvError::Empty)),
                "restart must not become primary while the old listener is shutting down"
            );

            old.shutdown();
            let new_claim = result_rx
                .recv_timeout(Duration::from_secs(2))
                .expect("restart should take over after old shutdown")
                .unwrap();
            let Claim::Primary(mut new) = new_claim else {
                panic!("restart should become primary");
            };
            assert!(path.exists());

            let mut stream = UnixStream::connect(&path).unwrap();
            stream.write_all(b"PING\n").unwrap();
            stream.shutdown(Shutdown::Write).unwrap();
            let mut response = String::new();
            stream.read_to_string(&mut response).unwrap();
            assert_eq!(response, "OK\n");
            assert!(command_rx.try_recv().is_err());

            // Dropping the old guard after the successor has bound must be a no-op.
            drop(old);
            assert!(path.exists());
            new.shutdown();
            claimant.join().unwrap();
        }

        #[test]
        fn live_legacy_socket_is_woken_instead_of_replaced() {
            let temp = tempfile::tempdir().unwrap();
            let path = temp.path().join("instance.sock");
            let listener = UnixListener::bind(&path).unwrap();
            let server = thread::spawn(move || {
                for expected in ["PING", "SHOW"] {
                    let (mut stream, _) = listener.accept().unwrap();
                    let mut command = String::new();
                    stream.read_to_string(&mut command).unwrap();
                    assert_eq!(command.trim(), expected);
                    stream.write_all(b"OK\n").unwrap();
                }
            });

            let (command_tx, _command_rx) = async_channel::unbounded();
            let quitting = Arc::new(AtomicBool::new(false));
            let claim = claim_at(path.clone(), command_tx, quitting).unwrap();
            assert!(matches!(claim, Claim::Existing));
            assert!(path.exists(), "legacy socket must stay untouched");
            server.join().unwrap();
        }
    }
}

#[cfg(unix)]
pub use platform::InstanceGuard;

#[cfg(not(unix))]
pub struct InstanceGuard;

#[cfg(not(unix))]
impl InstanceGuard {
    pub fn shutdown(&mut self) {}
}

#[cfg(unix)]
pub fn claim(
    command_tx: async_channel::Sender<TrayCommand>,
    quitting: std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> std::io::Result<Claim> {
    platform::claim(command_tx, quitting)
}

#[cfg(not(unix))]
pub fn claim(
    _command_tx: async_channel::Sender<TrayCommand>,
    _quitting: std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> std::io::Result<Claim> {
    Ok(Claim::Primary(InstanceGuard))
}
