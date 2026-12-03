//! Mouse handling.
//!
//! Clicks select. Double and right clicks are bound in Luau like keys, as
//! `doubleclick` and `rightclick`.

use std::time::{Duration, Instant};

use ratatui::crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::{Position, Rect};

use crate::app::App;

const DOUBLE_CLICK: Duration = Duration::from_millis(400);

/// Where things were last drawn. Rebuilt on every frame.
#[derive(Default)]
pub struct Areas {
    /// View tabs and the view each shows.
    pub tabs: Vec<(Rect, usize)>,
    /// The list (0) and the list sections (their index + 1).
    pub panes: Vec<(Rect, usize)>,
    pub menu: Rect,
    pub picker: Rect,
    /// Footer buttons and the key each stands for.
    pub buttons: Vec<(Rect, String)>,
}

#[derive(Default)]
pub struct Clicks(Option<(Instant, (usize, usize), usize)>);

impl Clicks {
    /// Whether this click is the second one on the same row.
    fn double(&mut self, list: (usize, usize), row: usize) -> bool {
        let now = Instant::now();
        let double = self
            .0
            .is_some_and(|(at, l, r)| l == list && r == row && now - at < DOUBLE_CLICK);
        // A third click starts over.
        self.0 = (!double).then_some((now, list, row));
        double
    }
}

/// The item drawn at `at` in a bordered list scrolled down by `offset`.
fn row_at(area: Rect, at: Position, offset: usize, len: usize) -> Option<usize> {
    let inner = Rect {
        x: area.x + 1,
        y: area.y + 1,
        width: area.width.saturating_sub(2),
        height: area.height.saturating_sub(2),
    };
    let row = offset + usize::from(at.y.checked_sub(inner.y)?);
    (inner.contains(at) && row < len).then_some(row)
}

impl App {
    /// Returns whether the event meant anything, so motion doesn't redraw.
    pub fn on_mouse(&mut self, event: MouseEvent) -> bool {
        let at = Position::new(event.column, event.row);
        let right = match event.kind {
            MouseEventKind::Down(MouseButton::Left) => false,
            MouseEventKind::Down(MouseButton::Right) => true,
            MouseEventKind::ScrollUp => return self.wheel(at, "up"),
            MouseEventKind::ScrollDown => return self.wheel(at, "down"),
            _ => return false,
        };
        let button = self.areas.buttons.iter().find(|(r, _)| r.contains(at));
        let tab = self.areas.tabs.iter().find(|(r, _)| r.contains(at));
        if let Some(key) = button.map(|(_, key)| key.clone()) {
            self.input(&key);
        } else if let Some(&(_, view)) = tab {
            self.message = None;
            self.switch(view);
            self.settle();
        } else if self.menu.is_some() {
            self.click_menu(at);
            self.settle();
        } else if self.pager.is_some() {
            if right {
                self.input("rightclick");
            }
        } else if self.picker.is_some() {
            self.click_picker(at, right);
        } else {
            self.click_list(at, right);
        }
        true
    }

    /// A click on an entry runs it; a click elsewhere closes the menu.
    fn click_menu(&mut self, at: Position) {
        let area = self.areas.menu;
        let Some(menu) = self.menu.as_mut() else {
            return;
        };
        match row_at(area, at, menu.list.offset(), menu.visible.len()) {
            Some(row) => {
                menu.list.select(Some(row));
                self.command("confirm");
            }
            None if !area.contains(at) => self.menu = None,
            None => {}
        }
    }

    fn click_picker(&mut self, at: Position, right: bool) {
        let area = self.areas.picker;
        let Some(picker) = self.picker.as_mut() else {
            return;
        };
        let Some(row) = row_at(area, at, picker.offset, picker.matches.len()) else {
            return;
        };
        picker.selected = row;
        let double = self.clicks.double((usize::MAX, 0), row);
        if right {
            self.input("rightclick");
        } else if double {
            self.input("doubleclick");
        }
    }

    fn pane_at(&self, at: Position) -> Option<(Rect, usize)> {
        self.areas
            .panes
            .iter()
            .find(|(area, _)| area.contains(at))
            .copied()
    }

    fn click_list(&mut self, at: Position, right: bool) {
        let Some((area, pane)) = self.pane_at(at) else {
            return;
        };
        let current = self.current;
        let Some(view) = self.view_mut() else {
            return;
        };
        let Some(list) = view.listing(pane) else {
            return;
        };
        let Some(row) = row_at(area, at, list.state.offset(), list.matches.len()) else {
            return;
        };
        list.state.select(Some(row));
        view.focus_pane(pane);
        if pane == 0 {
            view.moved();
        }
        self.editing_filter = false;
        self.message = None;
        self.settle();
        let double = self.clicks.double((current, pane), row);
        if right {
            self.input("rightclick");
        } else if double {
            self.input("doubleclick");
        }
    }

    fn wheel(&mut self, at: Position, direction: &str) -> bool {
        if self.pager.is_some() {
            for _ in 0..3 {
                self.command(direction);
            }
            return true;
        }
        if self.menu.is_none() && self.picker.is_none() {
            let Some((_, pane)) = self.pane_at(at) else {
                return false;
            };
            if let Some(view) = self.view_mut() {
                view.focus_pane(pane);
            }
            self.editing_filter = false;
        }
        self.command(direction);
        self.settle();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_are_inside_the_border() {
        let area = Rect::new(0, 0, 10, 5);
        let at = |x, y| row_at(area, Position::new(x, y), 2, 4);
        assert_eq!(at(1, 1), Some(2));
        assert_eq!(at(8, 2), Some(3));
        // Past the last item, and on each border.
        assert_eq!(at(1, 3), None);
        assert_eq!(at(1, 0), None);
        assert_eq!(at(0, 1), None);
        assert_eq!(at(9, 1), None);
    }

    #[test]
    fn double_click_needs_the_same_row() {
        let mut clicks = Clicks::default();
        assert!(!clicks.double((0, 0), 1));
        assert!(!clicks.double((0, 0), 2));
        assert!(clicks.double((0, 0), 2));
        assert!(!clicks.double((0, 0), 2));
    }
}
