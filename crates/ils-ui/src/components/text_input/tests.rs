use super::*;

#[test]
fn strips_newlines_for_single_line_input() {
    assert_eq!(sanitize_single_line("abc\ndef\r\nghi"), "abcdefghi");
    assert_eq!(sanitize_single_line("no-breaks"), "no-breaks");
}

#[test]
fn utf16_and_char_boundary_conversions_handle_multibyte_text() {
    let text = "a企b微";
    assert_eq!(offset_to_utf16(text, 0), 0);
    assert_eq!(offset_to_utf16(text, 1), 1);
    assert_eq!(offset_to_utf16(text, 4), 2);
    assert_eq!(offset_from_utf16(text, 2), 4);
    assert_eq!(offset_from_utf16(text, 99), text.len());

    assert_eq!(clamp_char_boundary(text, 2), 1);
    assert_eq!(clamp_char_boundary(text, 99), text.len());
    assert_eq!(prev_char_boundary(text, 4), 1);
    assert_eq!(next_char_boundary(text, 1), 4);
    assert_eq!(prev_char_boundary(text, 0), 0);
    assert_eq!(next_char_boundary(text, text.len()), text.len());
}

#[test]
fn replace_range_safe_handles_reversed_and_out_of_bounds_ranges() {
    let (replaced, cursor) = replace_range_safe("corp-old-id", 5..8, "new\nval");
    assert_eq!(replaced, "corp-newval-id");
    assert_eq!(cursor, 11);

    let (reversed, rev_cursor) = replace_range_safe("abcdef", Range { start: 4, end: 2 }, "XY");
    assert_eq!(reversed, "abXYef");
    assert_eq!(rev_cursor, 4);

    let (clamped, clamped_cursor) = replace_range_safe("abc", 1..99, "Z");
    assert_eq!(clamped, "aZ");
    assert_eq!(clamped_cursor, 2);
}
