//! Status badge pairing optional glyph symbols with WCAG-compliant tonal surfaces.

use gpui::{AnyElement, FontWeight, SharedString, div, prelude::*, px, rgb};

use crate::theme::{
    COLOR_ACCENT_SOFT, COLOR_ACCENT_TEXT, COLOR_AMBER_HOVER, COLOR_AMBER_SOFT, COLOR_BORDER,
    COLOR_BORDER_ACTIVE, COLOR_GREEN_HOVER, COLOR_GREEN_SOFT, COLOR_MUTED, COLOR_SURFACE_INSET,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BadgeTone {
    Neutral,
    Accent,
    Success,
    Warning,
}

pub(crate) fn status_badge(
    glyph: Option<&'static str>,
    label: impl Into<SharedString>,
    tone: BadgeTone,
) -> AnyElement {
    let (fg, bg, border) = match tone {
        BadgeTone::Neutral => (COLOR_MUTED, COLOR_SURFACE_INSET, COLOR_BORDER),
        BadgeTone::Accent => (COLOR_ACCENT_TEXT, COLOR_ACCENT_SOFT, COLOR_BORDER_ACTIVE),
        BadgeTone::Success => (COLOR_GREEN_HOVER, COLOR_GREEN_SOFT, COLOR_GREEN_SOFT),
        BadgeTone::Warning => (COLOR_AMBER_HOVER, COLOR_AMBER_SOFT, COLOR_AMBER_SOFT),
    };

    div()
        .flex_none()
        .flex()
        .flex_row()
        .items_center()
        .gap_1()
        .px_2()
        .py_0p5()
        .rounded_full()
        .bg(rgb(bg))
        .border_1()
        .border_color(rgb(border))
        .text_size(px(11.0))
        .font_weight(FontWeight::MEDIUM)
        .text_color(rgb(fg))
        .whitespace_nowrap()
        .when_some(glyph, gpui::ParentElement::child)
        .child(label.into())
        .into_any_element()
}
