// Copyright 2025, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of SettingsPage.kt, ThemeSettingsPage.kt and AboutPage.kt.
// The original examples are distributed under Apache-2.0.

use egui::{
    Align2, Color32 as C, Context, CursorIcon, FontId, Frame, Margin, Mesh, Painter, Popup, Rect,
    RectAlign, Response, Sense, Shape, Stroke, Ui, Vec2, WidgetInfo, WidgetType, pos2, vec2,
};
use miuix::{
    Button, Card, ColorPalette, Dialog, Palette, Preference, Slider, SmallTitle, Switch, TextField,
    geometry::{fill_squircle, squircle_points, squircle_shape},
};

pub struct Settings {
    pub dark: bool,
    pub fps: bool,
    pub top: bool,
    pub nav: bool,
    pub badges: bool,
    pub floating: bool,
    pub glass: bool,
    pub toolbar: bool,
    pub fab: bool,
    pub glass_top: bool,
    pub glass_rail: bool,
    pub wide: bool,
    pub sub: usize,
    pub follow_system: bool,
    pub accent: Option<C>,
    pub blur: bool,
    pub page_scroll: bool,
    pub cross_axis: bool,
    initial_dark: bool,
    squircle: bool,
    seed: C,
    scale: f32,
    applied_scale: f32,
    scale_input: Option<String>,
    license: Option<bool>,
    swipe_back: bool,
    swipe_origin: Option<egui::Pos2>,
}

impl Settings {
    pub fn new(dark: bool) -> Self {
        Self {
            dark,
            fps: false,
            top: true,
            nav: true,
            badges: false,
            floating: true,
            glass: true,
            toolbar: false,
            fab: false,
            glass_top: true,
            glass_rail: true,
            wide: false,
            sub: 0,
            follow_system: true,
            accent: None,
            blur: true,
            page_scroll: true,
            cross_axis: true,
            initial_dark: dark,
            squircle: true,
            seed: SEEDS[0],
            scale: 100.,
            applied_scale: 100.,
            scale_input: None,
            license: None,
            swipe_back: false,
            swipe_origin: None,
        }
    }

    pub fn sync_system(&mut self, ctx: &Context) {
        if self.follow_system {
            self.dark = ctx
                .system_theme()
                .map_or(self.initial_dark, |t| t == egui::Theme::Dark);
        }
    }

    pub fn show(&mut self, ui: &mut Ui) -> Option<String> {
        let previous = self.sub;
        let message = ui
            .push_id(("settings", self.sub), |ui| {
                ui.spacing_mut().item_spacing.y = 0.;
                match self.sub {
                    1 => self.theme(ui),
                    2 => self.about(ui),
                    _ => {
                        self.main_page(ui);
                        None
                    }
                }
            })
            .inner;
        if self.sub != 0 && self.swipe_back && self.license.is_none() && self.scale_input.is_none()
        {
            ui.input(|i| {
                for event in &i.events {
                    if let egui::Event::PointerButton {
                        pos,
                        pressed,
                        button: egui::PointerButton::Primary,
                        ..
                    } = event
                    {
                        if *pressed {
                            self.swipe_origin = (pos.x <= 24.).then_some(*pos);
                        } else if let Some(a) = self.swipe_origin.take()
                            && pos.x - a.x > 64.
                            && (pos.y - a.y).abs() < 48.
                        {
                            self.sub = 0;
                        }
                    }
                }
            });
        }
        if previous != self.sub {
            self.license = None;
            self.scale_input = None;
            self.swipe_origin = None;
            ui.ctx().request_repaint();
        }
        message
    }

    fn main_page(&mut self, ui: &mut Ui) {
        group(ui, self.squircle, |ui| {
            toggle(ui, "Show FPS Monitor", &mut self.fps);
            if arrow(ui, "Theme Settings", "", None).clicked() {
                self.sub = 1;
            }
        });
        ui.add(SmallTitle::new("Layout"));
        group(ui, self.squircle, |ui| {
            toggle(ui, "Show TopAppBar", &mut self.top);
            if self.top {
                choice(
                    ui,
                    "TopAppBar Style",
                    ["Original", "Glass"],
                    &mut self.glass_top,
                );
            }
            toggle(ui, "Show NavigationBar", &mut self.nav);
            if self.nav {
                toggle(ui, "Show Navigation Badge", &mut self.badges);
                if self.wide {
                    choice(
                        ui,
                        "NavigationRail Style",
                        ["Original", "Glass"],
                        &mut self.glass_rail,
                    );
                } else {
                    toggle(ui, "Use FloatingNavigationBar", &mut self.floating);
                }
                if self.floating && !self.wide {
                    choice(
                        ui,
                        "FloatingNavigationBar Style",
                        ["Original", "Glass"],
                        &mut self.glass,
                    );
                }
            }
            toggle(ui, "Show FloatingToolbar", &mut self.toolbar);
            toggle(ui, "Show FloatingActionButton", &mut self.fab);
        });
        ui.add(SmallTitle::new("Other"));
        group(ui, self.squircle, |ui| {
            if arrow(ui, "About", "", Some("About this example App")).clicked() {
                self.sub = 2;
            }
        });
    }

    fn theme(&mut self, ui: &mut Ui) -> Option<String> {
        let mut message = None;
        let width = ((ui.available_width() - 28.) * 0.5).max(1.);
        let height = width.min(224.);
        // The top bar reserves an extra subtitle line on the root Settings page.
        ui.add_space(-14.5);
        let (area, _) =
            ui.allocate_exact_size(vec2(ui.available_width(), height + 43.), Sense::hover());
        for (idx, name) in ["Light Mode", "Dark Mode"].iter().enumerate() {
            let dark = idx == 1;
            let rect = Rect::from_min_size(
                area.min + vec2(12. + (width + 4.) * idx as f32, 0.),
                vec2(width, height),
            );
            let mut target = rect;
            target.max.y += 32.;
            let response = ui
                .interact(target, ui.auto_id_with(name), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            response.widget_info(|| {
                WidgetInfo::selected(
                    WidgetType::RadioButton,
                    response.enabled(),
                    self.dark == dark,
                    *name,
                )
            });
            if response.clicked() {
                self.dark = dark;
                self.follow_system = false;
                ui.ctx().request_repaint();
            }
            self.preview(
                ui,
                rect,
                dark,
                name,
                response.has_focus() || response.hovered(),
            );
        }
        group(ui, self.squircle, |ui| {
            if toggle(ui, "Follow System", &mut self.follow_system) {
                self.sync_system(ui.ctx());
            }
        });
        ui.add(SmallTitle::new("Dynamic Color"));
        group(ui, self.squircle, |ui| {
            let mut enabled = self.accent.is_some();
            toggle(ui, "Dynamic Accent Color", &mut enabled);
            if enabled {
                Frame::NONE
                    .inner_margin(Margin {
                        left: 16,
                        right: 16,
                        top: 0,
                        bottom: 16,
                    })
                    .show(ui, |ui| {
                        ui.add(ColorPalette::new(&mut self.seed, &SEEDS));
                    });
            }
            self.accent = enabled.then_some(self.seed);
        });
        ui.add(SmallTitle::new("Appearance & Interaction"));
        group(ui, self.squircle, |ui| {
            toggle(ui, "Enable Squircle Shapes", &mut self.squircle);
            toggle(ui, "Enable Blur Effect", &mut self.blur);
            // The desktop host does not expose a vibration actuator.
            ui.add_enabled_ui(false, |ui| {
                let mut haptics = false;
                toggle(ui, "Enable Scroll End Haptic", &mut haptics);
            })
            .response
            .on_disabled_hover_text("Haptic feedback is unavailable on desktop");
            toggle(ui, "Enable Page User Scroll", &mut self.page_scroll);
            if self.page_scroll {
                choice(
                    ui,
                    "Pager Gesture Mode",
                    ["Default", "Cross-Axis"],
                    &mut self.cross_axis,
                );
            }
            if arrow(ui, "Global Scale", &format!("{:.0}%", self.scale), None).clicked() {
                self.scale_input = Some(format!("{:.0}", self.scale));
            }
            Frame::NONE
                .inner_margin(Margin {
                    left: 16,
                    right: 16,
                    top: 0,
                    bottom: 16,
                })
                .show(ui, |ui| {
                    let slider = ui.add(Slider::new(&mut self.scale, 80.0..=110.0).steps(29));
                    if !slider.dragged() && self.scale != self.applied_scale {
                        let ctx = ui.ctx();
                        ctx.set_zoom_factor(ctx.zoom_factor() * self.scale / self.applied_scale);
                        self.applied_scale = self.scale;
                        message = Some(format!("Global scale {:.0}%", self.scale));
                    }
                });
        });
        ui.add(SmallTitle::new("Navigation"));
        group(ui, self.squircle, |ui| {
            toggle(ui, "Enable Swipe Back", &mut self.swipe_back);
        });
        if let Some(input) = &mut self.scale_input {
            let dialog = Dialog::new("Global Scale").show(ui.ctx(), |ui| {
                ui.label("Choose a scale between 80% and 110%.");
                ui.add_space(8.);
                let edit = ui.add(TextField::new(input).hint("100"));
                input.retain(|c| c.is_ascii_digit());
                input.truncate(3);
                let value = input.parse::<u8>().ok().filter(|v| (80..=110).contains(v));
                let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                ui.add_space(12.);
                let width = (ui.available_width() - ui.spacing().item_spacing.x) * 0.5;
                ui.horizontal(|ui| {
                    if ui.add(Button::new("Cancel").width(width)).clicked() {
                        return true;
                    }
                    if (ui
                        .add_enabled(
                            value.is_some(),
                            Button::new("Confirm").primary().width(width),
                        )
                        .clicked()
                        || enter)
                        && let Some(v) = value
                    {
                        self.scale = f32::from(v);
                        return true;
                    }
                    false
                })
                .inner
            });
            if dialog.inner || dialog.should_close() {
                self.scale_input = None;
                ui.ctx().request_repaint();
            }
        }
        message
    }

    fn preview(&self, ui: &Ui, rect: Rect, dark: bool, name: &str, highlight: bool) {
        let p = Palette::of(ui);
        let selected = self.dark == dark;
        let painter = ui.painter();
        let corners = |radius| if self.squircle { radius } else { 0. };
        if selected || highlight {
            painter.add(Shape::closed_line(
                squircle_points(rect.shrink(1.5), corners(24.5)),
                Stroke::new(3_f32, if selected { p.primary } else { p.outline }),
            ));
        }
        let area = rect.shrink(6.);
        let (top, bottom) = if let Some(accent) = self.accent {
            let base = if dark { C::BLACK } else { C::WHITE };
            (
                accent.lerp_to_gamma(base, 0.62),
                accent.lerp_to_gamma(base, 0.85),
            )
        } else {
            (rgb(0x406eff), rgb(0x55b9fa))
        };
        gradient(painter, area, corners(20.), top, bottom);
        let panel = if dark {
            C::from_black_alpha(51)
        } else {
            C::from_white_alpha(51)
        };
        let line = if dark {
            C::from_white_alpha(89)
        } else {
            C::from_rgba_unmultiplied(40, 90, 188, 153)
        };
        let unit = area.size() / 680.;
        let draw = |x, y, w, h, r, c| {
            let bounds = Rect::from_min_size(area.min + vec2(x, y) * unit, vec2(w, h) * unit);
            fill_squircle(painter, bounds, corners(r * unit.min_elem()), c);
        };
        for y in [148., 356.] {
            draw(48., y, 584., 176., 44., panel);
            draw(112., y + 52., 460., 24., 12., line);
            draw(112., y + 100., 312., 24., 12., line);
        }
        painter.text(
            rect.center_bottom() + vec2(0., 16.5),
            Align2::CENTER_CENTER,
            name,
            FontId::proportional(14.),
            if selected {
                p.primary
            } else {
                p.on_surface.gamma_multiply(0.8)
            },
        );
    }

    fn about(&mut self, ui: &mut Ui) -> Option<String> {
        let p = Palette::of(ui);
        let mut message = None;
        about_background(ui, p.dark);
        let (header, _) = ui.allocate_exact_size(vec2(ui.available_width(), 485.5), Sense::hover());
        let origin = header.center_top();
        let painter = ui.painter();
        let logo = Rect::from_center_size(origin + vec2(0., 239.), Vec2::splat(88.));
        fill_squircle(painter, logo, 24., C::WHITE);
        brand(painter, logo.center());
        let ink = if p.dark { rgb(0x527ce3) } else { rgb(0x8752a1) };
        let title = origin + vec2(0., 316.);
        let size = 35.0_f32.min(header.width() / 8.);
        for x in [0., 1. / painter.pixels_per_point()] {
            painter.text(
                title + vec2(x, 0.),
                Align2::CENTER_CENTER,
                "Miuix for Rust",
                FontId::proportional(size),
                ink,
            );
        }
        painter.text(
            origin + vec2(0., 350.),
            Align2::CENTER_CENTER,
            concat!("v", env!("CARGO_PKG_VERSION")),
            FontId::proportional(14.),
            p.on_surface.gamma_multiply(0.58),
        );
        let tint = if p.dark {
            C::from_white_alpha(18)
        } else {
            C::from_white_alpha(145)
        };
        panel(ui, tint, 20., |ui| {
            for (title, site, url) in [
                (
                    "View Source",
                    "GitHub",
                    "https://github.com/L1angYun/miuix-rs",
                ),
                ("Join Group", "Telegram", "https://t.me/YuKongA13579"),
            ] {
                if arrow(ui, title, site, None)
                    .on_hover_text(format!("Copy {url}"))
                    .clicked()
                {
                    ui.ctx().copy_text(url.to_owned());
                    message = Some(format!("Copied {site} link"));
                }
            }
        });
        panel(ui, tint, 20., |ui| {
            if arrow(ui, "License", "GPL-3.0-only", None).clicked() {
                self.license = Some(false);
            }
            if arrow(ui, "Third Party Licenses", "", None).clicked() {
                self.license = Some(true);
            }
        });
        if let Some(upstream) = self.license {
            let (title, license) = if upstream {
                (
                    "Miuix · Apache-2.0",
                    concat!(
                        include_str!("../../NOTICE"),
                        "\n",
                        include_str!("../../licenses/Apache-2.0.txt")
                    ),
                )
            } else {
                ("GNU GPL v3.0", include_str!("../../LICENSE"))
            };
            let dialog = Dialog::new(title).show(ui.ctx(), |ui| {
                if ui
                    .add(Button::new("Close").width(ui.available_width()))
                    .clicked()
                {
                    self.license = None;
                }
                ui.add_space(12.);
                ui.label(license);
            });
            if dialog.should_close() {
                self.license = None;
            }
        }
        message
    }
}

const SEEDS: [C; 8] = [
    rgb(0x685fee),
    rgb(0x3482ff),
    rgb(0x10a3b3),
    rgb(0x1fb16f),
    rgb(0xe69818),
    rgb(0xef6736),
    rgb(0xea4a82),
    rgb(0xaa57de),
];

const fn rgb(c: u32) -> C {
    C::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

fn group(ui: &mut Ui, rounded: bool, rows: impl FnOnce(&mut Ui)) {
    if rounded {
        Frame::NONE
            .inner_margin(Margin::symmetric(12, 0))
            .show(ui, |ui| {
                Card::new().show(ui, rows);
            });
        ui.add_space(12.);
    } else {
        panel(ui, Palette::of(ui).surface_container, 0., rows);
    }
}

fn panel(ui: &mut Ui, color: C, radius: f32, rows: impl FnOnce(&mut Ui)) {
    Frame::NONE
        .inner_margin(Margin::symmetric(12, 0))
        .show(ui, |ui| {
            let bg = ui.painter().add(Shape::Noop);
            let rect = ui.scope(rows).response.rect;
            ui.painter().set(bg, squircle_shape(rect, radius, color));
        });
    ui.add_space(12.);
}

fn toggle(ui: &mut Ui, title: &str, state: &mut bool) -> bool {
    let old = *state;
    ui.add_space(2.25);
    let item = Preference::new(title)
        .clickable()
        .show(ui, |ui| ui.add(Switch::new(state)));
    if item.response.clicked() && !item.inner.changed() {
        *state = !*state;
    }
    ui.add_space(2.25);
    if old != *state {
        ui.ctx().request_repaint();
    }
    old != *state
}

fn arrow(ui: &mut Ui, title: &str, value: &str, summary: Option<&str>) -> Response {
    let mut pref = Preference::new(title).clickable();
    if let Some(text) = summary {
        pref = pref.summary(text);
    }
    pref.show(ui, |ui| trailing(ui, value, false)).response
}

fn trailing(ui: &mut Ui, value: &str, dropdown: bool) {
    let color = if ui.visuals().dark_mode {
        C::from_white_alpha(102)
    } else {
        C::from_black_alpha(102)
    };
    let text = ui
        .painter()
        .layout_no_wrap(value.to_owned(), FontId::proportional(14.), color);
    let (r, _) = ui.allocate_exact_size(
        vec2(
            text.size().x + if value.is_empty() { 10. } else { 18. },
            20.,
        ),
        Sense::hover(),
    );
    ui.painter()
        .galley(r.left_center() - vec2(0., text.size().y * 0.5), text, color);
    let stroke = Stroke::new(1.45_f32, color);
    let center = r.right_center() - vec2(5., 0.);
    if dropdown {
        for dir in [-1., 1.] {
            ui.painter().add(Shape::line(
                vec![
                    center + vec2(-4., 3.5 * dir),
                    center + vec2(0., 7.5 * dir),
                    center + vec2(4., 3.5 * dir),
                ],
                stroke,
            ));
        }
    } else {
        ui.painter().add(Shape::line(
            vec![
                center + vec2(-3., -6.5),
                center + vec2(3.5, 0.),
                center + vec2(-3., 6.5),
            ],
            stroke,
        ));
    }
}

fn choice(ui: &mut Ui, title: &str, labels: [&str; 2], selected: &mut bool) {
    let p = Palette::of(ui);
    let row = Preference::new(title)
        .clickable()
        .show(ui, |ui| trailing(ui, labels[usize::from(*selected)], true))
        .response;
    let frame = Frame::popup(ui.style())
        .corner_radius(16)
        .fill(p.surface)
        .inner_margin(6);
    Popup::menu(&row)
        .align(RectAlign::BOTTOM_END)
        .width(172.)
        .frame(frame)
        .show(|ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            for (idx, name) in labels.into_iter().enumerate() {
                let current = idx == usize::from(*selected);
                let (rect, r) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 44.), Sense::click());
                if current || r.hovered() || r.has_focus() {
                    fill_squircle(
                        ui.painter(),
                        rect,
                        12.,
                        if current {
                            p.primary.gamma_multiply(0.13)
                        } else {
                            p.secondary_variant
                        },
                    );
                }
                ui.painter().text(
                    rect.left_center() + vec2(14., 0.),
                    Align2::LEFT_CENTER,
                    name,
                    FontId::proportional(16.),
                    if current { p.primary } else { p.on_surface },
                );
                if r.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    *selected = idx == 1;
                    ui.close();
                }
            }
        });
}

fn gradient(painter: &Painter, rect: Rect, radius: f32, top: C, bottom: C) {
    let mut mesh = Mesh::default();
    mesh.colored_vertex(rect.center(), top.lerp_to_gamma(bottom, 0.5));
    let points = squircle_points(rect, radius);
    let count = points.len() as u32;
    for point in points {
        let t = (point.y - rect.top()) / rect.height();
        mesh.colored_vertex(point, top.lerp_to_gamma(bottom, t));
    }
    for i in 0..count {
        mesh.add_triangle(0, i + 1, (i + 1) % count + 1);
    }
    painter.add(mesh);
}

// The sample's launcher mark consists of three nested, rounded hexagons.
fn brand(painter: &Painter, center: egui::Pos2) {
    for (radius, color) in [
        (27., rgb(0x2e6ee0)),
        (16.5, rgb(0x2d5098)),
        (11., rgb(0xe9f3ff)),
    ] {
        let vertex = |i: f32| {
            center
                + Vec2::angled(i * std::f32::consts::FRAC_PI_3 - std::f32::consts::FRAC_PI_2)
                    * radius
        };
        let mut points = Vec::new();
        for i in 0..6 {
            let corner = vertex(i as f32);
            let start = corner.lerp(vertex(i as f32 - 1.), 0.16);
            let end = corner.lerp(vertex(i as f32 + 1.), 0.16);
            for j in 0..=6 {
                let t = j as f32 / 6.;
                points.push(start.lerp(corner, t).lerp(corner.lerp(end, t), t));
            }
        }
        painter.add(Shape::convex_polygon(points, color, Stroke::NONE));
    }
}

fn about_background(ui: &Ui, dark: bool) {
    let screen = ui.ctx().screen_rect();
    let stops = if dark {
        [
            [0x08122c, 0x0a226a, 0x1c2156],
            [0x071431, 0x041a61, 0x1b1f56],
            [0x010817, 0x041542, 0x101950],
        ]
    } else {
        [
            [0xdde5ff, 0xf3ebff, 0xfff5f9],
            [0xf9d9f1, 0xf4dff6, 0xdce5ff],
            [0xffdae8, 0xedd7ee, 0xb9d8ff],
        ]
    };
    let mut mesh = Mesh::default();
    for i in 0..=20 {
        for j in 0..=20 {
            let u = j as f32 / 20.;
            let v = i as f32 / 20.;
            let x = (j >= 10) as usize;
            let y = (i >= 10) as usize;
            let row =
                |k: usize| rgb(stops[k][x]).lerp_to_gamma(rgb(stops[k][x + 1]), 2. * u - x as f32);
            let color = row(y).lerp_to_gamma(row(y + 1), 2. * v - y as f32);
            mesh.colored_vertex(
                pos2(
                    screen.left() + u * screen.width(),
                    screen.top() + v * screen.height(),
                ),
                color,
            );
            if i > 0 && j > 0 {
                let n = (21 * i + j) as u32;
                mesh.add_triangle(n - 22, n - 1, n);
                mesh.add_triangle(n - 22, n, n - 21);
            }
        }
    }
    ui.ctx().layer_painter(ui.layer_id()).add(mesh);
}
