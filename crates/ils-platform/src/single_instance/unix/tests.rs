use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use super::*;

#[test]
fn lock_is_exclusive_and_released_on_drop() {
    let path = std::env::temp_dir().join(format!("ils-lock-test-{}.lock", std::process::id()));
    let Ok(Some(first)) = SingleInstance::acquire_at(&path) else {
        panic!("acquire first lock");
    };
    assert!(matches!(SingleInstance::acquire_at(&path), Ok(None)));
    drop(first);
    let Ok(Some(third)) = SingleInstance::acquire_at(&path) else {
        panic!("acquire after drop");
    };
    drop(third);
    let _ = fs::remove_file(&path);
}

#[test]
fn ipc_signals_existing_instance_and_cleans_up_socket() {
    let sock = std::env::temp_dir().join(format!("ils-ipc-test-{}.sock", std::process::id()));
    let count = Arc::new(AtomicUsize::new(0));
    let count_cb = Arc::clone(&count);
    let Ok(ipc) = InstanceIpc::start_at(sock.clone(), move || {
        count_cb.fetch_add(1, Ordering::AcqRel);
    }) else {
        panic!("start unix ipc");
    };

    assert!(signal_at(&sock));
    let deadline = Instant::now() + Duration::from_secs(2);
    while count.load(Ordering::Acquire) == 0 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(count.load(Ordering::Acquire), 1);
    drop(ipc);
    assert!(!sock.exists());
}

#[test]
fn runtime_base_requires_absolute_xdg_runtime_dir() {
    let fallback = PathBuf::from("/tmp/fallback");
    assert_eq!(runtime_base(None, fallback.clone()), fallback);
    assert_eq!(
        runtime_base(Some(OsStr::new("")), fallback.clone()),
        fallback
    );
    assert_eq!(
        runtime_base(Some(OsStr::new("relative/dir")), fallback.clone()),
        fallback
    );
    assert_eq!(
        runtime_base(Some(OsStr::new("/run/user/1000")), fallback),
        PathBuf::from("/run/user/1000")
    );
}
