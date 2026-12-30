// Copyright 2025, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

//! Popup geometry, dismiss requests and ordered overlay state.
//!
//! Coordinates are in egui points. Keep one [`OverlayStack`] per overlay host.
//! Render entries back to front and route input only to the top entry.

use egui::{Align, Id, Key, Pos2, Rect, Vec2, vec2};

mod transition;
pub(crate) use transition::OverlayClock;
pub use transition::{OverlayMotion, OverlayProgress, OverlayTransition};

/// Physical safe-area insets, including any reserved keyboard space.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SafeInsets {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl SafeInsets {
    /// Negative insets are ignored. Excessive insets collapse the available area.
    pub fn apply(self, bounds: Rect) -> Rect {
        if !bounds.is_finite() || bounds.is_negative() {
            return Rect::NOTHING;
        }
        let start = vec2(self.left, self.top).max(Vec2::ZERO);
        let end = vec2(self.right, self.bottom).max(Vec2::ZERO);
        let min = (bounds.min + start).min(bounds.max);
        Rect::from_min_max(min, (bounds.max - end).max(min))
    }
}

/// Preferred physical side of an anchor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PopupSide {
    #[default]
    Below,
    Above,
    Right,
    Left,
}

impl PopupSide {
    /// Prefer the requested side, flip when it cannot fit and the opposite
    /// side has more room, then constrain the popup to the available space.
    /// Alignment applies across the placement axis. The gap is nonnegative.
    pub fn place(self, safe: Rect, anchor: Rect, desired: Vec2, align: Align, gap: f32) -> Rect {
        if !safe.is_finite() || safe.is_negative() || !anchor.is_finite() || anchor.is_negative() {
            return Rect::NOTHING;
        }

        let axis = matches!(self, Self::Below | Self::Above) as usize;
        let cross = 1 - axis;
        let mut side = matches!(self, Self::Below | Self::Right) as usize;
        let mut size = desired.max(Vec2::ZERO).min(safe.size());
        let mut min = safe.min;
        let (lo, hi) = (safe.min[axis], safe.max[axis]);
        let gap = gap.max(0.0);
        let before = (anchor.min[axis] - gap).clamp(lo, hi);
        let after = (anchor.max[axis] + gap).clamp(lo, hi);
        let room = [before - lo, hi - after];

        if room[side] < size[axis] && room[1 - side] > room[side] {
            side = 1 - side;
        }
        size[axis] = size[axis].min(room[side]);
        min[axis] = if side == 0 {
            before - size[axis]
        } else {
            after
        };

        let offset = match align {
            Align::Min => anchor.min[cross],
            Align::Center => anchor.center()[cross] - size[cross] * 0.5,
            Align::Max => anchor.max[cross] - size[cross],
        };
        let limit = (safe.max[cross] - size[cross]).max(safe.min[cross]);
        min[cross] = offset.clamp(safe.min[cross], limit);
        Rect::from_min_size(min, size).intersect(safe)
    }
}

/// Look up a dismiss request for the enclosing modal or popup, if present.
///
/// A nested closable layout can intercept [egui::Ui::close]. This request
/// goes to the overlay itself, including native-window presentations. It
/// also works inside egui's own modals and popups. Obtain it each pass and
/// invoke it before the overlay's content closure returns.
///
/// ```
/// # fn content(ui: &mut egui::Ui) {
/// if let Some(dismiss) = miuix::local_dismiss(ui)
///     && ui.button("Done").clicked()
/// {
///     dismiss();
/// }
/// # }
/// ```
pub fn local_dismiss(ui: &egui::Ui) -> Option<impl Fn() + use<>> {
    use egui::{UiKind, containers::ClosableTag};

    // Share the owner's existing per-pass close flag. Multiple requests
    // coalesce without retaining the UI or a callback in Context memory.
    let tag = ui
        .stack()
        .iter()
        .filter(|node| matches!(node.kind(), Some(UiKind::Modal | UiKind::Popup)))
        .find_map(|node| node.tags().get_any(ClosableTag::NAME))?
        .clone()
        .downcast::<ClosableTag>()
        .ok()?;
    Some(move || tag.set_close())
}

/// Origin of a dismiss request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DismissReason {
    Content,
    Outside,
    Back,
}

/// A request can be vetoed before the host starts its exit transition.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DismissState {
    #[default]
    Open,
    Requested(DismissReason),
    Exiting {
        reopen: bool,
    },
}

impl DismissState {
    /// Coalesce repeated requests, preserving the first reason.
    pub fn request(&mut self, reason: DismissReason) -> bool {
        if *self != Self::Open {
            return false;
        }
        *self = Self::Requested(reason);
        true
    }

    /// Withdraw a pending request without removing the overlay.
    pub fn cancel(&mut self) -> Option<DismissReason> {
        let Self::Requested(reason) = *self else {
            return None;
        };
        *self = Self::Open;
        Some(reason)
    }

    /// Accept a pending request exactly once.
    pub fn begin_exit(&mut self) -> Option<DismissReason> {
        let Self::Requested(reason) = *self else {
            return None;
        };
        *self = Self::Exiting { reopen: false };
        Some(reason)
    }
}

/// Persistent interaction state for a popup, dialog or sheet.
#[derive(Clone, Debug)]
pub struct Overlay {
    pub rect: Rect,
    pub enabled: bool,
    pub dismiss_on_outside: bool,
    pub dismiss_on_back: bool,
    pub dismiss: DismissState,
    /// Stable item identity, preserved when another overlay covers this one.
    pub focus: Option<Id>,
}

/// A searchable row. Disabled rows remain visible but cannot receive focus.
#[derive(Clone, Copy, Debug)]
pub struct OverlayItem<'a> {
    pub id: Id,
    pub label: &'a str,
    pub enabled: bool,
}

/// Case-insensitive substring filtering in original display order.
pub fn filter_overlay_items<'a>(
    items: &'a [OverlayItem<'a>],
    query: &str,
) -> impl Iterator<Item = &'a OverlayItem<'a>> + 'a {
    let query = query.trim().to_lowercase();
    items
        .iter()
        .filter(move |item| query.is_empty() || item.label.to_lowercase().contains(&query))
}

#[derive(Clone, Debug)]
struct Entry {
    id: Id,
    parent: Option<Id>,
    overlay: Overlay,
    clock: Option<OverlayClock>,
}

/// Insertion order determines stacking order. Parents precede their children.
#[derive(Clone, Debug, Default)]
pub struct OverlayStack(Vec<Entry>);

impl OverlayStack {
    /// Open or refresh an entry without changing its stacking order.
    /// Reject missing parents and attempts to reparent an existing entry.
    /// Reopening during exit waits for [`Self::finish`].
    pub fn open(&mut self, id: Id, parent: Option<Id>, rect: Rect) -> Option<&mut Overlay> {
        if let Some(i) = self.0.iter().position(|e| e.id == id) {
            let entry = &mut self.0[i];
            if entry.parent != parent {
                return None;
            }
            entry.overlay.rect = rect;
            if let DismissState::Exiting { reopen } = &mut entry.overlay.dismiss {
                *reopen = true;
            }
            return Some(&mut entry.overlay);
        }
        if parent.is_some_and(|p| !self.0.iter().any(|e| e.id == p)) {
            return None;
        }
        self.0.push(Entry {
            id,
            parent,
            clock: None,
            overlay: Overlay {
                rect,
                enabled: true,
                dismiss_on_outside: true,
                dismiss_on_back: true,
                dismiss: DismissState::Open,
                focus: None,
            },
        });
        self.get_mut(id)
    }

    /// Set a controlled overlay's visibility to false, without a dismiss request.
    /// During exit this cancels a queued [Self::open] without restarting the
    /// animation. Returns true only when an exit should start. Call [Self::finish]
    /// once that exit ends, or immediately when animations are disabled.
    pub fn hide(&mut self, id: Id) -> bool {
        let Some(overlay) = self.get_mut(id) else {
            return false;
        };
        let start_exit = !matches!(overlay.dismiss, DismissState::Exiting { .. });
        overlay.dismiss = DismissState::Exiting { reopen: false };
        start_exit
    }

    pub fn iter(&self) -> impl DoubleEndedIterator<Item = (Id, &Overlay)> {
        self.0.iter().map(|e| (e.id, &e.overlay))
    }

    pub fn top(&self) -> Option<(Id, &Overlay)> {
        self.iter().next_back()
    }

    pub fn get_mut(&mut self, id: Id) -> Option<&mut Overlay> {
        self.0
            .iter_mut()
            .find(|e| e.id == id)
            .map(|e| &mut e.overlay)
    }

    // A blocked overlay shields everything beneath it, including during exit.
    fn active(&mut self) -> Option<&mut Overlay> {
        let mut id = self.0.last()?.id;
        for entry in self.0.iter().rev() {
            if entry.id != id {
                continue;
            }
            if !entry.overlay.enabled || entry.overlay.dismiss != DismissState::Open {
                return None;
            }
            let Some(parent) = entry.parent else { break };
            id = parent;
        }
        self.0.last_mut().map(|e| &mut e.overlay)
    }

    /// Pass the endpoints of a completed click, excluding cancelled gestures.
    /// Dragging from inside to outside never requests dismissal.
    pub fn outside_click(&mut self, press: Pos2, release: Pos2) -> bool {
        self.active().is_some_and(|o| {
            o.dismiss_on_outside
                && o.rect.is_positive()
                && press.is_finite()
                && release.is_finite()
                && !o.rect.contains(press)
                && !o.rect.contains(release)
                && o.dismiss.request(DismissReason::Outside)
        })
    }

    /// Handle one platform back action or Escape key press.
    pub fn back(&mut self) -> bool {
        self.active()
            .is_some_and(|o| o.dismiss_on_back && o.dismiss.request(DismissReason::Back))
    }

    /// Reconcile focus after filtering and optionally handle a key press.
    /// Returns the activated row for Enter or Space. Navigation wraps.
    pub fn navigate(
        &mut self,
        items: &[OverlayItem<'_>],
        query: &str,
        key: Option<Key>,
    ) -> Option<Id> {
        if key == Some(Key::Escape) {
            self.back();
            return None;
        }
        let overlay = self.active()?;
        let ids: Vec<_> = filter_overlay_items(items, query)
            .filter(|item| item.enabled)
            .map(|item| item.id)
            .collect();
        let n = ids.len();
        if n == 0 {
            overlay.focus = None;
            return None;
        }
        let current = ids.iter().position(|&id| Some(id) == overlay.focus);
        let index = match key {
            Some(Key::Home) => 0,
            Some(Key::End) => n - 1,
            Some(Key::ArrowDown) => current.map_or(0, |i| (i + 1) % n),
            Some(Key::ArrowUp) => current.map_or(n - 1, |i| (i + n - 1) % n),
            _ => current.unwrap_or(0),
        };
        overlay.focus = Some(ids[index]);
        matches!(key, Some(Key::Enter | Key::Space)).then_some(ids[index])
    }

    /// Remove rejected entries and all their dependents, returning removed
    /// identities front to back for cleanup. Independent overlays survive.
    pub fn retain(&mut self, mut keep: impl FnMut(Id, &Overlay) -> bool) -> Vec<Id> {
        let mut removed = Vec::new();
        self.0.retain(|e| {
            let orphan = e.parent.is_some_and(|p| removed.contains(&p));
            if orphan || !keep(e.id, &e.overlay) {
                removed.push(e.id);
                return false;
            }
            true
        });
        removed.reverse();
        removed
    }

    /// Complete an accepted exit, immediately if animations are disabled.
    /// A queued reopen preserves the entry and its stacking position.
    pub fn finish(&mut self, id: Id) -> Vec<Id> {
        if let Some(entry) = self.0.iter_mut().find(|entry| entry.id == id) {
            match entry.overlay.dismiss {
                DismissState::Exiting { reopen: true } => {
                    entry.overlay.dismiss = DismissState::Open;
                    entry.clock = None;
                }
                DismissState::Exiting { reopen: false } => return self.retain(|k, _| k != id),
                _ => {}
            }
        }
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    const RECT: Rect = Rect::from_min_max(pos2(10.0, 10.0), pos2(90.0, 90.0));

    fn dismiss_inside_child(ui: &mut egui::Ui) {
        ui.scope_builder(egui::UiBuilder::new().closable(), |ui| {
            let dismiss = local_dismiss(ui).expect("overlay dismissal");
            ui.label("Nested");
            dismiss();
            dismiss();
            assert!(!ui.should_close());
            assert!(ui.will_parent_close());
        });
    }

    #[test]
    fn local_dismiss_ignores_nested_closable_content_in_dialogs_and_sheets() {
        for window in [false, true] {
            for sheet in [false, true] {
                let ctx = egui::Context::default();
                ctx.style_mut(|style| style.animation_time = 0.);
                let mut open = true;
                let mut requested = false;
                let _ = ctx.run(Default::default(), |ctx| {
                    requested |= if sheet {
                        crate::BottomSheet::new("sheet")
                            .window(window)
                            .allow_dismiss(false)
                            .show(ctx, &mut open, dismiss_inside_child)
                            .dismiss_requested
                    } else {
                        crate::Dialog::new("Dialog")
                            .window(window)
                            .allow_dismiss(false)
                            .show_open(ctx, &mut open, dismiss_inside_child)
                            .dismiss_requested
                    };
                });
                assert!(requested && !open);
            }
        }
    }

    #[test]
    fn local_dismiss_is_absent_outside_an_overlay_and_respects_controlled_visibility() {
        for window in [false, true] {
            let ctx = egui::Context::default();
            ctx.style_mut(|style| style.animation_time = 0.);
            let mut requested = 0;
            let _ = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.scope_builder(egui::UiBuilder::new().closable(), |ui| {
                        assert!(local_dismiss(ui).is_none());
                        let anchor = ui.button("List");
                        crate::ListPopup::new(&anchor)
                            .window(window)
                            .visible(true)
                            .on_dismiss_request(|| requested += 1)
                            .show(dismiss_inside_child);
                        assert!(!ui.should_close());
                    });
                });
            });
            assert_eq!(requested, 1);
            assert!(egui::Popup::is_any_open(&ctx));
        }
    }

    #[test]
    fn placement_flips_and_respects_nonzero_safe_origin() {
        let bounds = Rect::from_min_max(pos2(10.0, 20.0), pos2(310.0, 220.0));
        let safe = SafeInsets {
            left: 8.0,
            top: 12.0,
            right: 16.0,
            bottom: 20.0,
        }
        .apply(bounds);
        let anchor = Rect::from_min_max(pos2(270.0, 170.0), pos2(300.0, 190.0));
        let popup = PopupSide::Below.place(safe, anchor, vec2(100.0, 60.0), Align::Min, 4.0);
        assert_eq!(popup.min, pos2(194.0, 106.0));
        assert_eq!(popup.max, pos2(294.0, 166.0));
        let wide = PopupSide::Right.place(safe, anchor, vec2(400.0, 300.0), Align::Max, 4.0);
        assert_eq!(wide, Rect::from_min_max(safe.min, pos2(266.0, 200.0)));
    }

    #[test]
    fn outside_cancel_and_deferred_reopen() {
        let mut stack = OverlayStack::default();
        let id = Id::new("popup");
        stack.open(id, None, RECT).unwrap();
        let outside = pos2(0.0, 0.0);
        assert!(!stack.outside_click(RECT.center(), outside));
        assert!(stack.outside_click(outside, outside));
        assert!(!stack.back());
        assert_eq!(
            stack.get_mut(id).unwrap().dismiss.cancel(),
            Some(DismissReason::Outside)
        );
        assert!(stack.back());
        assert_eq!(
            stack.get_mut(id).unwrap().dismiss.begin_exit(),
            Some(DismissReason::Back)
        );
        stack.open(id, None, RECT).unwrap();
        assert!(stack.finish(id).is_empty());
        assert_eq!(stack.top().unwrap().1.dismiss, DismissState::Open);
        assert_eq!(stack.iter().count(), 1);
    }

    #[test]
    fn hiding_again_during_exit_withdraws_only_the_queued_reopen() {
        let mut stack = OverlayStack::default();
        let [base, popup, child] = [1, 2, 3].map(Id::new);
        stack.open(base, None, RECT).unwrap();
        stack.open(popup, None, RECT).unwrap();
        stack.open(child, Some(popup), RECT).unwrap();

        // The last visibility change wins without starting a second exit.
        assert!(stack.hide(popup));
        stack.open(popup, None, RECT).unwrap();
        assert!(!stack.hide(popup));
        assert!(!stack.back());
        assert_eq!(stack.finish(popup), vec![child, popup]);
        assert!(!stack.hide(popup));
        assert_eq!(stack.top().unwrap().0, base);

        // The owner can accept a pending request and then change its mind.
        assert!(stack.back());
        assert!(stack.hide(base));
        stack.open(base, None, RECT).unwrap();
        assert!(stack.finish(base).is_empty());
        assert_eq!(stack.top().unwrap().1.dismiss, DismissState::Open);
    }

    #[test]
    fn dependency_removal_preserves_unrelated_entries() {
        let mut stack = OverlayStack::default();
        let [a, b, c, d] = [1, 2, 3, 4].map(Id::new);
        assert!(stack.open(b, Some(a), RECT).is_none());
        stack.open(a, None, RECT).unwrap();
        stack.open(b, Some(a), RECT).unwrap();
        stack.open(c, None, RECT).unwrap();
        stack.open(d, Some(b), RECT).unwrap().enabled = false;
        assert!(!stack.back());
        assert_eq!(stack.retain(|id, _| id != a), vec![d, b, a]);
        assert_eq!(stack.top().unwrap().0, c);
    }

    #[test]
    fn filtered_focus_skips_disabled_rows_and_wraps() {
        let mut stack = OverlayStack::default();
        stack.open(Id::new("menu"), None, RECT).unwrap();
        let rows = ["Alpha", "Beta", "Gamma"].map(|label| OverlayItem {
            id: Id::new(label),
            label,
            enabled: label != "Beta",
        });
        stack.navigate(&rows, "", Some(Key::ArrowUp));
        assert_eq!(
            stack.navigate(&rows, "", Some(Key::Enter)),
            Some(rows[2].id)
        );
        stack.navigate(&rows, "", Some(Key::ArrowDown));
        assert_eq!(
            stack.navigate(&rows, " ALP ", Some(Key::Space)),
            Some(rows[0].id)
        );
        assert_eq!(stack.navigate(&rows, "beta", Some(Key::Enter)), None);
        assert_eq!(stack.top().unwrap().1.focus, None);
        stack.navigate(&rows, "", Some(Key::Escape));
        assert_eq!(
            stack.top().unwrap().1.dismiss,
            DismissState::Requested(DismissReason::Back)
        );
    }
}
