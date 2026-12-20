use super::{CloseAction, decide_close_action};

#[test]
fn decide_close_action_covers_all_states() {
    assert_eq!(decide_close_action(true, true), CloseAction::AllowClose);
    assert_eq!(decide_close_action(true, false), CloseAction::AllowClose);
    assert_eq!(decide_close_action(false, true), CloseAction::HideToTray);
    assert_eq!(decide_close_action(false, false), CloseAction::RequestQuit);
}
