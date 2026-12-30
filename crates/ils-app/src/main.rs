#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use crossbeam_channel::unbounded;
use gpui::{
    App, Bounds, QuitMode, TitlebarOptions, WindowBounds, WindowOptions, prelude::*, px, size,
};
use ils_bridge::{BridgeHandle, bind_server, spawn_bridge};
use ils_domain::urls::build_school_home_url;
use ils_engine::{EngineMsg, SharedState, StudyEngine, UiWakeup, initial_ui_snapshot};
use ils_platform::single_instance::{InstanceIpc, SingleInstance, signal_with_retry};
use ils_platform::tray::{TrayController, install_event_handlers};
use ils_storage::{AppPaths, LogStore, SessionVault, load_config};
use ils_ui::{
    MIN_WINDOW_H, MIN_WINDOW_W, RootView, RootViewConfig, WINDOW_H, WINDOW_W,
    register_text_input_keybindings,
};
use ils_webview::NativeParentHandle;
use tracing_subscriber::EnvFilter;

const APP_ID: &str = "i-love-studying";

#[cfg(target_os = "linux")]
fn load_window_icon() -> Option<Arc<image::RgbaImage>> {
    const ICON_PNG: &[u8] = include_bytes!("../../../assets/icons/icon-128.png");
    image::load_from_memory_with_format(ICON_PNG, image::ImageFormat::Png)
        .ok()
        .map(|img| Arc::new(img.into_rgba8()))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CloseAction {
    AllowClose,
    HideToTray,
    RequestQuit,
}

const fn decide_close_action(quitting: bool, has_tray: bool) -> CloseAction {
    if quitting {
        CloseAction::AllowClose
    } else if has_tray {
        CloseAction::HideToTray
    } else {
        CloseAction::RequestQuit
    }
}

fn init_tracing() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    let _ = tracing_subscriber::fmt().with_env_filter(filter).try_init();
}

#[cfg(target_os = "linux")]
fn init_linux_application() -> Option<gpui::Application> {
    use gpui::WindowingModes;
    use ils_platform::LinuxDisplayMode;

    let mode = ils_platform::detect_linux_display();
    let (backend, windowing_modes) = match mode {
        LinuxDisplayMode::EmbeddedX11 { .. } => ("x11", WindowingModes::X11),
        LinuxDisplayMode::CompanionWayland { .. } => ("wayland", WindowingModes::WAYLAND),
        LinuxDisplayMode::Headless => {
            tracing::error!("no graphical display server (X11 or Wayland) is available");
            return None;
        }
    };
    if std::env::var_os("GDK_BACKEND").is_none() {
        // SAFETY: Called at process startup before spawning any worker threads.
        unsafe {
            std::env::set_var("GDK_BACKEND", backend);
        }
    }
    if let Err(err) = gtk::init() {
        tracing::error!(error = %err, backend, "failed to initialize GTK");
        return None;
    }
    tracing::info!(backend, "initialized Linux display backend");
    Some(gpui_platform::linux(windowing_modes))
}

#[cfg(not(target_os = "linux"))]
fn init_application() -> gpui::Application {
    gpui_platform::application()
}

fn main() {
    init_tracing();

    #[cfg(target_os = "linux")]
    let Some(app) = init_linux_application() else {
        return;
    };
    #[cfg(not(target_os = "linux"))]
    let app = init_application();

    let single_instance = match SingleInstance::acquire() {
        Ok(Some(instance)) => instance,
        Ok(None) => {
            let _ = signal_with_retry();
            return;
        }
        Err(error) => {
            tracing::error!(error = %error, "failed to acquire single-instance lock");
            return;
        }
    };

    let (ui_tx, ui_rx) = async_channel::unbounded::<UiWakeup>();

    let wake_ui_tx = ui_tx.clone();
    let instance_ipc = match InstanceIpc::start(move || {
        let _ = wake_ui_tx.try_send(UiWakeup::ShowMainWindow);
    }) {
        Ok(ipc) => Some(ipc),
        Err(err) => {
            tracing::warn!(error = %err, "failed to start single-instance IPC listener");
            None
        }
    };

    let tray_ui_tx = ui_tx.clone();
    install_event_handlers(move || {
        let _ = tray_ui_tx.try_send(UiWakeup::TrayEvent);
    });

    let paths = AppPaths::discover();
    let config = load_config(&paths.config_file);
    let _ = std::fs::create_dir_all(&paths.log_dir);
    if let Some(webview_data) = &paths.webview_data {
        let _ = std::fs::create_dir_all(webview_data);
    }
    let logs = LogStore::new(paths.log_dir.clone());
    let initial_logs = logs.entries();
    let vault = SessionVault::new(paths.session_vault_file.clone());

    let (server, bridge_port) = match bind_server() {
        Ok(bound) => bound,
        Err(err) => {
            tracing::error!(error = %err, "failed to bind local HTTP control bridge");
            return;
        }
    };
    let bridge_url = format!("http://127.0.0.1:{bridge_port}");
    let (engine_tx, engine_rx) = unbounded::<EngineMsg>();
    let initial_snapshot = initial_ui_snapshot(
        config.clone(),
        Arc::from(initial_logs),
        &bridge_url,
        bridge_port,
    );
    let shared = SharedState::new(initial_snapshot);

    let bridge_handle: Arc<Mutex<Option<BridgeHandle>>> =
        match spawn_bridge(server, bridge_port, engine_tx.clone(), shared.clone()) {
            Ok(handle) => Arc::new(Mutex::new(Some(handle))),
            Err(err) => {
                tracing::error!(error = %err, "failed to spawn HTTP control bridge");
                return;
            }
        };

    let engine = StudyEngine::new(
        paths.clone(),
        config,
        logs,
        shared.clone(),
        ui_tx.clone(),
        engine_rx,
        bridge_url,
        bridge_port,
    );
    let engine_thread: Arc<Mutex<Option<JoinHandle<()>>>> = Arc::new(Mutex::new(
        match std::thread::Builder::new()
            .name("ils-engine".into())
            .spawn(move || engine.run())
        {
            Ok(handle) => Some(handle),
            Err(err) => {
                tracing::error!(error = %err, "failed to spawn study engine thread");
                return;
            }
        },
    ));

    let initial_home_url = {
        let snapshot = shared.snapshot.load();
        snapshot
            .config
            .is_configured()
            .then(|| build_school_home_url(&snapshot.config))
    };
    let webview_data = paths.webview_data.clone();
    let config_path_hint = paths.config_file.display().to_string();
    let log_dir_hint = paths.log_dir.display().to_string();

    let reopen_ui_tx = ui_tx.clone();
    app.on_reopen(move |_cx| {
        let _ = reopen_ui_tx.try_send(UiWakeup::ShowMainWindow);
    });

    app.run(move |cx: &mut App| {
        cx.set_quit_mode(QuitMode::Explicit);
        register_text_input_keybindings(cx);

        let sleep_tx = engine_tx.clone();
        cx.on_system_sleep(move |_cx| {
            let _ = sleep_tx.send(EngineMsg::SystemSleep);
        })
        .detach();
        let wake_tx = engine_tx.clone();
        cx.on_system_wake(move |_cx| {
            let _ = wake_tx.send(EngineMsg::SystemWake);
        })
        .detach();

        let quit_engine_tx = engine_tx.clone();
        let quit_bridge = Arc::clone(&bridge_handle);
        let quit_thread = Arc::clone(&engine_thread);
        let mut keep_single_instance = Some(single_instance);
        let mut keep_ipc = instance_ipc;
        cx.on_app_quit(move |_cx| {
            let _ = quit_engine_tx.send(EngineMsg::Shutdown);
            if let Ok(mut guard) = quit_bridge.lock()
                && let Some(mut handle) = guard.take()
            {
                handle.shutdown();
            }
            if let Ok(mut guard) = quit_thread.lock()
                && let Some(handle) = guard.take()
            {
                let _ = handle.join();
            }
            keep_ipc.take();
            keep_single_instance.take();
            async {}
        })
        .detach();

        let close_quit_tx = engine_tx.clone();
        cx.on_window_closed(move |cx, _| {
            let _ = close_quit_tx.send(EngineMsg::Shutdown);
            cx.spawn(async move |cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(250))
                    .await;
                cx.update(|cx| cx.quit());
            })
            .detach();
        })
        .detach();

        let bounds = Bounds::centered(None, size(px(WINDOW_W), px(WINDOW_H)), cx);
        let shared = shared.clone();
        let engine_tx = engine_tx.clone();
        let ui_tx = ui_tx.clone();
        let ui_rx = ui_rx.clone();
        let webview_data = webview_data.clone();
        let initial_home_url = initial_home_url.clone();
        let config_path_hint = config_path_hint.clone();
        let log_dir_hint = log_dir_hint.clone();

        #[cfg(target_os = "linux")]
        let window_icon = load_window_icon();
        #[cfg(not(target_os = "linux"))]
        let window_icon = None;

        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(MIN_WINDOW_W), px(MIN_WINDOW_H))),
                app_id: Some(APP_ID.to_string()),
                icon: window_icon,
                titlebar: Some(TitlebarOptions {
                    title: Some("我爱学习".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            move |window, cx| {
                let _ = ils_platform::apply_native_window_icon(&*window);
                let tray = TrayController::new();
                let has_tray = tray.is_some();
                let quitting = Arc::new(AtomicBool::new(false));
                let close_quitting = Arc::clone(&quitting);
                let close_log_tx = engine_tx.clone();
                let close_ui_tx = ui_tx.clone();
                window.on_window_should_close(cx, move |_window, _cx| {
                    match decide_close_action(close_quitting.load(Ordering::Acquire), has_tray) {
                        CloseAction::AllowClose => true,
                        CloseAction::HideToTray => {
                            if close_ui_tx.try_send(UiWakeup::HideMainWindow).is_ok() {
                                let _ = close_log_tx.send(EngineMsg::ExternalLog {
                                    level: "info".to_string(),
                                    source: "tray".to_string(),
                                    message: "点击关闭按钮，已隐藏到托盘继续学习".to_string(),
                                });
                                false
                            } else {
                                true
                            }
                        }
                        CloseAction::RequestQuit => {
                            close_ui_tx.try_send(UiWakeup::QuitRequested).is_err()
                        }
                    }
                });

                let window_handle = Some(gpui::Window::window_handle(&*window));
                let parent_handle = match NativeParentHandle::from_parent(&*window) {
                    Ok(handle) => Some(handle),
                    Err(err) => {
                        tracing::error!(error = %err, "failed to snapshot parent window handle");
                        None
                    }
                };
                cx.new(|cx| {
                    RootView::new(
                        RootViewConfig {
                            shared,
                            engine_tx,
                            ui_tx,
                            ui_rx,
                            parent_handle,
                            webview_data,
                            initial_home_url,
                            vault,
                            tray,
                            window_handle,
                            quitting,
                            config_path_hint,
                            log_dir_hint,
                        },
                        window,
                        cx,
                    )
                })
            },
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}

#[cfg(test)]
mod tests;
