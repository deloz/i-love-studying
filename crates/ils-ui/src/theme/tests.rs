use super::*;

fn assert_aa(name: &str, fg: u32, bg: u32) {
    let ratio = contrast_ratio(fg, bg);
    assert!(
        ratio >= 4.5,
        "{name}: contrast {ratio:.2}:1 is below WCAG AA 4.5:1 (fg=#{fg:06x}, bg=#{bg:06x})"
    );
}

#[test]
fn core_text_meets_wcag_aa_on_all_surfaces() {
    let surfaces = [
        ("root", COLOR_ROOT),
        ("panel", COLOR_PANEL),
        ("surface_inset", COLOR_SURFACE_INSET),
        ("card", COLOR_CARD),
    ];
    let inks = [
        ("text_bright", COLOR_TEXT_BRIGHT),
        ("text", COLOR_TEXT),
        ("subtle_text", COLOR_SUBTLE_TEXT),
        ("muted", COLOR_MUTED),
        ("dim", COLOR_DIM),
    ];
    for (surface_name, bg) in surfaces {
        for (ink_name, fg) in inks {
            assert_aa(&format!("{ink_name} on {surface_name}"), fg, bg);
        }
    }
}

#[test]
fn button_and_badge_pairs_meet_wcag_aa() {
    assert_aa("dark on accent", COLOR_DARK_ON_ACCENT, COLOR_ACCENT);
    assert_aa(
        "dark on accent hover",
        COLOR_DARK_ON_ACCENT,
        COLOR_ACCENT_HOVER,
    );
    assert_aa("dark on accent btn", COLOR_DARK_ON_ACCENT_BTN, COLOR_ACCENT);
    assert_aa("dark on green", COLOR_DARK_ON_GREEN, COLOR_GREEN);
    assert_aa(
        "dark on green hover",
        COLOR_DARK_ON_GREEN,
        COLOR_GREEN_HOVER,
    );
    assert_aa("dark on amber", COLOR_DARK_ON_AMBER, COLOR_AMBER);
    assert_aa(
        "dark on amber hover",
        COLOR_DARK_ON_AMBER,
        COLOR_AMBER_HOVER,
    );
    assert_aa("accent text on soft", COLOR_ACCENT_TEXT, COLOR_ACCENT_SOFT);
    assert_aa(
        "accent text on soft hover",
        COLOR_ACCENT_TEXT,
        COLOR_ACCENT_SOFT_HOVER,
    );
    assert_aa("green hover on soft", COLOR_GREEN_HOVER, COLOR_GREEN_SOFT);
    assert_aa("amber hover on soft", COLOR_AMBER_HOVER, COLOR_AMBER_SOFT);
    assert_aa("red on red soft", COLOR_RED, COLOR_RED_SOFT);
    assert_aa("red on card", COLOR_RED, COLOR_CARD);
    assert_aa(
        "notice text on notice bg",
        COLOR_NOTICE_TEXT,
        COLOR_NOTICE_BG,
    );
    assert_aa(
        "amber hover on notice bg",
        COLOR_AMBER_HOVER,
        COLOR_NOTICE_BG,
    );
    assert_aa("guard text on notice bg", COLOR_GUARD_TEXT, COLOR_NOTICE_BG);
    assert_aa(
        "notice btn text on amber soft",
        COLOR_NOTICE_BTN_TEXT,
        COLOR_AMBER_SOFT,
    );
    assert_aa(
        "notice btn text on amber bg hover",
        COLOR_NOTICE_BTN_TEXT,
        COLOR_AMBER_BG_HOVER,
    );
    assert_aa("dim on card hover", COLOR_DIM, COLOR_CARD_HOVER);
}
