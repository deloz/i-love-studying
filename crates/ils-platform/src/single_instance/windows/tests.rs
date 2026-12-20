use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use super::*;

#[test]
fn mutex_is_exclusive_and_released_on_drop() {
    let mutex_name = format!("Local\\i-love-studying-desktop.test-{}", std::process::id());
    let Ok(Some(first)) = SingleInstance::acquire_named(&mutex_name) else {
        panic!("expected first mutex acquisition to succeed");
    };
    assert!(query_existing_mutex(&mutex_name));
    assert!(matches!(
        SingleInstance::acquire_named(&mutex_name),
        Ok(None)
    ));
    drop(first);
    assert!(!query_existing_mutex(&mutex_name));
    let Ok(Some(third)) = SingleInstance::acquire_named(&mutex_name) else {
        panic!("expected mutex acquisition after drop");
    };
    drop(third);
}

#[test]
fn instance_names_are_stable_and_session_local() {
    let (mutex, activate, ipc) = instance_names();
    assert_eq!(mutex, "Local\\i-love-studying-desktop.mutex");
    assert_eq!(activate, "Local\\i-love-studying-desktop.activate");
    assert_eq!(ipc, "Local\\i-love-studying-desktop.ipc");
}

#[test]
fn event_driven_ipc_wakes_callback_immediately() {
    let activate_name = format!(
        "Local\\i-love-studying-desktop.ipc-test-{}",
        std::process::id()
    );
    let woken = Arc::new(AtomicUsize::new(0));
    let woken_cb = Arc::clone(&woken);
    let Ok(ipc) = InstanceIpc::start_named(&activate_name, move || {
        woken_cb.fetch_add(1, Ordering::AcqRel);
    }) else {
        panic!("expected IPC start to succeed");
    };

    let name_wide = wide(&activate_name);
    // SAFETY: Valid NUL-terminated event name.
    let ev = unsafe { OpenEventW(EVENT_MODIFY_STATE, 0, name_wide.as_ptr()) };
    assert!(!ev.is_null());
    // SAFETY: Valid event handle opened with `EVENT_MODIFY_STATE`.
    unsafe {
        SetEvent(ev);
        CloseHandle(ev);
    }

    let deadline = std::time::Instant::now() + Duration::from_secs(2);
    while woken.load(Ordering::Acquire) == 0 && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(woken.load(Ordering::Acquire), 1);
    drop(ipc);
}
