//! Cross-platform single-instance guard + "focus existing window" IPC.
//!
//! Ensures only one GearApp process runs per user session on both macOS and
//! Windows. When a second instance is launched (e.g. from Finder/Spotlight/Dock,
//! Start Menu, LaunchAgent, or auto-updater), it signals the running instance to
//! open/focus its window and exits immediately.

use std::fs;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

pub enum AcquireResult {
    Primary(SingleInstanceGuard),
    AlreadyRunning,
}

pub struct SingleInstanceGuard {
    activate_rx: Receiver<()>,
    stop: Arc<AtomicBool>,
    listener_thread: Option<JoinHandle<()>>,
    #[cfg(unix)]
    sock_path: PathBuf,
    #[cfg(windows)]
    port_file: PathBuf,
    #[cfg(windows)]
    expected_contents: String,
    #[cfg(windows)]
    bound_port: u16,
}

impl SingleInstanceGuard {
    pub fn drain_activate_requests(&self) -> bool {
        let mut requested = false;
        while self.activate_rx.try_recv().is_ok() {
            requested = true;
        }
        requested
    }
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        #[cfg(unix)]
        {
            if let Ok(stream) = std::os::unix::net::UnixStream::connect(&self.sock_path) {
                let _ = stream.shutdown(std::net::Shutdown::Both);
            }
            if let Some(handle) = self.listener_thread.take() {
                let _ = handle.join();
            }
            let _ = fs::remove_file(&self.sock_path);
        }
        #[cfg(windows)]
        {
            if self.bound_port != 0 {
                let addr = std::net::SocketAddr::from(([127, 0, 0, 1], self.bound_port));
                let _ = std::net::TcpStream::connect_timeout(&addr, Duration::from_millis(150));
            }
            if let Some(handle) = self.listener_thread.take() {
                let _ = handle.join();
            }
            if fs::read_to_string(&self.port_file).ok().as_deref()
                == Some(self.expected_contents.as_str())
            {
                let _ = fs::remove_file(&self.port_file);
            }
        }
    }
}

/// Acquire the per-user GearApp single-instance lock.
///
/// - `show_existing`: when an instance is already running, ask it to open/focus its window.
/// - `wait_for_previous`: wait up to 30 seconds for an exiting instance (used during `--relaunch`
///   after an in-app update).
pub fn acquire(show_existing: bool, wait_for_previous: bool) -> AcquireResult {
    #[cfg(unix)]
    {
        acquire_unix(show_existing, wait_for_previous)
    }
    #[cfg(windows)]
    {
        acquire_windows(show_existing, wait_for_previous)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (show_existing, wait_for_previous);
        let (_tx, rx) = mpsc::channel();
        AcquireResult::Primary(SingleInstanceGuard {
            activate_rx: rx,
            stop: Arc::new(AtomicBool::new(false)),
            listener_thread: None,
        })
    }
}

fn app_runtime_dir() -> PathBuf {
    #[cfg(target_os = "macos")]
    if let Some(home) = std::env::var_os("HOME") {
        let dir = PathBuf::from(home)
            .join("Library")
            .join("Application Support")
            .join("GearApp");
        if fs::create_dir_all(&dir).is_ok() {
            return dir;
        }
    }

    #[cfg(windows)]
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let dir = PathBuf::from(local).join("GearApp");
        if fs::create_dir_all(&dir).is_ok() {
            return dir;
        }
    }

    std::env::temp_dir()
}

#[cfg(unix)]
fn acquire_unix(show_existing: bool, wait_for_previous: bool) -> AcquireResult {
    use std::os::unix::net::{UnixListener, UnixStream};

    let sock_path = app_runtime_dir().join("instance.sock");
    let deadline = Instant::now()
        + if wait_for_previous {
            Duration::from_secs(30)
        } else {
            Duration::from_millis(0)
        };

    loop {
        if let Ok(mut stream) = UnixStream::connect(&sock_path) {
            let _ = stream.set_read_timeout(Some(Duration::from_millis(400)));
            let _ = stream.set_write_timeout(Some(Duration::from_millis(400)));
            if wait_for_previous && Instant::now() < deadline {
                drop(stream);
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
            let cmd = if show_existing {
                b"SHOW\n".as_slice()
            } else {
                b"PING\n".as_slice()
            };
            let _ = stream.write_all(cmd);
            let _ = stream.flush();
            let mut reply = [0u8; 16];
            if let Ok(n) = stream.read(&mut reply)
                && reply[..n].starts_with(b"OK")
            {
                return AcquireResult::AlreadyRunning;
            }
            // Peer accepted connection even if reply timed out; treat as running.
            return AcquireResult::AlreadyRunning;
        }

        // Socket missing or stale (ConnectionRefused) — remove and bind atomically.
        let _ = fs::remove_file(&sock_path);
        match UnixListener::bind(&sock_path) {
            Ok(listener) => {
                let (tx, rx) = mpsc::channel();
                let stop = Arc::new(AtomicBool::new(false));
                let stop_bg = stop.clone();
                let listener_thread = std::thread::Builder::new()
                    .name("gearapp-single-instance".into())
                    .spawn(move || {
                        for conn in listener.incoming() {
                            if stop_bg.load(Ordering::Acquire) {
                                break;
                            }
                            let Ok(mut stream) = conn else { continue };
                            let _ = stream.set_read_timeout(Some(Duration::from_millis(250)));
                            let _ = stream.set_write_timeout(Some(Duration::from_millis(250)));
                            let mut buf = [0u8; 64];
                            let n = stream.read(&mut buf).unwrap_or(0);
                            let _ = stream.write_all(b"OK\n");
                            let _ = stream.flush();
                            if buf[..n].starts_with(b"SHOW") {
                                let _ = tx.send(());
                            }
                        }
                    })
                    .ok();
                return AcquireResult::Primary(SingleInstanceGuard {
                    activate_rx: rx,
                    stop,
                    listener_thread,
                    sock_path,
                });
            }
            Err(_) => {
                // Lost a simultaneous launch race; retry connecting to the winner.
                if Instant::now() < deadline {
                    std::thread::sleep(Duration::from_millis(60));
                    continue;
                }
                if let Ok(mut stream) = UnixStream::connect(&sock_path) {
                    let _ = stream.set_write_timeout(Some(Duration::from_millis(300)));
                    let cmd = if show_existing {
                        b"SHOW\n".as_slice()
                    } else {
                        b"PING\n".as_slice()
                    };
                    let _ = stream.write_all(cmd);
                    let _ = stream.flush();
                    return AcquireResult::AlreadyRunning;
                }
                // Fallback if runtime dir isn't writable: run normally without crashing.
                let (_tx, rx) = mpsc::channel();
                return AcquireResult::Primary(SingleInstanceGuard {
                    activate_rx: rx,
                    stop: Arc::new(AtomicBool::new(false)),
                    listener_thread: None,
                    sock_path,
                });
            }
        }
    }
}

#[cfg(windows)]
fn acquire_windows(show_existing: bool, wait_for_previous: bool) -> AcquireResult {
    use std::net::{SocketAddr, TcpListener, TcpStream};
    use std::time::SystemTime;

    let port_file = app_runtime_dir().join("instance.port");
    let deadline = Instant::now()
        + if wait_for_previous {
            Duration::from_secs(30)
        } else {
            Duration::from_millis(0)
        };

    loop {
        if let Ok(raw) = fs::read_to_string(&port_file) {
            if let Some((port_str, token)) = raw.trim().split_once(':') {
                if let Ok(port) = port_str.parse::<u16>() {
                    let addr = SocketAddr::from(([127, 0, 0, 1], port));
                    if let Ok(mut stream) =
                        TcpStream::connect_timeout(&addr, Duration::from_millis(300))
                    {
                        let _ = stream.set_read_timeout(Some(Duration::from_millis(400)));
                        let _ = stream.set_write_timeout(Some(Duration::from_millis(400)));
                        if wait_for_previous && Instant::now() < deadline {
                            drop(stream);
                            std::thread::sleep(Duration::from_millis(100));
                            continue;
                        }
                        let verb = if show_existing { "SHOW" } else { "PING" };
                        let msg = format!("GEARAPP:{token}:{verb}\n");
                        if stream.write_all(msg.as_bytes()).is_ok() {
                            let _ = stream.flush();
                            let mut reply = [0u8; 16];
                            if let Ok(n) = stream.read(&mut reply) {
                                if reply[..n].starts_with(b"OK") {
                                    return AcquireResult::AlreadyRunning;
                                }
                            }
                        }
                    }
                }
            }
        }

        let Ok(listener) = TcpListener::bind("127.0.0.1:0") else {
            let (_tx, rx) = mpsc::channel();
            return AcquireResult::Primary(SingleInstanceGuard {
                activate_rx: rx,
                stop: Arc::new(AtomicBool::new(false)),
                listener_thread: None,
                port_file,
                expected_contents: String::new(),
                bound_port: 0,
            });
        };
        let port = listener.local_addr().map(|a| a.port()).unwrap_or(0);
        let nanos = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let token = format!("{:x}-{:x}", std::process::id(), nanos);
        let contents = format!("{port}:{token}");
        let _ = fs::write(&port_file, &contents);

        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_bg = stop.clone();
        let expected_prefix = format!("GEARAPP:{token}:");
        let listener_thread = std::thread::Builder::new()
            .name("gearapp-single-instance".into())
            .spawn(move || {
                for conn in listener.incoming() {
                    if stop_bg.load(Ordering::Acquire) {
                        break;
                    }
                    let Ok(mut stream) = conn else { continue };
                    let _ = stream.set_read_timeout(Some(Duration::from_millis(250)));
                    let _ = stream.set_write_timeout(Some(Duration::from_millis(250)));
                    let mut buf = [0u8; 128];
                    let n = stream.read(&mut buf).unwrap_or(0);
                    let text = std::str::from_utf8(&buf[..n]).unwrap_or("");
                    if let Some(rest) = text.strip_prefix(&expected_prefix) {
                        let _ = stream.write_all(b"OK\n");
                        let _ = stream.flush();
                        if rest.starts_with("SHOW") {
                            let _ = tx.send(());
                        }
                    }
                }
            })
            .ok();

        return AcquireResult::Primary(SingleInstanceGuard {
            activate_rx: rx,
            stop,
            listener_thread,
            port_file,
            expected_contents: contents,
            bound_port: port,
        });
    }
}
