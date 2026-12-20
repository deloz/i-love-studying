//! Reusable button primitive with unified sizing, variants, hover, and disabled states.

use gpui::{Div, ElementId, FontWeight, SharedString, Stateful, div, prelude::*, px, rgb};

use crate::theme::{
    COLOR_ACCENT, COLOR_ACCENT_HOVER, COLOR_ACCENT_SOFT, COLOR_ACCENT_SOFT_HOVER,
    COLOR_ACCENT_TEXT, COLOR_AMBER, COLOR_AMBER_HOVER, COLOR_BORDER, COLOR_BORDER_ACTIVE,
    COLOR_BORDER_CONTROL, COLOR_CARD, COLOR_CARD_HOVER, COLOR_DARK_ON_ACCENT_BTN,
    COLOR_DARK_ON_AMBER, COLOR_DARK_ON_GREEN, COLOR_DIM, COLOR_GREEN, COLOR_GREEN_HOVER,
    COLOR_SUBTLE_TEXT, COLOR_SURFACE_INSET, COLOR_TEXT,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ButtonVariant {
    Primary,
    Success,
    Warning,
    SoftAccent,
    Secondary,
    Ghost,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ButtonSize {
    Sm,
    Md,
}

pub(crate) fn action_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    variant: ButtonVariant,
    size: ButtonSize,
    enabled: bool,
) -> Stateful<Div> {
    let base = div()
        .id(id)
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .flex_none()
        .whitespace_nowrap();

    let sized = match size {
        ButtonSize::Sm => base
            .px_2p5()
            .py_1()
            .min_h(px(26.0))
            .text_size(px(11.5))
            .rounded_md(),
        ButtonSize::Md => base
            .px_3p5()
            .py_1p5()
            .min_h(px(32.0))
            .text_size(px(12.5))
            .rounded_lg(),
    };

    let styled = if enabled {
        match variant {
            ButtonVariant::Primary => sized
                .bg(rgb(COLOR_ACCENT))
                .text_color(rgb(COLOR_DARK_ON_ACCENT_BTN))
                .font_weight(FontWeight::SEMIBOLD)
                .cursor_pointer()
                .hover(|style| style.bg(rgb(COLOR_ACCENT_HOVER)))
                .active(|style| style.opacity(0.8)),
            ButtonVariant::Success => sized
                .bg(rgb(COLOR_GREEN))
                .text_color(rgb(COLOR_DARK_ON_GREEN))
                .font_weight(FontWeight::SEMIBOLD)
                .cursor_pointer()
                .hover(|style| style.bg(rgb(COLOR_GREEN_HOVER)))
                .active(|style| style.opacity(0.8)),
            ButtonVariant::Warning => sized
                .bg(rgb(COLOR_AMBER))
                .text_color(rgb(COLOR_DARK_ON_AMBER))
                .font_weight(FontWeight::SEMIBOLD)
                .cursor_pointer()
                .hover(|style| style.bg(rgb(COLOR_AMBER_HOVER)))
                .active(|style| style.opacity(0.8)),
            ButtonVariant::SoftAccent => sized
                .bg(rgb(COLOR_ACCENT_SOFT))
                .border_1()
                .border_color(rgb(COLOR_BORDER_ACTIVE))
                .text_color(rgb(COLOR_ACCENT_TEXT))
                .font_weight(FontWeight::SEMIBOLD)
                .cursor_pointer()
                .hover(|style| style.bg(rgb(COLOR_ACCENT_SOFT_HOVER)))
                .active(|style| style.opacity(0.8)),
            ButtonVariant::Secondary => sized
                .bg(rgb(COLOR_CARD))
                .border_1()
                .border_color(rgb(COLOR_BORDER_CONTROL))
                .text_color(rgb(COLOR_TEXT))
                .font_weight(FontWeight::MEDIUM)
                .cursor_pointer()
                .hover(|style| {
                    style
                        .bg(rgb(COLOR_CARD_HOVER))
                        .border_color(rgb(COLOR_BORDER_ACTIVE))
                })
                .active(|style| style.opacity(0.8)),
            ButtonVariant::Ghost => sized
                .bg(rgb(COLOR_SURFACE_INSET))
                .border_1()
                .border_color(rgb(COLOR_BORDER))
                .text_color(rgb(COLOR_SUBTLE_TEXT))
                .font_weight(FontWeight::MEDIUM)
                .cursor_pointer()
                .hover(|style| {
                    style
                        .bg(rgb(COLOR_CARD_HOVER))
                        .border_color(rgb(COLOR_BORDER_CONTROL))
                })
                .active(|style| style.opacity(0.8)),
        }
    } else {
        sized
            .bg(rgb(COLOR_SURFACE_INSET))
            .border_1()
            .border_color(rgb(COLOR_BORDER))
            .text_color(rgb(COLOR_DIM))
            .font_weight(FontWeight::MEDIUM)
            .opacity(0.6)
            .cursor_default()
    };

    styled.child(label.into())
}
