use std::io;

use crate::app_command::AppCommand;

/// Result of resolving how a desktop launch participates in the single-instance
/// lifecycle.
///
/// `Primary` transfers ownership of the running primary service to bootstrap.
/// `Forwarded` and `ExistingTransitioning` mean this process must exit; only an
/// `Uncoordinated` launch continues without single-instance protection.
pub enum LaunchDecision {
    /// This process owns the desktop and must keep the primary service alive.
    Primary(PrimaryInstance),
    /// An existing primary acknowledged activation; this launch must exit.
    Forwarded,
    /// An existing primary did not become ready before the retry deadline.
    ExistingTransitioning(io::Error),
    /// Single-instance coordination failed; the desktop may run without it.
    Uncoordinated(io::Error),
}

enum LaunchResolution {
    Primary(PrimaryInstance),
    Forwarded,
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

    use super::{LaunchDecision, LaunchResolution};
    use crate::app_command::AppCommand;

    const RESOLVE_RETRY_DELAY: Duration = Duration::from_millis(25);
    const RESOLVE_TIMEOUT: Duration = Duration::from_secs(3);
    const LISTENER_POLL_INTERVAL: Duration = Duration::from_millis(20);
    const CONNECTION_TIMEOUT: Duration = Duration::from_millis(500);
    const SHOW_ACK_TIMEOUT: Duration = Duration::from_millis(1500);
    // GNOME launches desktop applications inside a transient systemd scope.
    // A forwarding process that exits too quickly can race scope attachment
    // and make the launcher report a failed start even after the primary was
    // activated. Keep it alive briefly; the user-visible activation already
    // happened before this delay.
    const FORWARD_EXIT_GRACE: Duration = Duration::from_millis(100);

    /// Running primary-instance service that owns the lock, socket listener and
    /// shutdown lifecycle until dropped or explicitly shut down.
    pub struct PrimaryInstance {
        socket_path: PathBuf,
        // Held for the lifetime of the primary instance. The kernel releases
        // it automatically on crash, while graceful shutdown releases it only
        // after the socket path has been removed.
        lock_file: Option<File>,
        stop: Arc<AtomicBool>,
        thread: Option<JoinHandle<()>>,
    }

    impl PrimaryInstance {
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

    impl Drop for PrimaryInstance {
        fn drop(&mut self) {
            self.shutdown();
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum ActivationOutcome {
        Activated,
        Absent,
        Busy,
    }

    /// Resolves this launch as primary ownership, forwarded activation, or a
    /// coordination failure that bootstrap may choose to continue without.
    pub fn resolve_launch(
        app_tx: async_channel::Sender<AppCommand>,
        quitting: Arc<AtomicBool>,
    ) -> LaunchDecision {
        let resolution = socket_path().and_then(|path| resolve_launch_at(path, app_tx, quitting));
        match resolution {
            Ok(LaunchResolution::Primary(instance)) => LaunchDecision::Primary(instance),
            Ok(LaunchResolution::Forwarded) => LaunchDecision::Forwarded,
            Err(error) if error.kind() == io::ErrorKind::TimedOut => {
                LaunchDecision::ExistingTransitioning(error)
            }
            Err(error) => LaunchDecision::Uncoordinated(error),
        }
    }

    fn resolve_launch_at(
        socket_path: PathBuf,
        app_tx: async_channel::Sender<AppCommand>,
        quitting: Arc<AtomicBool>,
    ) -> io::Result<LaunchResolution> {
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
        let deadline = Instant::now() + RESOLVE_TIMEOUT;

        loop {
            // `SHOW` also acts as the liveness probe: an absent listener lets
            // us try the lock, while a busy one is retried until the deadline.
            let issue: String = match activate_existing(&socket_path)? {
                ActivationOutcome::Activated => {
                    thread::sleep(FORWARD_EXIT_GRACE);
                    return Ok(LaunchResolution::Forwarded);
                }
                ActivationOutcome::Busy => {
                    "existing instance was still starting or shutting down".into()
                }
                ActivationOutcome::Absent => match lock_file.try_lock() {
                    Ok(()) => {
                        // Another process may have bound the socket without
                        // taking our lock, so activate it once more before
                        // replacing the pathname.
                        match activate_existing(&socket_path)? {
                            ActivationOutcome::Absent => {
                                let guard = bind_primary(socket_path, lock_file, app_tx, quitting)?;
                                return Ok(LaunchResolution::Primary(guard));
                            }
                            ActivationOutcome::Activated => {
                                lock_file.unlock()?;
                                thread::sleep(FORWARD_EXIT_GRACE);
                                return Ok(LaunchResolution::Forwarded);
                            }
                            ActivationOutcome::Busy => {
                                lock_file.unlock()?;
                                "existing instance was still starting or shutting down".into()
                            }
                        }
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
            thread::sleep(RESOLVE_RETRY_DELAY);
        }
    }

    fn bind_primary(
        socket_path: PathBuf,
        lock_file: File,
        app_tx: async_channel::Sender<AppCommand>,
        quitting: Arc<AtomicBool>,
    ) -> io::Result<PrimaryInstance> {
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
            .spawn(move || listen_loop(listener, app_tx, quitting, thread_stop))
        {
            Ok(thread) => thread,
            Err(error) => {
                let _ = fs::remove_file(&socket_path);
                return Err(error);
            }
        };

        Ok(PrimaryInstance {
            socket_path,
            lock_file: Some(lock_file),
            stop,
            thread: Some(thread),
        })
    }

    fn listen_loop(
        listener: UnixListener,
        app_tx: async_channel::Sender<AppCommand>,
        quitting: Arc<AtomicBool>,
        stop: Arc<AtomicBool>,
    ) {
        while !stop.load(Ordering::SeqCst) {
            match listener.accept() {
                Ok((stream, _)) => {
                    handle_connection(stream, &app_tx, &quitting, &stop);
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
        app_tx: &async_channel::Sender<AppCommand>,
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
                    if app_tx
                        .try_send(AppCommand::ShowWindow {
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
                    let _ = app_tx.try_send(AppCommand::Quit);
                    b"OK\n".as_slice()
                }
                _ => b"ERR\n".as_slice(),
            }
        };
        let _ = stream.write_all(response);
    }

    fn activate_existing(socket_path: &Path) -> io::Result<ActivationOutcome> {
        let mut stream = match UnixStream::connect(socket_path) {
            Ok(stream) => stream,
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
                ) =>
            {
                return Ok(ActivationOutcome::Absent);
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
                "OK" => Ok(ActivationOutcome::Activated),
                "" | "RETRY" => Ok(ActivationOutcome::Busy),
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
                Ok(ActivationOutcome::Busy)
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

        fn wait_for_command(receiver: &async_channel::Receiver<AppCommand>) -> AppCommand {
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

        fn acknowledge_show(command: AppCommand) {
            match command {
                AppCommand::ShowWindow {
                    acknowledged: Some(acknowledged),
                } => acknowledged.send(()).unwrap(),
                other => panic!("expected ShowWindow with acknowledgement, got {other:?}"),
            }
        }

        #[test]
        fn explicit_shutdown_releases_socket_without_clobbering_new_instance() {
            let temp = tempfile::tempdir().unwrap();
            let path = temp.path().join("instance.sock");
            let (app_tx, app_rx) = async_channel::unbounded();
            let quitting = Arc::new(AtomicBool::new(false));

            let LaunchResolution::Primary(mut old) =
                resolve_launch_at(path.clone(), app_tx.clone(), quitting.clone()).unwrap()
            else {
                panic!("first launch should become primary");
            };
            old.shutdown();
            assert!(!path.exists());

            let LaunchResolution::Primary(new) =
                resolve_launch_at(path.clone(), app_tx.clone(), quitting.clone()).unwrap()
            else {
                panic!("restarted instance should become primary immediately");
            };
            drop(old);
            assert!(path.exists(), "old guard must not remove the new socket");

            let (result_tx, result_rx) = mpsc::channel();
            let resolve_path = path.clone();
            let resolve_tx = app_tx;
            let resolve_quitting = quitting;
            let launcher = thread::spawn(move || {
                let result = resolve_launch_at(resolve_path, resolve_tx, resolve_quitting);
                result_tx.send(result).unwrap();
            });
            acknowledge_show(wait_for_command(&app_rx));
            let role = result_rx
                .recv_timeout(Duration::from_secs(3))
                .expect("second launch should resolve")
                .unwrap();
            assert!(matches!(role, LaunchResolution::Forwarded));
            launcher.join().unwrap();

            drop(new);
            assert!(!path.exists());
        }

        #[test]
        fn quit_request_immediately_marks_instance_as_shutting_down() {
            let temp = tempfile::tempdir().unwrap();
            let path = temp.path().join("instance.sock");
            let (app_tx, app_rx) = async_channel::unbounded();
            let quitting = Arc::new(AtomicBool::new(false));

            let LaunchResolution::Primary(mut guard) =
                resolve_launch_at(path.clone(), app_tx, quitting.clone()).unwrap()
            else {
                panic!("first launch should become primary");
            };

            let mut stream = UnixStream::connect(&path).unwrap();
            stream.write_all(b"QUIT\n").unwrap();
            stream.shutdown(Shutdown::Write).unwrap();
            let mut response = String::new();
            stream.read_to_string(&mut response).unwrap();
            assert_eq!(response, "OK\n");
            assert!(quitting.load(Ordering::SeqCst));
            assert!(matches!(wait_for_command(&app_rx), AppCommand::Quit));
            assert_eq!(activate_existing(&path).unwrap(), ActivationOutcome::Busy);

            guard.shutdown();
            assert!(!path.exists());
        }

        #[test]
        fn activation_reply_waits_for_ui_acknowledgement() {
            let temp = tempfile::tempdir().unwrap();
            let path = temp.path().join("instance.sock");
            let (app_tx, app_rx) = async_channel::unbounded();
            let quitting = Arc::new(AtomicBool::new(false));

            let LaunchResolution::Primary(_guard) =
                resolve_launch_at(path.clone(), app_tx, quitting).unwrap()
            else {
                panic!("first launch should become primary");
            };

            let (result_tx, result_rx) = mpsc::channel();
            let notify_path = path.clone();
            let notifier = thread::spawn(move || {
                result_tx.send(activate_existing(&notify_path)).unwrap();
            });

            let command = wait_for_command(&app_rx);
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
            assert_eq!(outcome, ActivationOutcome::Activated);
            notifier.join().unwrap();
        }

        #[test]
        fn stale_socket_is_replaced_after_previous_owner_crashed() {
            let temp = tempfile::tempdir().unwrap();
            let path = temp.path().join("instance.sock");
            let stale = UnixListener::bind(&path).unwrap();
            drop(stale);
            assert!(path.exists());

            let (app_tx, app_rx) = async_channel::unbounded();
            let quitting = Arc::new(AtomicBool::new(false));
            let LaunchResolution::Primary(mut guard) =
                resolve_launch_at(path.clone(), app_tx, quitting).unwrap()
            else {
                panic!("stale socket should be replaced by a new primary");
            };

            let mut stream = UnixStream::connect(&path).unwrap();
            stream.write_all(b"PING\n").unwrap();
            stream.shutdown(Shutdown::Write).unwrap();
            let mut response = String::new();
            stream.read_to_string(&mut response).unwrap();
            assert_eq!(response, "OK\n");
            assert!(app_rx.try_recv().is_err());
            guard.shutdown();
        }

        #[test]
        fn immediate_restart_waits_for_old_primary_and_keeps_new_socket() {
            let temp = tempfile::tempdir().unwrap();
            let path = temp.path().join("instance.sock");
            let (app_tx, app_rx) = async_channel::unbounded();
            let old_quitting = Arc::new(AtomicBool::new(false));

            let LaunchResolution::Primary(mut old) =
                resolve_launch_at(path.clone(), app_tx, old_quitting.clone()).unwrap()
            else {
                panic!("first launch should become primary");
            };

            // Simulate the tray quit callback marking the old process as
            // quitting before the GPUI thread has processed AppCommand::Quit.
            old_quitting.store(true, Ordering::SeqCst);
            let (result_tx, result_rx) = mpsc::channel();
            let resolve_path = path.clone();
            let new_quitting = Arc::new(AtomicBool::new(false));
            let launcher = thread::spawn(move || {
                let (app_tx, _app_rx) = async_channel::unbounded();
                let result = resolve_launch_at(resolve_path, app_tx, new_quitting);
                result_tx.send(result).unwrap();
            });

            thread::sleep(Duration::from_millis(60));
            assert!(
                matches!(result_rx.try_recv(), Err(mpsc::TryRecvError::Empty)),
                "restart must not become primary while the old listener is shutting down"
            );

            old.shutdown();
            let new_role = result_rx
                .recv_timeout(Duration::from_secs(2))
                .expect("restart should take over after old shutdown")
                .unwrap();
            let LaunchResolution::Primary(mut new) = new_role else {
                panic!("restart should become primary");
            };
            assert!(path.exists());

            let mut stream = UnixStream::connect(&path).unwrap();
            stream.write_all(b"PING\n").unwrap();
            stream.shutdown(Shutdown::Write).unwrap();
            let mut response = String::new();
            stream.read_to_string(&mut response).unwrap();
            assert_eq!(response, "OK\n");
            assert!(app_rx.try_recv().is_err());

            // Dropping the old guard after the successor has bound must be a no-op.
            drop(old);
            assert!(path.exists());
            new.shutdown();
            launcher.join().unwrap();
        }

        #[test]
        fn live_legacy_socket_is_woken_instead_of_replaced() {
            let temp = tempfile::tempdir().unwrap();
            let path = temp.path().join("instance.sock");
            let listener = UnixListener::bind(&path).unwrap();
            let server = thread::spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                let mut command = String::new();
                stream.read_to_string(&mut command).unwrap();
                assert_eq!(command.trim(), "SHOW");
                stream.write_all(b"OK\n").unwrap();
            });

            let (app_tx, _app_rx) = async_channel::unbounded();
            let quitting = Arc::new(AtomicBool::new(false));
            let role = resolve_launch_at(path.clone(), app_tx, quitting).unwrap();
            assert!(matches!(role, LaunchResolution::Forwarded));
            assert!(path.exists(), "legacy socket must stay untouched");
            server.join().unwrap();
        }
    }
}

#[cfg(unix)]
pub use platform::PrimaryInstance;

#[cfg(not(unix))]
/// Non-Unix placeholder for the primary-instance service.
pub struct PrimaryInstance;

#[cfg(not(unix))]
impl PrimaryInstance {
    pub fn shutdown(&mut self) {}
}

#[cfg(unix)]
/// Resolves whether this launch owns the desktop, forwards activation, or runs
/// without single-instance coordination.
pub fn resolve_launch(
    app_tx: async_channel::Sender<AppCommand>,
    quitting: std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> LaunchDecision {
    platform::resolve_launch(app_tx, quitting)
}

#[cfg(not(unix))]
/// Resolves whether this launch owns the desktop, forwards activation, or runs
/// without single-instance coordination.
pub fn resolve_launch(
    _app_tx: async_channel::Sender<AppCommand>,
    _quitting: std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> LaunchDecision {
    LaunchDecision::Primary(PrimaryInstance)
}
