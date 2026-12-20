use std::ffi::OsStr;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::io::AsRawFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

fn runtime_base(xdg_runtime_dir: Option<&OsStr>, fallback: PathBuf) -> PathBuf {
    xdg_runtime_dir
        .filter(|v| !v.is_empty() && Path::new(v).is_absolute())
        .map_or(fallback, PathBuf::from)
}

fn runtime_paths() -> (PathBuf, PathBuf) {
    let xdg_runtime = std::env::var_os("XDG_RUNTIME_DIR");
    let base = runtime_base(xdg_runtime.as_deref(), std::env::temp_dir());
    // SAFETY: `geteuid` has no preconditions and cannot fail.
    let uid = unsafe { libc::geteuid() };
    (
        base.join(format!("i-love-studying-{uid}.lock")),
        base.join(format!("i-love-studying-{uid}.sock")),
    )
}

/// Owns the per-user single-instance file lock. Closing the file releases it.
#[derive(Debug)]
pub struct SingleInstance {
    _lock_file: File,
}

impl SingleInstance {
    pub fn acquire() -> io::Result<Option<Self>> {
        let (lock_path, _) = runtime_paths();
        Self::acquire_at(&lock_path)
    }

    pub(crate) fn acquire_at(path: &Path) -> io::Result<Option<Self>> {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let file = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(path)?;
        // SAFETY: `file` holds a valid open descriptor for the duration of `flock`.
        let rc = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
        if rc == 0 {
            return Ok(Some(Self { _lock_file: file }));
        }
        let err = io::Error::last_os_error();
        if err.kind() == io::ErrorKind::WouldBlock
            || matches!(err.raw_os_error(), Some(libc::EWOULDBLOCK | libc::EAGAIN))
        {
            return Ok(None);
        }
        Err(err)
    }
}

/// Brings the already running first instance to the foreground.
#[must_use]
pub fn signal_existing_instance() -> bool {
    let (_, socket_path) = runtime_paths();
    signal_at(&socket_path)
}

pub(crate) fn signal_at(path: &Path) -> bool {
    UnixStream::connect(path).is_ok_and(|mut stream| stream.write_all(b"show").is_ok())
}

#[must_use]
pub fn signal_with_retry() -> bool {
    for _ in 0..20 {
        if signal_existing_instance() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    false
}

/// Event-driven Unix domain socket listener backed by a dedicated blocking accept thread.
#[derive(Debug)]
pub struct InstanceIpc {
    socket_path: PathBuf,
    stopping: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl InstanceIpc {
    pub fn start<F>(on_wake: F) -> io::Result<Self>
    where
        F: Fn() + Send + 'static,
    {
        let (_, socket_path) = runtime_paths();
        Self::start_at(socket_path, on_wake)
    }

    pub(crate) fn start_at<F>(socket_path: PathBuf, on_wake: F) -> io::Result<Self>
    where
        F: Fn() + Send + 'static,
    {
        if let Some(parent) = socket_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::remove_file(&socket_path);
        let listener = UnixListener::bind(&socket_path)?;
        let stopping = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::clone(&stopping);
        let worker = std::thread::Builder::new()
            .name("ils-single-instance".into())
            .spawn(move || {
                for incoming in listener.incoming() {
                    if stop_flag.load(Ordering::Acquire) {
                        break;
                    }
                    if let Ok(mut stream) = incoming {
                        let mut buf = [0_u8; 16];
                        let _ = stream.read(&mut buf);
                        if !stop_flag.load(Ordering::Acquire) {
                            on_wake();
                        }
                    }
                }
            })?;
        Ok(Self {
            socket_path,
            stopping,
            worker: Some(worker),
        })
    }
}

impl Drop for InstanceIpc {
    fn drop(&mut self) {
        self.stopping.store(true, Ordering::Release);
        // Wake the blocking `accept()` loop cleanly before joining.
        let _ = UnixStream::connect(&self.socket_path);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
        let _ = fs::remove_file(&self.socket_path);
    }
}

#[cfg(test)]
mod tests;
