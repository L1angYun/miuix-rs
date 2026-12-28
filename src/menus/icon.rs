// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from IconButton.kt and the overlay/window icon dropdown menus
// in compose-miuix-ui (Apache-2.0).

use super::{
    DropdownColors, DropdownEntry, DropdownResponse, Items, Options, cascade, show_options,
};
use crate::{Colors, Symbol};
use egui::{
    Color32, CursorIcon, Rect, Response, Sense, Ui, UiBuilder, Vec2, Widget, WidgetInfo,
    WidgetType, emath::GuiRounding,
};

/// A 40-point icon button opening a single list of grouped choices.
/// The items' children are ignored in this variant.
pub type IconDropdownMenu<'a> = IconMenu<'a, false>;

/// A two-level menu. Activating a parent with children opens the secondary
/// panel. Activating a leaf reports its original group and item indices.
pub type IconCascadingDropdownMenu<'a> = IconMenu<'a, true>;

/// State of an icon-triggered cascading menu for the current frame.
pub struct CascadingDropdownResponse {
    pub response: Response,
    pub expanded: bool,
    /// A primary leaf reports `(group, item, None)`. A child reports
    /// `(group, parent, Some(child))`.
    pub activated: Option<(usize, usize, Option<usize>)>,
    /// Original group and item indices of the open submenu trigger.
    pub submenu: Option<(usize, usize)>,
}

#[must_use = "Call show or add the menu to a Ui"]
pub struct IconMenu<'a, const CASCADING: bool> {
    symbol: Symbol,
    description: &'a str,
    entries: &'a [DropdownEntry<'a>],
    colors: Option<DropdownColors>,
    enabled: bool,
    collapse: bool,
    max_height: f32,
    window: bool,
    root_scaffold: bool,
    back: f32,
}

impl<'a, const C: bool> IconMenu<'a, C> {
    /// Empty groups are skipped without changing the reported indices.
    pub fn new(symbol: Symbol, entries: &'a [DropdownEntry<'a>]) -> Self {
        Self {
            symbol,
            description: symbol.name(),
            entries,
            colors: None,
            enabled: true,
            collapse: C || entries.len() <= 1,
            max_height: f32::INFINITY,
            window: false,
            root_scaffold: true,
            back: 0.,
        }
    }

    /// Option colors shared by the primary and secondary lists.
    pub fn colors(mut self, colors: DropdownColors) -> Self {
        self.colors = Some(colors);
        self
    }

    /// Accessible label for the trigger. Defaults to the symbol name.
    pub fn content_description(mut self, description: &'a str) -> Self {
        self.description = description;
        self
    }

    /// Request the host's window-backed popup surface when available.
    pub fn window(mut self, window: bool) -> Self {
        self.window = window;
        self
    }

    /// Only the single-level multi-group variant stays open by default.
    pub fn collapse_on_selection(mut self, collapse: bool) -> Self {
        self.collapse = collapse;
        self
    }

    /// Limit the visible popup height in logical points.
    pub fn max_height(mut self, height: f32) -> Self {
        if height.is_finite() && height > 0. {
            self.max_height = height;
        }
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Live predictive-back fraction for the topmost panel, from 0 to 1.
    pub fn back_progress(mut self, progress: f32) -> Self {
        self.back = if progress.is_finite() {
            progress.clamp(0., 1.)
        } else {
            0.
        };
        self
    }

    /// Confine the overlay to the closest scaffold when false. Window
    /// variants always use the entire available window.
    pub fn render_in_root_scaffold(mut self, root: bool) -> Self {
        self.root_scaffold = root;
        self
    }

    fn trigger(&self, ui: &mut Ui) -> (Response, Options<'a>) {
        let items = Options {
            items: Items::Groups(self.entries),
            selected: None,
            colors: self.colors,
        };
        let side = 40.0_f32.round_to_pixels(ui.pixels_per_point());
        let (id, rect) = ui.allocate_space(Vec2::splat(side));
        let mut response =
            if self.enabled && self.entries.iter().any(|group| !group.items.is_empty()) {
                ui.interact(rect, id, Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand)
            } else {
                ui.new_child(UiBuilder::new().max_rect(rect).disabled())
                    .interact(rect, id, Sense::click())
            };
        super::filter_activation(ui, &mut response);
        response.widget_info(|| {
            WidgetInfo::labeled(WidgetType::Button, response.enabled(), self.description)
        });
        (response, items)
    }

    fn paint(&self, ui: &Ui, hit: &Response, expanded: bool) {
        if !ui.is_rect_visible(hit.rect) {
            return;
        }
        let colors = Colors::of(ui);
        let painter = ui.painter_at(hit.rect);
        let center = hit.rect.center();
        let radius = hit.rect.width().min(hit.rect.height()) * 0.5;
        // Hold the pressed indication while the anchored popup owns input.
        let held = expanded
            || hit.is_pointer_button_down_on()
            || if C {
                cascade::present(hit)
            } else {
                crate::list_popup::present(hit)
            };
        if hit.enabled() && (held || hit.hovered() || hit.has_focus()) {
            let alpha = if held { 26 } else { 14 };
            let fill = if colors.dark {
                Color32::from_white_alpha(alpha)
            } else {
                Color32::from_black_alpha(alpha)
            };
            painter.circle_filled(center, radius, fill);
            if hit.has_focus() {
                painter.circle_stroke(center, (radius - 1.).max(0.), (1.5, colors.primary));
            }
        }
        let tint = if hit.enabled() {
            colors.on_surface_variant_actions
        } else {
            colors.disabled_on_secondary_variant
        };
        let side = 24.0_f32.round_to_pixels(ui.pixels_per_point());
        self.symbol.paint(
            &painter,
            Rect::from_center_size(center, Vec2::splat(side)),
            tint,
        );
    }
}

impl IconMenu<'_, false> {
    pub fn show(self, ui: &mut Ui) -> DropdownResponse {
        let (mut response, items) = self.trigger(ui);
        let (expanded, activated) = show_options(
            ui,
            &response,
            items,
            self.collapse,
            crate::ListPopup::new(&response)
                .max_height(self.max_height)
                .window(self.window)
                .back_progress(self.back),
            self.root_scaffold || self.window,
        );
        super::menu_feedback(&response, expanded, activated);
        if activated.is_some() {
            response.mark_changed();
            ui.ctx().request_repaint();
        }
        self.paint(ui, &response, expanded);
        DropdownResponse {
            response,
            expanded,
            activated,
        }
    }
}

impl IconMenu<'_, true> {
    pub fn show(self, ui: &mut Ui) -> CascadingDropdownResponse {
        let (response, items) = self.trigger(ui);
        let mut bounds = ui.ctx().screen_rect();
        if !self.root_scaffold
            && !self.window
            && let Some(pane) = super::scaffold_bounds(ui)
        {
            bounds = pane;
        }
        let host = super::host::Host::new(
            ui.ctx(),
            egui::Popup::default_response_id(&response),
            bounds,
            self.window,
        );
        let result = cascade::show(
            ui,
            response,
            items,
            self.collapse,
            self.max_height,
            host,
            self.back,
        );
        // Cascading lists only request feedback for the trigger in Miuix.
        super::menu_feedback(&result.response, result.expanded, None);
        self.paint(ui, &result.response, result.expanded);
        result
    }
}

impl Widget for IconMenu<'_, false> {
    fn ui(self, ui: &mut Ui) -> Response {
        self.show(ui).response
    }
}

impl Widget for IconMenu<'_, true> {
    fn ui(self, ui: &mut Ui) -> Response {
        self.show(ui).response
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menus::DropdownItem;
    use egui::{CentralPanel, Context, Frame, Shape};

    #[test]
    fn trigger_uses_the_action_color_and_centers_the_symbol() {
        let ctx = Context::default();
        let items = [DropdownItem::new("Edit")];
        let groups = [DropdownEntry::new(&items)];
        let mut expected = None;
        let output = ctx.run(Default::default(), |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                let hit = ui.add(
                    IconDropdownMenu::new(Symbol::Settings, &groups).content_description("Options"),
                );
                assert_eq!(hit.rect.size(), Vec2::splat(40.));
                assert!(hit.enabled());
                expected = Some((hit.rect.center(), Colors::of(ui).on_surface_variant_actions));
            });
        });
        let (center, tint) = expected.unwrap();
        let mesh = output
            .shapes
            .iter()
            .find_map(|shape| {
                if let Shape::Mesh(mesh) = &shape.shape {
                    Some(mesh)
                } else {
                    None
                }
            })
            .unwrap();
        assert_eq!(
            mesh.calc_bounds(),
            Rect::from_center_size(center, Vec2::splat(24.))
        );
        assert!(mesh.vertices.iter().all(|v| v.color == tint));
    }

    #[test]
    fn each_enabled_icon_trigger_requests_feedback_only_when_opening() {
        use egui::{Event, Modifiers, PointerButton, RawInput};

        let items = [DropdownItem::new("Edit")];
        let entries = [DropdownEntry::new(&items)];
        for cascading in [false, true] {
            for enabled in [false, true] {
                let ctx = Context::default();
                let draw = |events| {
                    let mut trigger = None;
                    let _ = ctx.run(
                        RawInput {
                            events,
                            ..Default::default()
                        },
                        |ctx| {
                            CentralPanel::default().show(ctx, |ui| {
                                trigger = Some(if cascading {
                                    ui.add(
                                        IconCascadingDropdownMenu::new(Symbol::Settings, &entries)
                                            .enabled(enabled),
                                    )
                                } else {
                                    ui.add(
                                        IconDropdownMenu::new(Symbol::Settings, &entries)
                                            .enabled(enabled),
                                    )
                                });
                            });
                        },
                    );
                    trigger.unwrap()
                };
                let trigger = draw(vec![]);
                let pos = trigger.rect.center();
                let button = |pressed| Event::PointerButton {
                    pos,
                    pressed,
                    button: PointerButton::Primary,
                    modifiers: Modifiers::NONE,
                };
                draw(vec![Event::PointerMoved(pos), button(true)]);
                assert!(crate::take_haptic_events(&ctx).is_empty());
                draw(vec![button(false)]);
                let events = crate::take_haptic_events(&ctx);
                if enabled {
                    assert_eq!(events.len(), 1);
                    assert_eq!(events[0].source, trigger.id);
                    assert_eq!(events[0].kind, crate::HapticFeedbackType::ContextClick);
                } else {
                    assert!(events.is_empty());
                }
                draw(vec![]);
                assert!(crate::take_haptic_events(&ctx).is_empty());
            }
        }
    }

    #[test]
    fn both_variants_skip_empty_groups_and_keep_the_original_indices() {
        let items = [DropdownItem::new("Unavailable").enabled(false)];
        let empty = DropdownEntry::new(&[]);
        let groups = [empty, DropdownEntry::new(&items)];
        let single = IconDropdownMenu::new(Symbol::Settings, &groups[1..]);
        let multi = IconCascadingDropdownMenu::new(Symbol::Settings, &groups).back_progress(2.);
        assert!(single.collapse);
        assert!(multi.collapse);
        assert!(!IconDropdownMenu::new(Symbol::Settings, &groups).collapse);
        assert!(
            !IconCascadingDropdownMenu::new(Symbol::Settings, &groups)
                .collapse_on_selection(false)
                .collapse
        );
        assert_eq!(multi.back, 1.);
        let _ = Context::default().run(Default::default(), |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let (hit, items) = multi.trigger(ui);
                let rows = items.rows();
                assert!(hit.enabled());
                assert_eq!(rows.len(), 1);
                assert_eq!(rows[0].index, (1, 0));
                assert!(!rows[0].item.enabled);
                let empty = ui.add(IconDropdownMenu::new(Symbol::Settings, &groups[..1]));
                let disabled = ui
                    .add(IconCascadingDropdownMenu::new(Symbol::Settings, &groups).enabled(false));
                assert!(!empty.enabled() && !disabled.enabled());
            });
        });
    }
}
