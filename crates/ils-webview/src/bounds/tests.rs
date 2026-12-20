use super::*;

#[test]
fn suppresses_jitter_and_triggers_on_dpi_change() {
    let mut tracker = BoundsTracker::default();
    let base = WebViewBounds {
        x: 440.0,
        y: 0.0,
        width: 920.0,
        height: 880.0,
        scale_factor: 1.0,
    };
    assert!(tracker.update(base));
    assert!(!tracker.update(WebViewBounds {
        width: 920.2,
        ..base
    }));
    assert!(tracker.update(WebViewBounds {
        scale_factor: 1.5,
        ..base
    }));
    assert!(!tracker.update(WebViewBounds {
        width: 50.0,
        ..base
    }));
}
