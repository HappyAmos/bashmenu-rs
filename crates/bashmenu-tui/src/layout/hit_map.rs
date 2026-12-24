//! Screen-space hit-testing map populated during HTML layout rendering.

use ratatui::layout::Rect;

/// Semantic UI element under a screen coordinate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HitTarget {
    /// Clickable/scrollable menu item at `items[index]`.
    MenuItem(usize),
    /// Main scrollable menu viewport region.
    MenuViewport,
    /// Interactive help gutter region (supports hover expansion and clicks).
    HelpGutter,
    /// Status gutter region.
    StatusGutter,
    /// Plugin/user content row at `plugin_rows[index]`.
    PluginRow(usize),
    /// Named native widget mount region (`<widget id="..." />`).
    Widget(String),
    /// Clickable `<object type="clock" />` widget region (holds lowercase clock ID).
    ClockWidget(String),
    /// Clickable `<object type="plugin" />` widget region (holds lowercase plugin ID).
    PluginWidget(String),
    /// Outer window border frame.
    WindowBorder,
}

/// Ordered collection of `(Rect, HitTarget)` regions recorded during render.
///
/// Later entries (more specific child regions) take precedence over earlier
/// container entries when hit-testing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HitMap {
    entries: Vec<(Rect, HitTarget)>,
}

impl HitMap {
    /// Creates an empty hit map.
    pub fn new() -> Self {
        Self::default()
    }

    /// Clears all recorded regions for a new frame.
    pub fn clear(&mut self) {
        self.entries.clear();
    }

    /// Records a target rectangle if it has non-zero area.
    pub fn push(&mut self, rect: Rect, target: HitTarget) {
        if rect.width > 0 && rect.height > 0 {
            self.entries.push((rect, target));
        }
    }

    /// Returns the most specific `HitTarget` containing `(col, row)`, if any.
    pub fn hit_test(&self, col: u16, row: u16) -> Option<&HitTarget> {
        self.entries
            .iter()
            .rev()
            .find(|(rect, _)| Self::contains(*rect, col, row))
            .map(|(_, target)| target)
    }

    /// Returns `true` if any recorded region matching `predicate` contains
    /// `(col, row)`.
    pub fn hits_where(&self, col: u16, row: u16, predicate: impl Fn(&HitTarget) -> bool) -> bool {
        self.entries
            .iter()
            .rev()
            .any(|(rect, target)| predicate(target) && Self::contains(*rect, col, row))
    }

    /// Returns the recorded `Rect` for a named `<widget id="..." />` slot.
    pub fn widget_rect(&self, id: &str) -> Option<Rect> {
        self.entries
            .iter()
            .rev()
            .find_map(|(rect, target)| match target {
                HitTarget::Widget(name) if name == id => Some(*rect),
                _ => None,
            })
    }

    /// Returns the recorded `Rect` for the menu viewport, if present.
    pub fn menu_viewport(&self) -> Option<Rect> {
        self.entries
            .iter()
            .rev()
            .find_map(|(rect, target)| match target {
                HitTarget::MenuViewport => Some(*rect),
                _ => None,
            })
    }

    /// Returns the recorded `Rect` for the help gutter, if present.
    pub fn help_gutter_rect(&self) -> Option<Rect> {
        self.entries
            .iter()
            .rev()
            .find_map(|(rect, target)| match target {
                HitTarget::HelpGutter => Some(*rect),
                _ => None,
            })
    }

    /// Returns all recorded entries in insertion order.
    pub fn entries(&self) -> &[(Rect, HitTarget)] {
        &self.entries
    }

    #[inline]
    fn contains(rect: Rect, col: u16, row: u16) -> bool {
        col >= rect.x
            && col < rect.x.saturating_add(rect.width)
            && row >= rect.y
            && row < rect.y.saturating_add(rect.height)
    }
}
