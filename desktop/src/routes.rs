// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of ComponentDemo.kt and the component destinations.
pub(crate) mod dialog_snapshots;
mod expansion;
pub(crate) mod menu_snapshots;
mod navigation;
pub(crate) mod snapshots;
#[cfg(test)]
mod transition_tests;
use crate::examples::Examples;
use egui::{
    Align2, Context, FontId, Frame, Id, LayerId, Order, Rect, Sense, Ui, UiBuilder, Vec2,
    emath::TSTransform, vec2,
};
use miuix::nav::{
    NavDisplay, NavExpansion, NavLayer, NavLifecycle, NavPhase, NavSourceShape,
    NavTransitionSource, nav_is_returning, nav_transform_group,
};
use miuix::{ArrowPreference, Card, NavController, Palette, SmallTitle, Snackbar, Symbol};
use std::collections::HashMap;

const GROUPS: &[(&str, &[&str])] = &[
    (
        "miuix-ui",
        &[
            "PullToRefresh",
            "Dialog",
            "BottomSheet",
            "Snackbar",
            "Slider",
            "ColorPicker",
            "ColorPalette",
            "NumberPicker",
        ],
    ),
    ("miuix-preference", &["Preferences"]),
    (
        "miuix-blur",
        &["Texture Blur", "Foreground Blur", "Progressive Blur"],
    ),
    ("miuix-glass", &["Glass Component"]),
    (
        "Other",
        &[
            "Navigation test",
            "MultiScaffold Test",
            "Nested Navigation Test",
            "Overscroll + Load More Test",
        ],
    ),
];

pub struct Routes {
    nav: NavController<&'static str>,
    display: NavDisplay<&'static str>,
    pages: HashMap<Id, Destination>,
    pub swipe_back: bool,
    pub style: usize,
    pub dim: bool,
    pub corner_clip: bool,
    pub squircle: bool,
    pub block_input: bool,
    pending: Option<NavTransitionSource>,
    anchors: HashMap<Id, NavTransitionSource>,
    lifecycle: NavLifecycle,
}

impl Default for Routes {
    fn default() -> Self {
        Self {
            nav: NavController::new("Home"),
            display: NavDisplay::new("component-routes"),
            pages: HashMap::new(),
            swipe_back: true,
            style: 0,
            dim: true,
            corner_clip: true,
            squircle: true,
            block_input: false,
            pending: None,
            anchors: HashMap::new(),
            lifecycle: NavLifecycle::default(),
        }
    }
}

// Keep state per stack entry. Two copies of the same route must never share
// scroll position, controls, or an inner navigation stack.
struct Destination {
    examples: Examples,
    message: Option<Snackbar>,
    glass: crate::glass_page::GlassPage,
    effects: crate::effects::Effects,
    count: usize,
    nested: usize,
    selected: Option<NavTransitionSource>,
    squircle: bool,
    expand_rows: bool,
    inner: NavController<usize>,
    inner_display: NavDisplay<usize>,
}

impl Destination {
    fn new(id: Id) -> Self {
        Self {
            examples: Examples::default(),
            message: None,
            glass: Default::default(),
            effects: Default::default(),
            count: 20,
            nested: 0,
            selected: None,
            squircle: true,
            expand_rows: false,
            inner: NavController::new(1),
            inner_display: NavDisplay::new(id.with("inner")),
        }
    }
}

impl Routes {
    pub fn links(&mut self, ui: &mut Ui, search: &str) -> bool {
        let mut any = false;
        for &(group, links) in GROUPS {
            let visible = |name: &&str| {
                name.to_lowercase().contains(search) || group.to_lowercase().contains(search)
            };
            if !links.iter().any(visible) {
                continue;
            }
            any = true;
            ui.add_space(12.);
            if group != "miuix-ui" {
                ui.add(SmallTitle::new(group).inset(16.));
            }
            Card::new().show(ui, |ui| {
                for name in links.iter().copied().filter(visible) {
                    let (response, origin) = if self.style == 2 {
                        let (hit, source) = NavTransitionSource::capture(
                            ui,
                            NavSourceShape::Corners([16.; 4]),
                            Palette::of(ui).surface_container,
                            |ui| ui.add(ArrowPreference::new(name)),
                        );
                        (hit, Some(source))
                    } else {
                        (ui.add(ArrowPreference::new(name)), None)
                    };
                    if response.clicked()
                        && self.nav.current() == Some(&"Home")
                        && !self.display.blocks_input()
                    {
                        self.pending = origin;
                        self.push(ui.ctx(), name);
                    }
                }
            });
        }
        any
    }

    pub fn open(&mut self, name: &str) -> Result<(), String> {
        let Some(&route) = GROUPS
            .iter()
            .flat_map(|(_, r)| r.iter())
            .find(|r| r.eq_ignore_ascii_case(name))
        else {
            return Err(format!("Unknown component: {name}"));
        };
        self.nav.push(route);
        Ok(())
    }

    fn push(&mut self, ctx: &Context, route: &'static str) {
        self.nav.push(route);
        ctx.request_repaint();
    }

    #[cfg(test)]
    fn show(&mut self, ctx: &Context, p: Palette) -> bool {
        self.present(ctx, p, |_| {})
    }

    /// Lay out the shell before the entry above it, so a returning expansion
    /// sees the live placement after scrolling, resizing or filtering.
    pub fn present(&mut self, ctx: &Context, p: Palette, shell: impl FnOnce(&mut Self)) -> bool {
        let screen = ctx.available_rect();
        let previous = self.display.current_id();
        let inner_owns_back = self.nav.current() == Some(&"Nested Navigation Test")
            && previous
                .and_then(|id| self.pages.get(&id))
                .is_some_and(|page| page.inner.back_stack.len() > 1);
        self.display.swipe_enabled = self.swipe_back;
        self.display.cross_activity = self.style == 1
            && self.pending.is_none()
            && !previous.is_some_and(|id| self.anchors.contains_key(&id));
        self.display
            .update(ctx, &mut self.nav, screen, !inner_owns_back);
        self.pages.retain(|id, _| self.display.contains(*id));

        self.anchors.retain(|id, _| self.display.contains(*id));
        self.lifecycle.retain(|id| self.display.contains(id));
        let current = self.display.current_id();
        if let Some(source) = self.pending.take()
            && let Some(target) = current
            && previous != current
        {
            self.anchors.insert(target, source);
        }
        let blocked = self.display.blocks_input();
        if blocked || (previous.is_some() && previous != self.display.current_id()) {
            // Release focus from the old owner once. A newly revealed text
            // field can then keep focus through the rest of the transition.
            ctx.memory_mut(|m| {
                if let Some(id) = m.focused() {
                    m.surrender_focus(id);
                }
            });
        }
        let moving = self.display.driver().phase() != NavPhase::Idle;
        let home = self.display.layers().find(|layer| layer.index == 0);
        let upper = self.display.layers().nth(1);
        let expansion = upper
            .as_ref()
            .and_then(|layer| self.anchors.get(&layer.id))
            .cloned();
        if let Some(source) = &expansion {
            source.request_live(ctx);
        }
        let depth = self.display.driver().depth();
        let cross = (self.style == 1 && expansion.is_none() && upper.is_some())
            .then(|| self.display.cross_activity_sample(ctx, screen));
        let lower = cross.map(|s| s.frame_at_depth(depth.fract(), false));
        let transform = match (home.as_ref(), lower) {
            (Some(_), Some(frame)) => frame.transform(screen),
            (Some(layer), _) if expansion.is_none() => {
                TSTransform::from_translation(vec2(layer.translation * screen.width(), 0.))
            }
            _ => TSTransform::IDENTITY,
        };
        ctx.set_transform_layer(LayerId::background(), transform);
        let has_home = home.is_some();
        let home_interactive = home.as_ref().is_some_and(|layer| layer.interactive);
        let home_opacity = if expansion.is_some() {
            1.
        } else {
            lower.map_or_else(|| home.as_ref().map_or(1., |l| l.opacity), |f| f.opacity)
        };
        let upper_id = upper.map(|layer| layer.id);
        if !moving && has_home {
            shell(self);
            return false;
        }
        let shield = self.block_input && depth.fract() != 0.;
        if blocked || shield {
            ctx.input_mut(|i| {
                i.raw_scroll_delta = Vec2::ZERO;
                i.smooth_scroll_delta = Vec2::ZERO;
                i.events.retain(|e| {
                    !matches!(
                        e,
                        egui::Event::Touch { .. } | egui::Event::MouseWheel { .. }
                    )
                });
            });
        }
        if cross.is_some() {
            // AOSP moves both pages. Paint a stationary surface in the space
            // revealed by the drift, even if Home itself has a layer transform.
            let bounds = transform.inverse() * screen;
            egui::Painter::new(ctx.clone(), LayerId::background(), bounds)
                .rect_filled(bounds, 0., p.surface);
        }
        if has_home {
            shell(self);
        }
        let id = Id::new("component-viewport");
        let overlay = LayerId::new(Order::Middle, id);
        if has_home {
            ctx.move_to_top(overlay);
        }
        // Keep leaving widgets on Home's layer for hit testing, and lift
        // only their paint commands over the shell after layout.
        let background = LayerId::background();
        let saved = (home_interactive && !shield)
            .then(|| ctx.graphics_mut(|g| std::mem::take(g.entry(background))));
        let layer_id = if has_home && saved.is_none() {
            overlay
        } else {
            background
        };
        let mut host = Ui::new(
            ctx.clone(),
            id,
            UiBuilder::new().layer_id(layer_id).max_rect(screen),
        );
        host.spacing_mut().item_spacing = Vec2::ZERO;
        if has_home && home_opacity < 1. {
            host.painter().rect_filled(
                screen,
                0.,
                p.page_surface.gamma_multiply(1. - home_opacity),
            );
        }
        for mut layer in self.display.layers().filter(|layer| layer.index != 0) {
            let is_upper = Some(layer.id) == upper_id;
            let phase = self.display.driver().phase();
            let page = self
                .pages
                .entry(layer.id)
                .or_insert_with(|| Destination::new(layer.id));
            page.inner_display.swipe_enabled = self.swipe_back;
            page.expand_rows = self.style == 2;
            page.squircle = self.squircle;
            if !self.dim {
                layer.scrim = 0.;
            }
            if shield {
                layer.interactive = false;
            }
            if let Some(source) = expansion.as_ref().filter(|_| is_upper) {
                let live = source.live(ctx);
                let returning = nav_is_returning(layer.removing, phase, false);
                if let Some(frame) = source.frame(
                    &mut self.lifecycle,
                    layer.id,
                    screen,
                    1. + depth - layer.index as f32,
                    returning,
                    live.as_ref(),
                ) {
                    if !frame.source_in_place()
                        && let Some(active) = &live
                    {
                        active.hide(ctx);
                    }
                    let effect = NavExpansion {
                        source: live.as_ref().unwrap_or(source),
                        frame,
                        squircle: self.squircle,
                        filter: crate::gpu::nav_filter,
                    };
                    effect.show(&layer, &mut host, p.page_surface, |ui| {
                        page.show(ui, p, &layer, &mut self.nav)
                    });
                }
            } else if let Some(sample) = cross {
                let frame = sample.frame_at_depth(depth - layer.index as f32, layer.removing);
                if is_upper && self.dim {
                    let amount = if p.dark { 0.8 } else { 0.2 };
                    let alpha = lower.unwrap().scrim * amount;
                    host.painter().rect_filled(
                        screen,
                        0.,
                        egui::Color32::from_black_alpha((alpha * 255.).round() as u8),
                    );
                }
                layer.translation = 0.;
                layer.opacity = 1.;
                layer.scrim = 0.;
                let start = host.painter().add(egui::Shape::Noop);
                layer.show(&mut host, screen, p.page_surface, |ui| {
                    page.show(ui, p, &layer, &mut self.nav)
                });
                let transform = frame.transform(screen);
                nav_transform_group(host.painter(), start, transform);
                let radius = if self.corner_clip && is_upper {
                    32. * frame.scale
                } else {
                    0.
                };
                let outline =
                    NavSourceShape::Corners([radius; 4]).outline(transform * screen, self.squircle);
                crate::gpu::nav_filter(host.painter(), start, &outline, frame.opacity);
            } else {
                if expansion.is_some() {
                    layer.translation = 0.;
                    layer.opacity = 1.;
                }
                layer.show(&mut host, screen, p.page_surface, |ui| {
                    page.show(ui, p, &layer, &mut self.nav)
                });
            }
            if let Some(origin) = page.selected.take() {
                self.pending = Some(origin);
            }
        }
        if shield {
            host.interact(
                screen,
                id.with("transition-shield"),
                Sense::click_and_drag(),
            );
        } else if blocked {
            self.display.shield(&mut host, screen);
        }
        drop(host);
        if let Some(saved) = saved {
            ctx.graphics_mut(|graphics| {
                let leaving = std::mem::replace(graphics.entry(background), saved);
                *graphics.entry(overlay) = leaving;
            });
        }
        !has_home
    }
}

impl Destination {
    fn show(
        &mut self,
        ui: &mut Ui,
        p: Palette,
        layer: &NavLayer<'_, &'static str>,
        nav: &mut NavController<&'static str>,
    ) {
        let route = *layer.key;
        if route == "Glass Component" {
            if self.glass.show(ui, &mut self.effects) && layer.interactive {
                nav.pop();
                ui.ctx().request_repaint();
            }
            return;
        }
        let (header, _) = ui.allocate_exact_size(vec2(ui.available_width(), 60.), Sense::hover());
        let center = header.left_center() + vec2(32., 0.);
        let hit = ui.interact(
            Rect::from_center_size(center, Vec2::splat(44.)),
            ui.id().with("back"),
            Sense::click(),
        );
        if hit.is_pointer_button_down_on() {
            ui.painter().circle_filled(center, 22., p.secondary);
        }
        Symbol::Back.paint(
            ui.painter(),
            Rect::from_center_size(center, Vec2::splat(28.)),
            p.on_background,
        );
        if hit
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
            && layer.interactive
        {
            nav.pop();
            ui.ctx().request_repaint();
        }
        let title = match route {
            "Navigation test" | "Expansion detail" => format!("Navigate Test {}", layer.index),
            "Nested Navigation Test" => "Nested Navigation".into(),
            _ => route.into(),
        };
        ui.painter().text(
            header.left_center() + vec2(63., 0.),
            Align2::LEFT_CENTER,
            title,
            FontId::proportional(19.),
            p.on_background,
        );
        if route.ends_with("Blur") {
            self.material(ui, route);
        } else if route == "Expansion detail" || GROUPS.last().unwrap().1.contains(&route) {
            self.other(ui, route, nav);
        } else if let Some(text) = self.examples.show(ui, route) {
            self.message = Some(Snackbar::new(text));
        }
        if layer.interactive
            && let Some(msg) = &mut self.message
            && msg.show(ui.ctx()).finished
        {
            self.message = None;
        }
    }

    fn material(&mut self, ui: &mut Ui, route: &str) {
        miuix::VerticalScrollBar::new()
            .id_salt(route)
            .show(ui, |ui| {
                Frame::NONE
                    .inner_margin(egui::Margin::symmetric(12, 0))
                    .show(ui, |ui| {
                        self.effects.show(ui, route);
                    });
            });
    }

    fn other(&mut self, ui: &mut Ui, route: &str, nav: &mut NavController<&'static str>) {
        match route {
            "MultiScaffold Test" => {
                miuix::Scaffold::new()
                    .top_bar(52., |ui| {
                        ui.add(SmallTitle::new("Outer scaffold"));
                    })
                    .show(ui, |ui| {
                        miuix::Scaffold::new()
                            .top_bar(52., |ui| {
                                ui.add(SmallTitle::new("Inner scaffold"));
                            })
                            .bottom_bar(56., |ui| {
                                ui.add(miuix::NavigationBar::new(
                                    &mut self.nested,
                                    &["Home", "Settings"],
                                ));
                            })
                            .show(ui, |ui| {
                                ui.centered_and_justified(|ui| ui.label("Miuix"));
                            });
                    });
            }
            "Overscroll + Load More Test" => {
                let count = self.count;
                let out = miuix::VerticalScrollBar::new()
                    .id_salt("load-more")
                    .show(ui, |ui| {
                        Card::new().show(ui, |ui| {
                            for i in 1..=count {
                                miuix::Preference::new(&format!("Item {i}")).show(ui, |_| {});
                            }
                        });
                    });
                if out.state.offset.y > 0.
                    && out.state.offset.y + out.inner_rect.height() >= out.content_size.y - 1.
                {
                    self.count += 10;
                    ui.ctx().request_repaint();
                }
            }
            "Nested Navigation Test" => {
                let p = Palette::of(ui);
                Frame::NONE.inner_margin(12).show(ui, |ui| {
                    ui.add(SmallTitle::new("Back semantics"));
                    Card::new().show(ui, |ui| {
                        miuix::Preference::new("One back stream, nested")
                            .summary("Back pops the inner stack first. At level 1 it returns to the previous page.")
                            .show(ui, |_| {});
                    });
                    ui.add_space(12.);
                    ui.add(SmallTitle::new("Inner stack"));
                    Card::new().show(ui, |ui| {
                        ui.set_height(420.0_f32.min(ui.available_height().max(180.0)));
                        self.inner_display.show(ui, &mut self.inner, p.surface_container, |ui, &depth, inner| {
                            let title = (1..=depth).map(|n| n.to_string()).collect::<Vec<_>>().join(" / ");
                            ui.add(SmallTitle::new(&format!("Level {title}")));
                            if ui.add(ArrowPreference::new("Push inner level").summary("System back pops it before this page")).clicked() {
                                inner.push(depth + 1);
                            }
                            if depth > 1 && ui.add(ArrowPreference::new("Pop inner level")).clicked() {
                                inner.pop();
                            }
                            if ui.add(ArrowPreference::new("Push an outer page on top").summary("Back then pops the outer page")).clicked() {
                                nav.push("Navigation test");
                                ui.ctx().request_repaint();
                            }
                        });
                    });
                });
            }
            _ => {
                miuix::VerticalScrollBar::new()
                    .id_salt("nav-test")
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing = Vec2::ZERO;
                        if let Some((steps, origin)) = navigation::continuous(ui) {
                            if steps == 0 {
                                nav.pop_until(|route| {
                                    !matches!(*route, "Navigation test" | "Expansion detail")
                                });
                            } else {
                                if self.expand_rows && steps == 1 {
                                    self.selected = Some(origin);
                                }
                                for _ in 0..steps {
                                    nav.push("Navigation test");
                                }
                            }
                            ui.ctx().request_repaint();
                        }
                        if let Some(origin) = expansion::section(ui, self.squircle) {
                            self.selected = Some(origin);
                            nav.push("Expansion detail");
                            ui.ctx().request_repaint();
                        }
                        navigation::details(ui);
                    });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, PointerButton, Pos2, pos2};

    fn escape() -> Event {
        Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }
    }

    fn draw_with_hit(
        ctx: &Context,
        routes: &mut Routes,
        time: f64,
        events: Vec<Event>,
    ) -> (bool, bool) {
        let mut root = false;
        let mut clicked = false;
        let _ = ctx.run(
            egui::RawInput {
                time: Some(time),
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420., 840.))),
                events,
                ..Default::default()
            },
            |ctx| {
                root = !routes.show(ctx, Palette::LIGHT);
                if root {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let hit = ui.interact(ui.max_rect(), Id::new("root-hit"), Sense::click());
                        clicked |= hit.clicked();
                        if hit.clicked() {
                            hit.request_focus();
                        }
                    });
                }
            },
        );
        (root, clicked)
    }

    fn draw(ctx: &Context, routes: &mut Routes, time: f64, events: Vec<Event>) -> bool {
        let (root, clicked) = draw_with_hit(ctx, routes, time, events);
        assert!(!clicked, "a press leaked through the moving page");
        root
    }

    fn click() -> Vec<Event> {
        [true, false]
            .map(|pressed| Event::PointerButton {
                pos: pos2(210.0, 300.0),
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            })
            .into()
    }

    #[test]
    fn home_gets_input_and_keeps_focus_while_the_leaving_page_is_visible() {
        let ctx = Context::default();
        let mut routes = Routes::default();
        assert!(draw(&ctx, &mut routes, 0.0, vec![]));
        routes.open("Navigation test").unwrap();
        draw(&ctx, &mut routes, 0.1, vec![]);
        assert!(draw(&ctx, &mut routes, 0.2, click()));
        assert!(!draw(&ctx, &mut routes, 0.7, vec![]));
        let id = routes.display.current_id().unwrap();
        draw(&ctx, &mut routes, 0.8, vec![escape()]);
        assert_eq!(routes.nav.current(), Some(&"Home"));
        assert!(draw(&ctx, &mut routes, 0.88, vec![]));
        assert!(routes.pages.contains_key(&id));
        // The center is still inside both pages. The leaving page must
        // remain visually in front while Home receives the press.
        let layer = routes.display.layers().last().unwrap();
        assert!(layer.removing && layer.translation < 0.5);
        assert_eq!(
            draw_with_hit(&ctx, &mut routes, 0.89, click()),
            (true, true)
        );
        assert!(draw(&ctx, &mut routes, 1.0, vec![]));
        assert_eq!(ctx.memory(|m| m.focused()), Some(Id::new("root-hit")));
        assert!(draw(&ctx, &mut routes, 1.4, vec![]));
        assert!(!routes.pages.contains_key(&id));
        assert!(
            ctx.layer_transform_to_global(LayerId::background())
                .is_none()
        );
    }

    #[test]
    fn revealed_inner_stack_can_handle_back_before_the_outer_pop_finishes() {
        let ctx = Context::default();
        let mut routes = Routes::default();
        routes.open("Nested Navigation Test").unwrap();
        draw(&ctx, &mut routes, 0.0, vec![]);
        let page = routes.display.current_id().unwrap();
        routes.pages.get_mut(&page).unwrap().inner.push(2);
        draw(&ctx, &mut routes, 0.1, vec![]);
        draw(&ctx, &mut routes, 0.7, vec![]);
        routes.open("Navigation test").unwrap();
        draw(&ctx, &mut routes, 0.8, vec![]);
        draw(&ctx, &mut routes, 1.4, vec![]);
        draw(&ctx, &mut routes, 1.5, vec![escape()]);
        assert_eq!(routes.display.current_id(), Some(page));
        draw(&ctx, &mut routes, 1.58, vec![escape()]);
        assert_eq!(routes.display.driver().phase(), NavPhase::Programmatic);
        assert_eq!(routes.display.current_id(), Some(page));
        assert_eq!(routes.pages[&page].inner.current(), Some(&1));
    }

    #[test]
    fn outer_page_temporarily_takes_back_ownership_from_inner_stack() {
        let ctx = Context::default();
        ctx.style_mut(|style| style.animation_time = 0.);
        let mut routes = Routes::default();
        routes.open("Nested Navigation Test").unwrap();
        draw(&ctx, &mut routes, 0.0, vec![]);
        let page = routes.display.current_id().unwrap();
        routes.pages.get_mut(&page).unwrap().inner.push(2);
        draw(&ctx, &mut routes, 0.1, vec![]);
        routes.open("Navigation test").unwrap();
        draw(&ctx, &mut routes, 0.2, vec![]);
        draw(&ctx, &mut routes, 0.3, vec![escape()]);
        assert_eq!(routes.display.current_id(), Some(page));
        assert_eq!(routes.pages[&page].inner.current(), Some(&2));
        draw(&ctx, &mut routes, 0.4, vec![escape()]);
        assert_eq!(routes.display.current_id(), Some(page));
        assert_eq!(routes.pages[&page].inner.current(), Some(&1));
        assert!(draw(&ctx, &mut routes, 0.5, vec![escape()]));
    }
    #[test]
    fn each_route_opens_and_returns_to_home() {
        let ctx = egui::Context::default();
        let mut r = Routes::default();
        assert!(r.open("invalid").is_err());
        for &name in GROUPS.iter().flat_map(|(_, links)| links.iter()) {
            r.open(name).unwrap();
            for index in 0..4 {
                let mut input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420., 840.))),
                    ..Default::default()
                };
                if index == 3 {
                    input.events.push(egui::Event::Key {
                        key: egui::Key::Escape,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    });
                }
                let _ = ctx.run(input, |ctx| {
                    r.show(ctx, Palette::LIGHT);
                });
            }
            assert_eq!(r.nav.current(), Some(&"Home"), "{name}");
        }
    }
}
