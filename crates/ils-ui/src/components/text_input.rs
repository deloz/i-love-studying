//! Single-line native GPUI text input with IME, selection, clipboard, and horizontal scroll.

use std::ops::Range;

use gpui::{
    App, Bounds, ClipboardItem, Context, CursorStyle, ElementId, ElementInputHandler, Entity,
    EntityInputHandler, EventEmitter, FocusHandle, Focusable, GlobalElementId, KeyBinding,
    LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PaintQuad, Pixels, Point,
    Render, ShapedLine, SharedString, Style, TextRun, UTF16Selection, UnderlineStyle, Window,
    actions, div, fill, point, prelude::*, px, relative, rgb, rgba, size,
};

use crate::theme::{
    COLOR_ACCENT, COLOR_BORDER_ACTIVE, COLOR_BORDER_CONTROL, COLOR_DIM, COLOR_RED, COLOR_ROOT,
    COLOR_TEXT_BRIGHT,
};

actions!(
    text_input,
    [
        Backspace,
        Delete,
        Left,
        Right,
        SelectLeft,
        SelectRight,
        SelectAll,
        Home,
        End,
        Paste,
        Copy,
        Cut,
        Submit,
        FocusNext,
        FocusPrev,
    ]
);

/// Register cross-platform keyboard shortcuts for all `TextInput` fields.
pub fn register_text_input_keybindings(cx: &mut App) {
    let mut bindings = vec![
        KeyBinding::new("backspace", Backspace, Some("TextInput")),
        KeyBinding::new("delete", Delete, Some("TextInput")),
        KeyBinding::new("left", Left, Some("TextInput")),
        KeyBinding::new("right", Right, Some("TextInput")),
        KeyBinding::new("shift-left", SelectLeft, Some("TextInput")),
        KeyBinding::new("shift-right", SelectRight, Some("TextInput")),
        KeyBinding::new("home", Home, Some("TextInput")),
        KeyBinding::new("end", End, Some("TextInput")),
        KeyBinding::new("enter", Submit, Some("TextInput")),
        KeyBinding::new("tab", FocusNext, Some("TextInput")),
        KeyBinding::new("shift-tab", FocusPrev, Some("TextInput")),
        KeyBinding::new("escape", crate::app_view::DismissOverlay, None),
    ];
    #[cfg(target_os = "macos")]
    bindings.extend([
        KeyBinding::new("cmd-a", SelectAll, Some("TextInput")),
        KeyBinding::new("cmd-c", Copy, Some("TextInput")),
        KeyBinding::new("cmd-v", Paste, Some("TextInput")),
        KeyBinding::new("cmd-x", Cut, Some("TextInput")),
    ]);
    #[cfg(not(target_os = "macos"))]
    bindings.extend([
        KeyBinding::new("ctrl-a", SelectAll, Some("TextInput")),
        KeyBinding::new("ctrl-c", Copy, Some("TextInput")),
        KeyBinding::new("ctrl-v", Paste, Some("TextInput")),
        KeyBinding::new("ctrl-x", Cut, Some("TextInput")),
    ]);
    cx.bind_keys(bindings);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TextInputEvent {
    Changed,
    Submit,
    FocusNext,
    FocusPrev,
}

pub(crate) struct TextInput {
    id: ElementId,
    focus_handle: FocusHandle,
    content: SharedString,
    placeholder: SharedString,
    selected_range: Range<usize>,
    selection_reversed: bool,
    marked_range: Option<Range<usize>>,
    last_layout: Option<ShapedLine>,
    last_bounds: Option<Bounds<Pixels>>,
    scroll_x: Pixels,
    is_selecting: bool,
    invalid: bool,
}

impl std::fmt::Debug for TextInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TextInput")
            .field("id", &self.id)
            .field("content_len", &self.content.len())
            .field("selected_range", &self.selected_range)
            .finish_non_exhaustive()
    }
}

impl EventEmitter<TextInputEvent> for TextInput {}

impl Focusable for TextInput {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl TextInput {
    pub(crate) fn new(
        id: impl Into<ElementId>,
        placeholder: impl Into<SharedString>,
        initial: &str,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let sanitized = sanitize_single_line(initial);
        let len = sanitized.len();
        Self {
            id: id.into(),
            focus_handle: cx.focus_handle(),
            content: SharedString::from(sanitized),
            placeholder: placeholder.into(),
            selected_range: len..len,
            selection_reversed: false,
            marked_range: None,
            last_layout: None,
            last_bounds: None,
            scroll_x: px(0.0),
            is_selecting: false,
            invalid: false,
        }
    }

    pub(crate) fn value(&self) -> &str {
        self.content.as_ref()
    }

    pub(crate) fn set_invalid(&mut self, invalid: bool, cx: &mut Context<'_, Self>) {
        if self.invalid != invalid {
            self.invalid = invalid;
            cx.notify();
        }
    }

    pub(crate) fn set_value(&mut self, value: &str, cx: &mut Context<'_, Self>) {
        let sanitized = sanitize_single_line(value);
        let len = sanitized.len();
        self.content = SharedString::from(sanitized);
        self.selected_range = len..len;
        self.selection_reversed = false;
        self.marked_range = None;
        self.scroll_x = px(0.0);
        self.invalid = false;
        cx.notify();
    }

    fn cursor_offset(&self) -> usize {
        if self.selection_reversed {
            self.selected_range.start
        } else {
            self.selected_range.end
        }
    }

    fn selected_text(&self) -> &str {
        let start = clamp_char_boundary(&self.content, self.selected_range.start);
        let end = clamp_char_boundary(&self.content, self.selected_range.end);
        let (lo, hi) = if start <= end {
            (start, end)
        } else {
            (end, start)
        };
        self.content.get(lo..hi).unwrap_or("")
    }

    fn move_to(&mut self, offset: usize, window: &Window, cx: &mut Context<'_, Self>) {
        let clamped = clamp_char_boundary(&self.content, offset);
        self.selected_range = clamped..clamped;
        self.selection_reversed = false;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn select_to(&mut self, offset: usize, window: &Window, cx: &mut Context<'_, Self>) {
        let clamped = clamp_char_boundary(&self.content, offset);
        if self.selection_reversed {
            self.selected_range.start = clamped;
        } else {
            self.selected_range.end = clamped;
        }
        if self.selected_range.end < self.selected_range.start {
            self.selection_reversed = !self.selection_reversed;
            self.selected_range = self.selected_range.end..self.selected_range.start;
        }
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        offset_to_utf16(&self.content, range.start)..offset_to_utf16(&self.content, range.end)
    }

    fn range_from_utf16(&self, range_utf16: &Range<usize>) -> Range<usize> {
        offset_from_utf16(&self.content, range_utf16.start)
            ..offset_from_utf16(&self.content, range_utf16.end)
    }

    fn index_for_mouse_position(&self, position: Point<Pixels>) -> usize {
        if self.content.is_empty() {
            return 0;
        }
        let (Some(bounds), Some(line)) = (self.last_bounds.as_ref(), self.last_layout.as_ref())
        else {
            return 0;
        };
        if position.y < bounds.top() {
            return 0;
        }
        if position.y > bounds.bottom() {
            return self.content.len();
        }
        let local_x = position.x - bounds.left() + self.scroll_x;
        clamp_char_boundary(&self.content, line.closest_index_for_x(local_x))
    }

    fn left(&mut self, _action: &Left, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.selected_range.is_empty() {
            let prev = prev_char_boundary(&self.content, self.cursor_offset());
            self.move_to(prev, window, cx);
        } else {
            self.move_to(self.selected_range.start, window, cx);
        }
    }

    fn right(&mut self, _action: &Right, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.selected_range.is_empty() {
            let next = next_char_boundary(&self.content, self.cursor_offset());
            self.move_to(next, window, cx);
        } else {
            self.move_to(self.selected_range.end, window, cx);
        }
    }

    fn select_left(
        &mut self,
        _action: &SelectLeft,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let prev = prev_char_boundary(&self.content, self.cursor_offset());
        self.select_to(prev, window, cx);
    }

    fn select_right(
        &mut self,
        _action: &SelectRight,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let next = next_char_boundary(&self.content, self.cursor_offset());
        self.select_to(next, window, cx);
    }

    fn select_all(&mut self, _action: &SelectAll, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.selected_range = 0..self.content.len();
        self.selection_reversed = false;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn home(&mut self, _action: &Home, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.move_to(0, window, cx);
    }

    fn end(&mut self, _action: &End, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.move_to(self.content.len(), window, cx);
    }

    fn backspace(&mut self, _action: &Backspace, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.selected_range.is_empty() {
            let prev = prev_char_boundary(&self.content, self.cursor_offset());
            if self.cursor_offset() == prev {
                return;
            }
            self.select_to(prev, window, cx);
        }
        self.replace_text_in_range(None, "", window, cx);
    }

    fn delete(&mut self, _action: &Delete, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.selected_range.is_empty() {
            let next = next_char_boundary(&self.content, self.cursor_offset());
            if self.cursor_offset() == next {
                return;
            }
            self.select_to(next, window, cx);
        }
        self.replace_text_in_range(None, "", window, cx);
    }

    fn paste_action(&mut self, _action: &Paste, window: &mut Window, cx: &mut Context<'_, Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            self.replace_text_in_range(None, &text, window, cx);
        }
    }

    fn copy(&mut self, _action: &Copy, _window: &mut Window, cx: &mut Context<'_, Self>) {
        let selected = self.selected_text();
        if !selected.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(selected.to_string()));
        }
    }

    fn cut(&mut self, _action: &Cut, window: &mut Window, cx: &mut Context<'_, Self>) {
        let selected = self.selected_text();
        if !selected.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(selected.to_string()));
            self.replace_text_in_range(None, "", window, cx);
        }
    }

    #[allow(clippy::unused_self)]
    fn submit(&mut self, _action: &Submit, _window: &mut Window, cx: &mut Context<'_, Self>) {
        cx.emit(TextInputEvent::Submit);
    }

    #[allow(clippy::unused_self)]
    fn focus_next(
        &mut self,
        _action: &FocusNext,
        _window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        cx.emit(TextInputEvent::FocusNext);
    }

    #[allow(clippy::unused_self)]
    fn focus_prev(
        &mut self,
        _action: &FocusPrev,
        _window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        cx.emit(TextInputEvent::FocusPrev);
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        window.focus(&self.focus_handle, cx);
        window.request_virtual_keyboard();
        if event.click_count >= 2 {
            self.is_selecting = false;
            self.selected_range = 0..self.content.len();
            self.selection_reversed = false;
            window.notify_text_selection_changed(&self.focus_handle);
            cx.notify();
            return;
        }
        self.is_selecting = true;
        let idx = self.index_for_mouse_position(event.position);
        if event.modifiers.shift {
            self.select_to(idx, window, cx);
        } else {
            self.move_to(idx, window, cx);
        }
    }

    fn on_mouse_up(
        &mut self,
        _event: &MouseUpEvent,
        _window: &mut Window,
        _cx: &mut Context<'_, Self>,
    ) {
        self.is_selecting = false;
    }

    fn on_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.is_selecting {
            let idx = self.index_for_mouse_position(event.position);
            self.select_to(idx, window, cx);
        }
    }
}

impl EntityInputHandler for TextInput {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<'_, Self>,
    ) -> Option<String> {
        let range = self.range_from_utf16(&range_utf16);
        let start = clamp_char_boundary(&self.content, range.start);
        let end = clamp_char_boundary(&self.content, range.end);
        let (lo, hi) = if start <= end {
            (start, end)
        } else {
            (end, start)
        };
        let clamped = lo..hi;
        actual_range.replace(self.range_to_utf16(&clamped));
        self.content.get(clamped).map(str::to_string)
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<'_, Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.range_to_utf16(&self.selected_range),
            reversed: self.selection_reversed,
        })
    }

    fn set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let range = self.range_from_utf16(&range_utf16);
        let start = clamp_char_boundary(&self.content, range.start);
        let end = clamp_char_boundary(&self.content, range.end);
        self.selected_range = if start <= end { start..end } else { end..start };
        self.selection_reversed = false;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn text_length_utf16(
        &mut self,
        _window: &mut Window,
        _cx: &mut Context<'_, Self>,
    ) -> Option<usize> {
        Some(self.content.encode_utf16().count())
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<'_, Self>,
    ) -> Option<Range<usize>> {
        self.marked_range
            .as_ref()
            .map(|range| self.range_to_utf16(range))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.marked_range = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let target_range = range_utf16
            .as_ref()
            .map(|r| self.range_from_utf16(r))
            .or_else(|| self.marked_range.clone())
            .unwrap_or_else(|| self.selected_range.clone());
        let (next, cursor) = replace_range_safe(&self.content, target_range, new_text);
        let changed = next != self.content.as_ref();
        self.content = SharedString::from(next);
        self.selected_range = cursor..cursor;
        self.selection_reversed = false;
        self.marked_range = None;
        if changed {
            self.invalid = false;
            cx.emit(TextInputEvent::Changed);
        }
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let target_range = range_utf16
            .as_ref()
            .map(|r| self.range_from_utf16(r))
            .or_else(|| self.marked_range.clone())
            .unwrap_or_else(|| self.selected_range.clone());
        let sanitized = sanitize_single_line(new_text);
        let start_hint = clamp_char_boundary(&self.content, target_range.start);
        let end_hint = clamp_char_boundary(&self.content, target_range.end);
        let insert_start = start_hint.min(end_hint);
        let (next, cursor) = replace_range_safe(&self.content, target_range, &sanitized);
        let changed = next != self.content.as_ref();
        self.content = SharedString::from(next);
        self.marked_range = (!sanitized.is_empty()).then_some(insert_start..cursor);
        let insertion_start_utf16 = offset_to_utf16(&self.content, insert_start);
        let inserted_len_utf16 = sanitized.encode_utf16().count();
        self.selected_range = new_selected_range_utf16.map_or(cursor..cursor, |selected| {
            let sel_start = insertion_start_utf16 + selected.start.min(inserted_len_utf16);
            let sel_end = insertion_start_utf16 + selected.end.min(inserted_len_utf16);
            offset_from_utf16(&self.content, sel_start)..offset_from_utf16(&self.content, sel_end)
        });
        self.selection_reversed = false;
        if changed {
            self.invalid = false;
            cx.emit(TextInputEvent::Changed);
        }
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<'_, Self>,
    ) -> Option<Bounds<Pixels>> {
        if self.content.is_empty() {
            return Some(Bounds::new(
                point(bounds.left(), bounds.top()),
                size(px(1.0), bounds.bottom() - bounds.top()),
            ));
        }
        let last_layout = self.last_layout.as_ref()?;
        if last_layout.text != self.content {
            return None;
        }
        let range = self.range_from_utf16(&range_utf16);
        let origin_x = bounds.left() - self.scroll_x;
        Some(Bounds::from_corners(
            point(
                origin_x + last_layout.x_for_index(range.start),
                bounds.top(),
            ),
            point(
                origin_x + last_layout.x_for_index(range.end),
                bounds.bottom(),
            ),
        ))
    }

    fn selection_bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Vec<Bounds<Pixels>> {
        self.bounds_for_range(range_utf16, bounds, window, cx)
            .into_iter()
            .collect()
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<'_, Self>,
    ) -> Option<usize> {
        if self.content.is_empty() {
            return Some(0);
        }
        let line_point = self.last_bounds?.localize(&point)?;
        let last_layout = self.last_layout.as_ref()?;
        if last_layout.text != self.content {
            return None;
        }
        let utf8_index = last_layout.closest_index_for_x(line_point.x + self.scroll_x);
        Some(offset_to_utf16(&self.content, utf8_index))
    }
}

struct TextElement {
    input: Entity<TextInput>,
}

struct PrepaintState {
    line: Option<ShapedLine>,
    cursor: Option<PaintQuad>,
    selection: Option<PaintQuad>,
    scroll_x: Pixels,
}

impl Element for TextElement {
    type RequestLayoutState = ();
    type PrepaintState = PrepaintState;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.0).into();
        style.size.height = window.line_height().into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let input = self.input.read(cx);
        let content = input.content.clone();
        let placeholder = input.placeholder.clone();
        let selected_range = input.selected_range.clone();
        let marked_range = input.marked_range.clone();
        let prev_scroll_x = input.scroll_x;
        let cursor = input.cursor_offset();
        let is_empty = content.is_empty();
        let style = window.text_style();

        let (display_text, text_color) = if is_empty {
            (placeholder, rgb(COLOR_DIM).into())
        } else {
            (content, rgb(COLOR_TEXT_BRIGHT).into())
        };

        let base_run = TextRun {
            len: display_text.len(),
            font: style.font(),
            color: text_color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let runs = if !is_empty
            && let Some(marked) = marked_range
            && marked.start < marked.end
            && marked.end <= display_text.len()
        {
            vec![
                TextRun {
                    len: marked.start,
                    ..base_run.clone()
                },
                TextRun {
                    len: marked.end - marked.start,
                    underline: Some(UnderlineStyle {
                        color: Some(base_run.color),
                        thickness: px(1.0),
                        wavy: false,
                    }),
                    ..base_run.clone()
                },
                TextRun {
                    len: display_text.len() - marked.end,
                    ..base_run
                },
            ]
            .into_iter()
            .filter(|run| run.len > 0)
            .collect()
        } else {
            vec![base_run]
        };

        let font_size = style.font_size.to_pixels(window.rem_size());
        let line = window
            .text_system()
            .shape_line(display_text, font_size, &runs, None);

        let viewport_w = bounds.size.width.max(px(1.0));
        let cursor_x = if is_empty {
            px(0.0)
        } else {
            line.x_for_index(cursor)
        };
        let scroll_margin = px(4.0);
        let mut scroll_x = if is_empty { px(0.0) } else { prev_scroll_x };
        if cursor_x - scroll_x > viewport_w - scroll_margin {
            scroll_x = (cursor_x - viewport_w + scroll_margin).max(px(0.0));
        } else if cursor_x < scroll_x {
            scroll_x = cursor_x.max(px(0.0));
        }
        let max_scroll = (line.width - viewport_w + scroll_margin).max(px(0.0));
        if scroll_x > max_scroll {
            scroll_x = max_scroll;
        }

        let origin_x = bounds.left() - scroll_x;
        let (selection, cursor_quad) = if !is_empty && !selected_range.is_empty() {
            (
                Some(fill(
                    Bounds::from_corners(
                        point(
                            origin_x + line.x_for_index(selected_range.start),
                            bounds.top(),
                        ),
                        point(
                            origin_x + line.x_for_index(selected_range.end),
                            bounds.bottom(),
                        ),
                    ),
                    rgba(0x38bd_f844),
                )),
                None,
            )
        } else {
            (
                None,
                Some(fill(
                    Bounds::new(
                        point(origin_x + cursor_x, bounds.top() + px(1.0)),
                        size(
                            px(1.5),
                            (bounds.bottom() - bounds.top() - px(2.0)).max(px(1.0)),
                        ),
                    ),
                    rgb(COLOR_ACCENT),
                )),
            )
        };

        PrepaintState {
            line: Some(line),
            cursor: cursor_quad,
            selection,
            scroll_x,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus_handle = self.input.read(cx).focus_handle.clone();
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.input.clone()),
            cx,
        );
        if let Some(selection) = prepaint.selection.take() {
            window.paint_quad(selection);
        }
        let scroll_x = prepaint.scroll_x;
        let Some(line) = prepaint.line.take() else {
            return;
        };
        let _ = line.paint(
            point(bounds.origin.x - scroll_x, bounds.origin.y),
            window.line_height(),
            gpui::TextAlign::Left,
            None,
            window,
            cx,
        );
        if focus_handle.is_focused(window)
            && let Some(cursor) = prepaint.cursor.take()
        {
            window.paint_quad(cursor);
        }
        self.input.update(cx, |input, _cx| {
            input.last_layout = Some(line);
            input.last_bounds = Some(bounds);
            input.scroll_x = scroll_x;
        });
    }
}

impl Render for TextInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let focus_handle = self.focus_handle(cx);
        let focused = focus_handle.is_focused(window);
        div()
            .id(self.id.clone())
            .w_full()
            .min_w(px(0.0))
            .key_context("TextInput")
            .track_focus(&focus_handle)
            .cursor(CursorStyle::IBeam)
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::home))
            .on_action(cx.listener(Self::end))
            .on_action(cx.listener(Self::paste_action))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::submit))
            .on_action(cx.listener(Self::focus_next))
            .on_action(cx.listener(Self::focus_prev))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .px_3()
            .py_2()
            .min_h(px(36.0))
            .rounded_lg()
            .bg(rgb(COLOR_ROOT))
            .border_1()
            .border_color(rgb(if self.invalid {
                COLOR_RED
            } else if focused {
                COLOR_ACCENT
            } else {
                COLOR_BORDER_CONTROL
            }))
            .hover(|style| {
                style.border_color(rgb(if self.invalid {
                    COLOR_RED
                } else if focused {
                    COLOR_ACCENT
                } else {
                    COLOR_BORDER_ACTIVE
                }))
            })
            .overflow_hidden()
            .flex()
            .items_center()
            .text_size(px(13.0))
            .line_height(px(20.0))
            .child(TextElement { input: cx.entity() })
    }
}

pub(crate) fn sanitize_single_line(raw: &str) -> String {
    raw.chars()
        .filter(|ch| *ch != '\r' && *ch != '\n')
        .collect()
}

pub(crate) fn clamp_char_boundary(text: &str, offset: usize) -> usize {
    let mut best = 0;
    for (idx, _) in text.char_indices() {
        if idx > offset {
            break;
        }
        best = idx;
    }
    if offset >= text.len() {
        text.len()
    } else {
        best
    }
}

pub(crate) fn prev_char_boundary(text: &str, offset: usize) -> usize {
    let clamped = clamp_char_boundary(text, offset);
    text.char_indices()
        .rev()
        .find_map(|(idx, _)| (idx < clamped).then_some(idx))
        .unwrap_or(0)
}

pub(crate) fn next_char_boundary(text: &str, offset: usize) -> usize {
    let clamped = clamp_char_boundary(text, offset);
    text.char_indices()
        .find_map(|(idx, _)| (idx > clamped).then_some(idx))
        .unwrap_or(text.len())
}

pub(crate) fn offset_from_utf16(text: &str, utf16_offset: usize) -> usize {
    let mut utf8_count = 0;
    let mut utf16_count = 0;
    for ch in text.chars() {
        if utf16_count >= utf16_offset {
            break;
        }
        utf16_count += ch.len_utf16();
        utf8_count += ch.len_utf8();
    }
    utf8_count
}

pub(crate) fn offset_to_utf16(text: &str, utf8_offset: usize) -> usize {
    let mut utf16_count = 0;
    let mut utf8_count = 0;
    for ch in text.chars() {
        if utf8_count >= utf8_offset {
            break;
        }
        utf8_count += ch.len_utf8();
        utf16_count += ch.len_utf16();
    }
    utf16_count
}

pub(crate) fn replace_range_safe(
    content: &str,
    range: Range<usize>,
    inserted: &str,
) -> (String, usize) {
    let a = clamp_char_boundary(content, range.start);
    let b = clamp_char_boundary(content, range.end);
    let (start, end) = if a <= b { (a, b) } else { (b, a) };
    let clean = sanitize_single_line(inserted);
    let prefix = content.get(..start).unwrap_or("");
    let suffix = content.get(end..).unwrap_or("");
    let mut out = String::with_capacity(prefix.len() + clean.len() + suffix.len());
    out.push_str(prefix);
    out.push_str(&clean);
    out.push_str(suffix);
    (out, start + clean.len())
}

#[cfg(test)]
mod tests;
