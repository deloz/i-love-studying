use super::*;

#[test]
fn tray_events_track_hover_leave_and_left_click() {
    let mut state = TrayEventState::default();
    apply_tray_event(
        &mut state,
        &TrayIconEvent::Enter {
            id: tray_icon::TrayIconId::new("test"),
            position: tray_icon::dpi::PhysicalPosition::new(0.0, 0.0),
            rect: tray_icon::Rect::default(),
        },
    );
    assert!(state.hovered);
    assert!(!state.show_window);

    apply_tray_event(
        &mut state,
        &TrayIconEvent::Leave {
            id: tray_icon::TrayIconId::new("test"),
            position: tray_icon::dpi::PhysicalPosition::new(0.0, 0.0),
            rect: tray_icon::Rect::default(),
        },
    );
    assert!(!state.hovered);

    apply_tray_event(
        &mut state,
        &TrayIconEvent::Click {
            id: tray_icon::TrayIconId::new("test"),
            position: tray_icon::dpi::PhysicalPosition::new(0.0, 0.0),
            rect: tray_icon::Rect::default(),
            button: MouseButton::Left,
            button_state: MouseButtonState::Up,
        },
    );
    assert!(state.show_window);
}

#[test]
fn menu_events_route_open_and_quit() {
    let mut state = TrayEventState::default();
    apply_menu_event(&mut state, TRAY_OPEN_ID);
    assert!(state.show_window);
    assert!(!state.quit);
    apply_menu_event(&mut state, TRAY_QUIT_ID);
    assert!(state.quit);
}
