//! Dirty-checked logical geometry tracking to avoid redundant native resize calls.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WebViewBounds {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub scale_factor: f64,
}

impl WebViewBounds {
    #[must_use]
    pub fn is_usable(self) -> bool {
        self.width >= 100.0 && self.height >= 120.0 && self.scale_factor > 0.0
    }

    #[must_use]
    pub fn differs_from(self, other: Self) -> bool {
        (self.x - other.x).abs() > 0.5
            || (self.y - other.y).abs() > 0.5
            || (self.width - other.width).abs() > 0.5
            || (self.height - other.height).abs() > 0.5
            || (self.scale_factor - other.scale_factor).abs() > 0.001
    }

    #[must_use]
    pub fn to_wry_rect(self) -> wry::Rect {
        wry::Rect {
            position: wry::dpi::LogicalPosition::new(self.x, self.y).into(),
            size: wry::dpi::LogicalSize::new(self.width, self.height).into(),
        }
    }
}

#[derive(Debug, Default)]
pub struct BoundsTracker {
    last: Option<WebViewBounds>,
}

impl BoundsTracker {
    /// Returns `true` when `next` is usable and differs meaningfully from the last applied rect.
    pub fn update(&mut self, next: WebViewBounds) -> bool {
        if !next.is_usable() {
            return false;
        }
        let changed = self.last.is_none_or(|prev| next.differs_from(prev));
        if changed {
            self.last = Some(next);
        }
        changed
    }

    pub fn invalidate(&mut self) {
        self.last = None;
    }
}

#[cfg(test)]
mod tests;
