use std::io;
use std::ptr::{null, null_mut};
use std::thread::JoinHandle;
use std::time::Duration;

use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, WAIT_OBJECT_0,
};
use windows_sys::Win32::System::Threading::{
    CreateEventW, CreateMutexW, EVENT_MODIFY_STATE, INFINITE, MUTEX_ALL_ACCESS, OpenEventW,
    OpenMutexW, SetEvent, WaitForMultipleObjects,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW, WM_APP};

const SHOW_WINDOW_WM: u32 = WM_APP + 7;
const IPC_WINDOW_CLASS: &str = "IlsTrayIpcWindow";

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

fn instance_names() -> (&'static str, &'static str, &'static str) {
    // Names must remain identical across releases so upgrades share the same mutex.
    (
        "Local\\i-love-studying-desktop.mutex",
        "Local\\i-love-studying-desktop.activate",
        "Local\\i-love-studying-desktop.ipc",
    )
}

/// Wrapper allowing a Win32 synchronization handle to be transferred to the wait thread.
struct SendHandle(HANDLE);

// SAFETY: Win32 event and mutex handles are kernel objects safe to wait on from any thread.
unsafe impl Send for SendHandle {}

/// Owns the per-session single-instance mutex. Dropping it releases the mutex.
#[derive(Debug)]
pub struct SingleInstance {
    handle: HANDLE,
}

// SAFETY: Closing a Win32 mutex handle from another thread releases the kernel object safely.
unsafe impl Send for SingleInstance {}
// SAFETY: `SingleInstance` provides no unsynchronized interior mutability.
unsafe impl Sync for SingleInstance {}

impl SingleInstance {
    pub fn acquire() -> io::Result<Option<Self>> {
        let (mutex_name, _, _) = instance_names();
        Self::acquire_named(mutex_name)
    }

    pub(crate) fn acquire_named(mutex_name: &str) -> io::Result<Option<Self>> {
        let mutex_wide = wide(mutex_name);
        // SAFETY: `mutex_wide` is NUL-terminated and valid for the call duration.
        let handle = unsafe { CreateMutexW(null(), 0, mutex_wide.as_ptr()) };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: Reading `GetLastError` immediately after `CreateMutexW` observes its status.
        let already_exists = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        if already_exists {
            // SAFETY: `handle` is valid and owned locally.
            unsafe {
                CloseHandle(handle);
            }
            return Ok(None);
        }
        Ok(Some(Self { handle }))
    }
}

impl Drop for SingleInstance {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            // SAFETY: `self.handle` is owned exclusively by `self`.
            unsafe {
                CloseHandle(self.handle);
            }
            self.handle = null_mut();
        }
    }
}

/// Brings the already running first instance to the foreground.
#[must_use]
pub fn signal_existing_instance() -> bool {
    let (_, activate_name, ipc_name) = instance_names();
    let activate_wide = wide(activate_name);
    // SAFETY: `activate_wide` is NUL-terminated.
    let event = unsafe { OpenEventW(EVENT_MODIFY_STATE, 0, activate_wide.as_ptr()) };
    if !event.is_null() {
        // SAFETY: `event` is a valid event handle opened with `EVENT_MODIFY_STATE`.
        let signaled = unsafe { SetEvent(event) } != 0;
        // SAFETY: Close the local duplicate handle.
        unsafe {
            CloseHandle(event);
        }
        if signaled {
            return true;
        }
    }

    let ipc_class = wide(IPC_WINDOW_CLASS);
    let ipc_title = wide(ipc_name);
    // SAFETY: Both strings are NUL-terminated.
    let helper = unsafe { FindWindowW(ipc_class.as_ptr(), ipc_title.as_ptr()) };
    if helper.is_null() {
        return false;
    }
    // SAFETY: `helper` is a valid HWND returned by `FindWindowW`.
    unsafe { PostMessageW(helper, SHOW_WINDOW_WM, 0, 0) != 0 }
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

/// Event-driven single-instance listener backed by a blocked kernel wait thread.
#[derive(Debug)]
pub struct InstanceIpc {
    stop_event: HANDLE,
    worker: Option<JoinHandle<()>>,
}

// SAFETY: Only `stop_event` is signaled on drop; the worker owns the other handle copy.
unsafe impl Send for InstanceIpc {}

impl InstanceIpc {
    /// Start waiting for second-instance wake signals and invoke `on_wake` immediately.
    pub fn start<F>(on_wake: F) -> io::Result<Self>
    where
        F: Fn() + Send + 'static,
    {
        let (_, activate_name, _) = instance_names();
        Self::start_named(activate_name, on_wake)
    }

    pub(crate) fn start_named<F>(activate_name: &str, on_wake: F) -> io::Result<Self>
    where
        F: Fn() + Send + 'static,
    {
        let activate_wide = wide(activate_name);
        // SAFETY: `activate_wide` is NUL-terminated; auto-reset event created unsignaled.
        let activate_event = unsafe { CreateEventW(null(), 0, 0, activate_wide.as_ptr()) };
        if activate_event.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: Manual-reset unnamed stop event created unsignaled.
        let stop_event = unsafe { CreateEventW(null(), 1, 0, null()) };
        if stop_event.is_null() {
            let err = io::Error::last_os_error();
            // SAFETY: Release `activate_event` before returning error.
            unsafe {
                CloseHandle(activate_event);
            }
            return Err(err);
        }

        let activate_send = SendHandle(activate_event);
        let stop_send = SendHandle(stop_event);
        let worker = std::thread::Builder::new()
            .name("ils-single-instance".into())
            .spawn(move || {
                let activate_raw = activate_send;
                let stop_raw = stop_send;
                let handles = [activate_raw.0, stop_raw.0];
                loop {
                    // SAFETY: Both handles remain open until after the worker thread exits.
                    let status =
                        unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, INFINITE) };
                    if status == WAIT_OBJECT_0 {
                        on_wake();
                    } else {
                        break;
                    }
                }
                // SAFETY: Worker owns `activate_raw.0` exclusively.
                unsafe {
                    CloseHandle(activate_raw.0);
                }
            })?;

        Ok(Self {
            stop_event,
            worker: Some(worker),
        })
    }
}

impl Drop for InstanceIpc {
    fn drop(&mut self) {
        if !self.stop_event.is_null() {
            // SAFETY: Signaling the manual-reset stop event unblocks `WaitForMultipleObjects`.
            unsafe {
                SetEvent(self.stop_event);
            }
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
        if !self.stop_event.is_null() {
            // SAFETY: Worker has exited, so closing `stop_event` is race-free.
            unsafe {
                CloseHandle(self.stop_event);
            }
            self.stop_event = null_mut();
        }
    }
}

#[must_use]
pub fn query_existing_mutex(name: &str) -> bool {
    let name_wide = wide(name);
    // SAFETY: `name_wide` is NUL-terminated.
    let handle = unsafe { OpenMutexW(MUTEX_ALL_ACCESS, 0, name_wide.as_ptr()) };
    if handle.is_null() {
        return false;
    }
    // SAFETY: Close the opened mutex handle immediately after probing.
    unsafe {
        CloseHandle(handle);
    }
    true
}

#[cfg(test)]
mod tests;
