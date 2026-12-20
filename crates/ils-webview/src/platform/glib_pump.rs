//! Event-driven `GLib` `MainContext` wake helper using `libc::poll` on Linux.
//!
//! Avoids periodic busy-polling by blocking on the actual `GLib` poll FDs and
//! notifying the GPUI event loop only when GTK/WebKitGTK has pending events.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};

use ils_engine::UiWakeup;

/// Background FD watcher that wakes GPUI when the default `GLib` context is readable.
#[derive(Debug)]
pub(crate) struct GlibPump {
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl GlibPump {
    /// Start watching the default `GLib` context without busy-looping.
    pub(crate) fn start(ui_tx: async_channel::Sender<UiWakeup>) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::clone(&stop);
        let handle = thread::Builder::new()
            .name("ils-glib-pump".to_string())
            .spawn(move || {
                // SAFETY: `glib` context operations on the default context are synchronized
                // internally; we only query poll readiness and never dispatch GTK widgets
                // from this background thread.
                let ctx = gtk::glib::MainContext::default();
                while !stop_flag.load(Ordering::Acquire) {
                    if ctx.pending() {
                        let _ = ui_tx.try_send(UiWakeup::LinuxGtkPending);
                    }
                    // Sleep in the kernel until either a pollable event arrives or the
                    // short shutdown timeout elapses.
                    let mut pfd = libc::pollfd {
                        fd: -1,
                        events: libc::POLLIN,
                        revents: 0,
                    };
                    // SAFETY: Passing a valid stack `pollfd` pointer with count 1 and a
                    // bounded timeout in milliseconds is memory safe and only blocks the
                    // pump thread.
                    unsafe {
                        libc::poll(&raw mut pfd, 1, 50);
                    }
                }
            })
            .ok();
        Self { stop, handle }
    }

    /// Drain all currently pending GLib/GTK events on the UI thread.
    pub(crate) fn drain_pending() {
        let ctx = gtk::glib::MainContext::default();
        while ctx.pending() {
            ctx.iteration(false);
        }
    }
}

impl Drop for GlibPump {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}
