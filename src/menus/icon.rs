// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from IconButton.kt and the overlay/window icon dropdown menus
// in compose-miuix-ui (Apache-2.0).

use super::{
    DropdownColors, DropdownEntry, DropdownResponse, Items, Options, cascade, show_options,
};
use crate::{Colors, Symbol};
use egui::{
    Color32, CursorIcon, Painter, Rect, Response, Sense, Ui, UiBuilder, Vec2, Widget, WidgetInfo,
    WidgetType, emath::GuiRounding,
};

/// A 40-point icon button opening a single list of grouped choices.
/// The items' children are ignored in this variant.
pub type IconDropdownMenu<'a> = IconMenu<'a, false>;

/// A two-level menu. Activating a parent with children opens the secondary
/// panel. Activating a leaf reports its original group and item indices.
pub type IconCascadingDropdownMenu<'a> = IconMenu<'a, true>;

/// State of a cascading menu for the current frame.
pub struct CascadingDropdownResponse {
    pub response: Response,
    pub expanded: bool,
    /// A primary leaf reports `(group, item, None)`. A child reports
    /// `(group, parent, Some(child))`.
    pub activated: Option<(usize, usize, Option<usize>)>,
    /// Original group and item indices of the open submenu trigger.
    pub submenu: Option<(usize, usize)>,
}

type IconContent<'a> = dyn FnOnce(&Painter, Rect, Color32) + 'a;

enum Trigger<'a> {
    Symbol(Symbol),
    Custom(Box<IconContent<'a>>),
}

#[must_use = "Call show or add the menu to a Ui"]
pub struct IconMenu<'a, const CASCADING: bool> {
    content: Trigger<'a>,
    description: &'a str,
    size: Vec2,
    radius: f32,
    background: Color32,
    tint: Option<Color32>,
    entries: &'a [DropdownEntry<'a>],
    colors: Option<DropdownColors>,
    icons: &'a [crate::DropdownIcon<'a>],
    enabled: bool,
    collapse: bool,
    max_height: f32,
    window: bool,
    root_scaffold: bool,
    back: f32,
    expansion: Option<Box<dyn FnOnce(bool) + 'a>>,
    surface: Option<Box<cascade::Surface<'a>>>,
}

impl<'a, const C: bool> IconMenu<'a, C> {
    /// Empty groups are skipped without changing the reported indices.
    pub fn new(symbol: Symbol, entries: &'a [DropdownEntry<'a>]) -> Self {
        Self::build(Trigger::Symbol(symbol), symbol.name(), entries)
    }

    /// Paint custom content in the trigger's bounds using its current tint.
    /// The button owns accessibility, press feedback and input.
    pub fn custom(
        description: &'a str,
        entries: &'a [DropdownEntry<'a>],
        paint: impl FnOnce(&Painter, Rect, Color32) + 'a,
    ) -> Self {
        Self::build(Trigger::Custom(Box::new(paint)), description, entries)
    }

    fn build(content: Trigger<'a>, description: &'a str, entries: &'a [DropdownEntry<'a>]) -> Self {
        Self {
            content,
            description,
            size: Vec2::splat(40.),
            radius: 40.,
            background: Color32::TRANSPARENT,
            tint: None,
            entries,
            colors: None,
            icons: &[],
            enabled: true,
            collapse: C || entries.len() <= 1,
            max_height: f32::INFINITY,
            window: false,
            root_scaffold: true,
            back: 0.,
            expansion: None,
            surface: None,
        }
    }

    /// Observe changes in primary menu visibility, before any exit animation.
    pub fn on_expanded_change(mut self, f: impl FnOnce(bool) + 'a) -> Self {
        self.expansion = Some(Box::new(f));
        self
    }

    /// Set the trigger's background independently of the popup surface.
    pub fn background_color(mut self, color: Color32) -> Self {
        self.background = color;
        self
    }

    pub fn content_color(mut self, color: Color32) -> Self {
        self.tint = Some(color);
        self
    }

    /// The default 40-point radius gives a capsule or circle.
    pub fn corner_radius(mut self, radius: f32) -> Self {
        if radius.is_finite() {
            self.radius = radius.max(0.);
        }
        self
    }

    pub fn min_width(mut self, width: f32) -> Self {
        if width.is_finite() {
            self.size.x = width.max(0.);
        }
        self
    }

    pub fn min_height(mut self, height: f32) -> Self {
        if height.is_finite() {
            self.size.y = height.max(0.);
        }
        self
    }

    super::row_icon_options!(icons);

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
            icons: self.icons,
        };
        let size = match self.content {
            Trigger::Symbol(_) => self.size.max(Vec2::splat(24.)),
            Trigger::Custom(_) => self.size,
        };
        let (id, rect) = ui.allocate_space(size.round_to_pixels(ui.pixels_per_point()));
        let mut response =
            if self.enabled && self.entries.iter().any(|group| !group.items.is_empty()) {
                // The disabled branch creates a child Ui. Reserve its id here
                // too so a following open menu keeps the same anchor.
                ui.skip_ahead_auto_ids(1);
                ui.interact(rect, id, Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand)
            } else {
                ui.new_child(UiBuilder::new().max_rect(rect).disabled())
                    .interact(rect, id, Sense::click())
            };
        if !C {
            // The cascading popup also accepts arbitrary anchors, so it
            // filters the trigger itself.
            super::filter_activation(ui, &mut response);
        }
        response.widget_info(|| {
            WidgetInfo::labeled(WidgetType::Button, response.enabled(), self.description)
        });
        (response, items)
    }

    fn paint(self, ui: &Ui, hit: &Response, expanded: bool) {
        if !ui.is_rect_visible(hit.rect) {
            return;
        }
        let colors = Colors::of(ui);
        let painter = ui.painter_at(hit.rect);
        let center = hit.rect.center();
        let half = hit.rect.size().min_elem() * 0.5;
        let radius = self.radius.min(half);
        let circle = radius == half && hit.rect.width() == hit.rect.height();
        let face = |color| {
            if circle {
                painter.circle_filled(center, radius, color);
            } else if radius == half {
                painter.rect_filled(hit.rect, radius, color);
            } else {
                crate::Squircle::of(ui).fill(&painter, hit.rect, radius, color);
            }
        };
        if self.background.a() != 0 {
            face(self.background);
        }
        // The physical press precedes expansion. Keep the menu hold until
        // the exit animation finishes, then reveal any remaining release tint.
        let held = expanded
            || if C {
                cascade::present(hit)
            } else {
                crate::list_popup::present(hit)
            };
        let overlay = crate::MiuixIndication::from_colors(colors).overlay(ui, hit, held);
        if overlay.a() != 0 {
            face(overlay);
        }
        if hit.enabled() && hit.has_focus() {
            let stroke = (1.5, colors.primary);
            if circle {
                painter.circle_stroke(center, (radius - 1.).max(0.), stroke);
            } else {
                painter.rect_stroke(hit.rect, radius, stroke, egui::StrokeKind::Inside);
            }
        }
        let tint = if hit.enabled() {
            self.tint.unwrap_or(colors.on_surface_variant_actions)
        } else {
            colors.disabled_on_secondary_variant
        };
        match self.content {
            Trigger::Symbol(symbol) => {
                let side = 24.0_f32.round_to_pixels(ui.pixels_per_point());
                symbol.paint(
                    &painter,
                    Rect::from_center_size(center, Vec2::splat(side)),
                    tint,
                );
            }
            Trigger::Custom(paint) => paint(&painter, hit.rect, tint),
        }
    }
}

impl IconMenu<'_, false> {
    pub fn show(mut self, ui: &mut Ui) -> DropdownResponse {
        let (mut response, items) = self.trigger(ui);
        let mut popup = crate::ListPopup::new_in(ui, &response)
            .max_height(self.max_height)
            .window(self.window)
            .back_progress(self.back);
        popup.expansion = self.expansion.take();
        let (expanded, activated) = show_options(
            ui,
            &response,
            items,
            self.collapse,
            popup,
            self.root_scaffold || self.window,
            None,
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

impl<'a> IconMenu<'a, true> {
    /// Paint both menu surfaces using their animated bounds and outlines.
    pub fn surface(mut self, paint: impl Fn(&Painter, Rect, &[egui::Pos2]) + 'a) -> Self {
        self.surface = Some(Box::new(paint));
        self
    }

    pub fn show(mut self, ui: &mut Ui) -> CascadingDropdownResponse {
        let (response, items) = self.trigger(ui);
        let mut popup = cascade::CascadingListPopup::from_options(response, items)
            .window(self.window)
            .render_in_root_scaffold(self.root_scaffold)
            .collapse_on_selection(self.collapse)
            .max_height(self.max_height)
            .back_progress(self.back);
        popup.surface = self.surface.take();
        popup.expansion = self.expansion.take();
        let result = popup.show(ui);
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
    fn custom_trigger_paints_in_its_own_bounds_with_an_independent_face_and_tint() {
        let ctx = Context::default();
        let items = [DropdownItem::new("Edit")];
        let groups = [DropdownEntry::new(&items)];
        let mut observed = None;
        let output = ctx.run(Default::default(), |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                let trigger =
                    IconCascadingDropdownMenu::custom("Options", &groups, |p, rect, tint| {
                        observed = Some((rect, tint));
                        p.circle_filled(rect.center(), 8., tint);
                    })
                    .min_width(64.)
                    .min_height(32.)
                    .background_color(Color32::RED)
                    .corner_radius(8.)
                    .content_color(Color32::BLUE);
                let hit = ui.add(trigger);
                assert_eq!(hit.rect.size(), egui::vec2(64., 32.));
                assert_eq!(observed, Some((hit.rect, Color32::BLUE)));
            });
        });
        let rect = observed.unwrap().0;
        assert!(output.shapes.iter().any(|s| {
            matches!(&s.shape, Shape::Path(path)
                if path.fill == Color32::RED && path.points == crate::geometry::squircle_points(rect, 8.))
        }));
    }

    #[test]
    fn closing_an_icon_menu_early_restores_the_custom_press_tint_until_expiry() {
        use egui::{Event, Modifiers, PointerButton, RawInput, pos2};

        let items = [DropdownItem::new("Edit")];
        let entries = [DropdownEntry::new(&items)];
        let pos = pos2(20., 20.);
        let button = |pressed| Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Modifiers::NONE,
        };
        for cascading in [false, true] {
            let ctx = Context::default();
            let mut colors = Colors::fixed(false);
            colors.background = Color32::BLACK;
            colors.on_background = Color32::from_rgb(96, 160, 255);
            colors.apply(&ctx);
            ctx.style_mut(|s| s.animation_time = 0.);
            let draw = |time, events, press: f32| {
                let mut expected = None;
                let mut expanded = false;
                let output = ctx.run(
                    RawInput {
                        time: Some(time),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                            let hit = if cascading {
                                let menu =
                                    IconCascadingDropdownMenu::new(Symbol::Settings, &entries)
                                        .show(ui);
                                expanded = menu.expanded;
                                menu.response
                            } else {
                                let menu =
                                    IconDropdownMenu::new(Symbol::Settings, &entries).show(ui);
                                expanded = menu.expanded;
                                menu.response
                            };
                            let alpha = press + if hit.has_focus() { 0.12 } else { 0. };
                            expected =
                                (alpha > 0.).then(|| colors.on_background.gamma_multiply(alpha));
                        });
                    },
                );
                let painted = output.shapes.iter().find_map(|entry| match &entry.shape {
                    Shape::Circle(c) if c.center == pos && c.radius == 20. => Some(c.fill),
                    _ => None,
                });
                assert_eq!(painted, expected, "cascading={cascading} at {time}");
                expanded
            };
            assert!(!draw(0., vec![], 0.));
            assert!(!draw(
                0.1,
                vec![Event::PointerMoved(pos), button(true)],
                36. / 255. + 0.06
            ));
            assert!(draw(
                0.2,
                vec![button(false), Event::PointerGone],
                20. / 255.
            ));
            let escape = Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            };
            assert!(!draw(0.3, vec![escape], 36. / 255.));
            assert!(!draw(0.41, vec![], 0.));
        }
    }

    #[test]
    fn each_enabled_icon_trigger_requests_feedback_only_when_opening() {
        use egui::{Event, Modifiers, PointerButton, RawInput};

        let items = [DropdownItem::new("Edit")];
        let entries = [DropdownEntry::new(&items)];
        for cascading in [false, true] {
            for enabled in [false, true] {
                let ctx = Context::default();
                let changes = std::cell::RefCell::new(Vec::new());
                let notify = |expanded| changes.borrow_mut().push(expanded);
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
                                            .on_expanded_change(notify)
                                            .enabled(enabled),
                                    )
                                } else {
                                    ui.add(
                                        IconDropdownMenu::new(Symbol::Settings, &entries)
                                            .on_expanded_change(notify)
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
                assert_eq!(changes.borrow().len(), usize::from(enabled));
                draw(vec![Event::Key {
                    key: egui::Key::Escape,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                }]);
                draw(vec![]);
                let expected: &[bool] = if enabled { &[true, false] } else { &[] };
                assert_eq!(changes.borrow().as_slice(), expected);
            }
        }
    }

    #[test]
    fn toggling_a_sibling_trigger_does_not_orphan_an_open_menu() {
        let ctx = Context::default();
        let items = [DropdownItem::new("Edit")];
        let entries = [DropdownEntry::new(&items)];
        let render = |enabled| {
            let mut result = None;
            let _ = ctx.run(Default::default(), |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    ui.add(IconDropdownMenu::new(Symbol::Settings, &entries).enabled(enabled));
                    result =
                        Some(IconCascadingDropdownMenu::new(Symbol::Settings, &entries).show(ui));
                });
            });
            result.unwrap()
        };
        let anchor = render(true).response;
        egui::Popup::open_id(&ctx, egui::Popup::default_response_id(&anchor));
        for enabled in [true, false, true] {
            let menu = render(enabled);
            assert_eq!(menu.response.id, anchor.id);
            assert!(menu.expanded);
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
