// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of ComponentDemo.kt and the component destinations.
use crate::examples::Examples;
use egui::{Align2, Context, FontId, Frame, Pos2, Rect, Sense, Ui, Vec2, vec2};
use miuix::{ArrowPreference, Button, Card, NavController, Palette, SmallTitle, Snackbar, Symbol};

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
    examples: Examples,
    message: Option<Snackbar>,
    started: f64,
    origin: Option<Pos2>,
    drag: f32,
    effect: f32,
    effects: crate::effects::Effects,
    enabled: bool,
    count: usize,
    nested: usize,
}
impl Default for Routes {
    fn default() -> Self {
        Self {
            nav: NavController::new("Home"),
            examples: Examples::default(),
            message: None,
            started: 0.,
            origin: None,
            drag: 0.,
            effect: 1.,
            effects: Default::default(),
            enabled: true,
            count: 20,
            nested: 0,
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
                    if ui.add(ArrowPreference::new(name)).clicked() {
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
        self.started = -1.;
        Ok(())
    }

    fn push(&mut self, ctx: &Context, route: &'static str) {
        self.started = ctx.input(|i| i.time);
        self.nav.push(route);
        ctx.request_repaint();
    }

    pub fn show(&mut self, ctx: &Context, p: Palette) -> bool {
        let Some(&route) = self.nav.current().filter(|&&page| page != "Home") else {
            return false;
        };
        let mut back = ctx.input(|i| i.key_pressed(egui::Key::Escape))
            && ctx.memory(|m| m.top_modal_layer().is_none());
        let screen = ctx.screen_rect();
        let elapsed = ctx.input(|i| i.time) - self.started;
        let fraction = (elapsed as f32 / miuix::nav::NAV_DURATION.as_secs_f32()).clamp(0., 1.);
        let offset = if fraction < 1. && ctx.style().animation_time > 0. {
            ctx.request_repaint();
            (1. - miuix::nav::nav_settle(fraction)) * screen.width()
        } else {
            0.
        };
        ctx.input(|i| {
            for e in &i.events {
                match e {
                    egui::Event::PointerButton {
                        pos,
                        pressed: true,
                        button: egui::PointerButton::Primary,
                        ..
                    } if pos.x < 24. => self.origin = Some(*pos),
                    egui::Event::PointerMoved(pos) => {
                        if let Some(start) = self.origin {
                            let d = *pos - start;
                            if d.y.abs() > d.x.abs().max(16.) {
                                self.origin = None;
                                self.drag = 0.;
                            } else {
                                self.drag = d.x.max(0.);
                            }
                        }
                    }
                    egui::Event::PointerButton { pressed: false, .. } => {
                        back |= self.drag > screen.width() * 0.25;
                        self.origin = None;
                        self.drag = 0.;
                    }
                    egui::Event::PointerGone => {
                        self.origin = None;
                        self.drag = 0.;
                    }
                    _ => {}
                }
            }
        });
        egui::CentralPanel::default()
            .frame(Frame::NONE.fill(p.page_surface))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                let (header, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 60.), Sense::hover());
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
                back |= hit
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked();
                ui.painter().text(
                    header.left_center() + vec2(63., 0.),
                    Align2::LEFT_CENTER,
                    route,
                    FontId::proportional(19.),
                    p.on_background,
                );
                ui.push_id(route, |ui| {
                    if route.ends_with("Blur") || route == "Glass Component" {
                        self.material(ui, route);
                    } else if GROUPS.last().unwrap().1.contains(&route) {
                        self.other(ui, route);
                    } else if let Some(text) = self.examples.show(ui, route) {
                        self.message = Some(Snackbar::new(text));
                    }
                });
                let shift = offset + self.drag;
                if shift > 0. {
                    ctx.transform_layer_shapes(
                        ui.layer_id(),
                        egui::emath::TSTransform::from_translation(vec2(shift, 0.)),
                    );
                }
            });
        if let Some(msg) = &mut self.message
            && msg.show(ctx).finished
        {
            self.message = None;
        }
        if back {
            self.nav.pop();
            self.origin = None;
            self.drag = 0.;
            ctx.request_repaint();
        }
        true
    }

    fn material(&mut self, ui: &mut Ui, route: &str) {
        use miuix::{GlassCard, GlassFloatingActionButton, GlassIconButton, SwitchPreference};
        let glass = egui::TextureId::User(u64::MAX - 1);
        miuix::VerticalScrollBar::new()
            .id_salt(route)
            .show(ui, |ui| {
                Frame::NONE
                    .inner_margin(egui::Margin::symmetric(12, 0))
                    .show(ui, |ui| {
                        if route != "Glass Component" {
                            self.effects.show(ui, route);
                            return;
                        }
                        let (field, _) = ui
                            .allocate_exact_size(vec2(ui.available_width(), 280.), Sense::hover());
                        self.effects.background(ui, field);
                        let panel = field.shrink(22.);
                        {
                            let mut layer = ui.new_child(egui::UiBuilder::new().max_rect(panel));
                            layer.spacing_mut().item_spacing = Vec2::splat(12.);
                            let card = GlassCard::new().padding(18).clickable(true);
                            let card = if self.enabled {
                                card.backdrop_texture(glass)
                            } else {
                                card
                            };
                            if card
                                .show(&mut layer, |ui| {
                                    ui.set_min_width(ui.available_width());
                                    ui.label(egui::RichText::new("Glass Card").size(21.));
                                    ui.label("Miuix");
                                })
                                .response
                                .clicked()
                            {
                                self.message = Some(Snackbar::new("Glass Card"));
                            }
                            layer.horizontal(|ui| {
                                for sym in [Symbol::Edit, Symbol::Share, Symbol::More] {
                                    let b = GlassIconButton::new(sym, sym.name())
                                        .surface_alpha(self.effect);
                                    let b = if self.enabled {
                                        b.backdrop_texture(glass)
                                    } else {
                                        b
                                    };
                                    if ui.add(b).clicked() {
                                        self.message = Some(Snackbar::new(sym.name()));
                                    }
                                }
                            });
                            let b = GlassFloatingActionButton::new(Symbol::Add, "Add")
                                .surface_alpha(self.effect);
                            let b = if self.enabled {
                                b.backdrop_texture(glass)
                            } else {
                                b
                            };
                            if layer.add(b).clicked() {
                                self.message = Some(Snackbar::new("Add"));
                            }
                        }
                        ui.add_space(12.);
                        ui.add(SmallTitle::new("Material").inset(16.));
                        Card::new().show(ui, |ui| {
                            ui.add(SwitchPreference::new("Enable Blur", &mut self.enabled));
                            ui.add(miuix::SliderPreference::new(
                                "Alpha",
                                &mut self.effect,
                                0.0..=1.0,
                            ));
                        });
                    });
            });
    }
    fn other(&mut self, ui: &mut Ui, route: &str) {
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
            _ => {
                Frame::NONE.inner_margin(16).show(ui, |ui| {
                    ui.label(
                        egui::RichText::new(format!("Page {}", self.nav.back_stack.len() - 1))
                            .size(22.),
                    );
                    ui.add_space(16.);
                    if ui
                        .add(
                            Button::new("Next page")
                                .primary()
                                .width(ui.available_width()),
                        )
                        .clicked()
                    {
                        self.push(
                            ui.ctx(),
                            if route == "Nested Navigation Test" {
                                "Navigation test"
                            } else {
                                "Nested Navigation Test"
                            },
                        );
                    }
                    ui.add_space(12.);
                    if ui
                        .add(Button::new("Back to Home").width(ui.available_width()))
                        .clicked()
                    {
                        self.nav.pop_until(|s| *s == "Home");
                        ui.ctx().request_repaint();
                    }
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
