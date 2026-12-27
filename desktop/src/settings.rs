// Copyright 2025, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of SettingsPage.kt, ThemeSettingsPage.kt and AboutPage.kt.
// The original examples are distributed under Apache-2.0.

use egui::{
    Color32 as C, Context, CursorIcon, FontId, Frame, Margin, Mesh, Painter, Rect, Response, Sense,
    Shape, Stroke, Ui, WidgetInfo, WidgetType, vec2,
};
use miuix::{
    Card, ColorSchemeMode, GlassCard, GlassDropdownPreference, PALETTE_STYLES, Palette, Preference,
    Slider, SmallTitle, Switch, SwitchPreference, ThemeColorSpec, ThemeController,
    geometry::{fill_squircle, squircle_points, squircle_shape},
    typography::TextStyle,
};

mod about;
mod brand;
mod floating;
mod licenses;
mod scale;
#[cfg(test)]
mod tests;
const REPOSITORY: &str = "https://github.com/L1angYun/miuix-rs";

pub struct Settings {
    pub dark: bool,
    pub fps: bool,
    pub top: bool,
    pub nav: bool,
    pub badges: bool,
    pub nav_mode: usize,
    pub floating_position: usize,
    pub floating: bool,
    pub glass: bool,
    pub floating_actions: floating::FloatingActions,
    pub glass_top: bool,
    pub glass_rail: bool,
    pub wide: bool,
    pub sub: usize,
    pub follow_system: bool,
    monet: bool,
    style: usize,
    spec: usize,
    pub blur: bool,
    pub page_scroll: bool,
    pub cross_axis: bool,
    initial_dark: bool,
    pub squircle: bool,
    seed: usize,
    scale: f32,
    applied_scale: f32,
    scale_input: Option<scale::ScaleDialog>,
    scroll_end_haptic: bool,
    license: bool,
    pub transition_style: usize,
    pub corner_clip: bool,
    pub dim: bool,
    pub block_input: bool,
    pub swipe_back: bool,
    swipe_origin: Option<egui::Pos2>,
    about_state: about::About,
    about_inset: f32,
}

impl Settings {
    pub fn new(dark: bool) -> Self {
        Self {
            dark,
            fps: false,
            top: true,
            nav: true,
            nav_mode: 0,
            floating_position: 0,
            badges: false,
            floating: true,
            glass: true,
            floating_actions: floating::FloatingActions::default(),
            glass_top: true,
            glass_rail: true,
            wide: false,
            sub: 0,
            follow_system: true,
            monet: false,
            style: 0,
            spec: 0,
            blur: true,
            page_scroll: true,
            cross_axis: true,
            initial_dark: dark,
            squircle: true,
            seed: 0,
            scale: 100.,
            applied_scale: 100.,
            scale_input: None,
            scroll_end_haptic: true,
            license: false,
            transition_style: 0,
            corner_clip: true,
            dim: true,
            block_input: false,
            swipe_back: false,
            swipe_origin: None,
            about_state: about::About::default(),
            about_inset: 0.,
        }
    }

    pub fn controller(&self, dark: bool) -> ThemeController {
        use ColorSchemeMode::*;
        ThemeController {
            mode: match (self.monet, dark) {
                (true, true) => MonetDark,
                (true, false) => MonetLight,
                (false, true) => Dark,
                (false, false) => Light,
            },
            key_color: self.seed.checked_sub(1).and_then(|i| SEEDS.get(i).copied()),
            palette_style: PALETTE_STYLES[self.style],
            color_spec: if self.spec == 1 {
                ThemeColorSpec::Spec2025
            } else {
                ThemeColorSpec::Spec2021
            },
            ..Default::default()
        }
    }

    pub fn sync_system(&mut self, ctx: &Context) {
        if self.follow_system {
            self.dark = ctx
                .system_theme()
                .map_or(self.initial_dark, |t| t == egui::Theme::Dark);
        }
    }

    pub fn back(&mut self) {
        if self.sub == 2 && (self.about_state.sheet || self.license) {
            self.about_state.sheet = false;
            self.license = false;
            return;
        }
        self.sub = if self.sub == 3 { 2 } else { 0 };
        self.license = false;
        self.scale_input = None;
        self.swipe_origin = None;
    }

    pub fn show(&mut self, ui: &mut Ui) -> Option<String> {
        if self.sub < 2 {
            self.about_state = about::About::default();
        } else if self.sub == 3 {
            self.about_state.pause();
        }
        let previous = self.sub;
        let message = ui
            .push_id(("settings", self.sub), |ui| {
                ui.spacing_mut().item_spacing.y = 0.;
                match self.sub {
                    1 => self.theme(ui),
                    2 => self.about(ui),
                    3 => licenses::show(ui),
                    _ => {
                        self.main_page(ui);
                        None
                    }
                }
            })
            .inner;
        if self.sub != 0
            && self.swipe_back
            && !self.license
            && !self.about_state.sheet
            && self.scale_input.is_none()
            && ui.memory(|m| m.top_modal_layer().is_none())
            && !egui::Popup::is_any_open(ui.ctx())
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
                            self.back();
                        }
                    }
                }
            });
        }
        if previous != self.sub {
            self.license = false;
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
            toggle(
                ui,
                if self.wide {
                    "Show NavigationRail"
                } else {
                    "Show NavigationBar"
                },
                &mut self.nav,
            );
            if self.nav {
                if self.wide {
                    choice(
                        ui,
                        "Sidebar Style",
                        ["Original", "Glass"],
                        &mut self.glass_rail,
                    );
                }
                toggle(ui, "Show Navigation Badge", &mut self.badges);
                if !self.wide {
                    if !self.floating {
                        dropdown(
                            ui,
                            "NavigationBar Mode",
                            &mut self.nav_mode,
                            &["IconAndText", "IconOnly", "IconWithSelectedLabel"],
                        );
                    }
                    toggle(ui, "Use FloatingNavigationBar", &mut self.floating);
                    if self.floating {
                        choice(
                            ui,
                            "FloatingNavigationBar Style",
                            ["Original", "Glass"],
                            &mut self.glass,
                        );
                        if !self.glass {
                            dropdown(
                                ui,
                                "FloatingNavigationBar Position",
                                &mut self.floating_position,
                                &["Center", "Start", "End"],
                            );
                        }
                    }
                }
            }
            self.floating_actions.options(ui);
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
        let height = if self.wide {
            (width - 12.) * 0.5 + 12.
        } else {
            width
        };
        // The top bar reserves an extra subtitle line on the root Settings page.
        ui.add_space(-14.8);
        let (area, _) =
            ui.allocate_exact_size(vec2(ui.available_width(), height + 43.), Sense::hover());
        // Resolve both hits before drawing either preview. A click on the
        // second card must not leave two selected outlines in the same frame.
        let previews = [(0, "Light Mode"), (1, "Dark Mode")].map(|(idx, name)| {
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

            if response.clicked() {
                self.dark = dark;
                self.follow_system = false;
                ui.ctx().request_repaint();
            }
            (rect, name, dark, response)
        });
        for (rect, name, dark, response) in previews {
            response.widget_info(|| {
                WidgetInfo::selected(
                    WidgetType::RadioButton,
                    response.enabled(),
                    self.dark == dark,
                    name,
                )
            });
            self.preview(ui, rect, dark, name);
            if response.has_focus() && !response.hovered() {
                ui.painter().rect_stroke(
                    rect.expand(2.),
                    26.,
                    (1., Palette::of(ui).primary),
                    egui::StrokeKind::Outside,
                );
            }
        }
        group(ui, self.squircle, |ui| {
            if toggle(ui, "Follow System", &mut self.follow_system) {
                self.sync_system(ui.ctx());
            }
        });
        ui.add(SmallTitle::new("Dynamic Color"));
        group(ui, self.squircle, |ui| {
            toggle(ui, "Monet Dynamic Color", &mut self.monet);
            if self.monet {
                dropdown(
                    ui,
                    "Key Color",
                    &mut self.seed,
                    &[
                        "Default", "Blue", "Green", "Purple", "Yellow", "Orange", "Pink", "Teal",
                    ],
                );
                if self.seed > 0 {
                    dropdown(
                        ui,
                        "Palette Style",
                        &mut self.style,
                        &[
                            "TonalSpot",
                            "Neutral",
                            "Vibrant",
                            "Expressive",
                            "Rainbow",
                            "FruitSalad",
                            "Monochrome",
                            "Fidelity",
                            "Content",
                            "Cmf",
                        ],
                    );
                    let year = ThemeColorSpec::Spec2025.effective_year(PALETTE_STYLES[self.style]);
                    if year == 2025 {
                        dropdown(ui, "Color Spec", &mut self.spec, &["Spec2021", "Spec2025"]);
                    } else {
                        let label = if year == 2026 { "Spec2026" } else { "Spec2021" };
                        ui.add_enabled_ui(false, |ui| dropdown(ui, "Color Spec", &mut 0, &[label]));
                    }
                }
            }
        });
        ui.add(SmallTitle::new("Appearance & Interaction"));
        group(ui, self.squircle, |ui| {
            toggle(ui, "Enable Squircle Shapes", &mut self.squircle);
            toggle(ui, "Enable Blur Effect", &mut self.blur);
            // Keep the preference even when the current host has no actuator.
            let row = ui.scope(|ui| {
                toggle(ui, "Enable Scroll End Haptic", &mut self.scroll_end_haptic);
            });
            row.response
                .on_hover_text("This desktop host has no vibration actuator");
            toggle(ui, "Enable Page User Scroll", &mut self.page_scroll);
            if self.page_scroll {
                choice(
                    ui,
                    "Pager Gesture Mode",
                    ["Default", "Cross-Axis"],
                    &mut self.cross_axis,
                );
            }
            if arrow(
                ui,
                "Global Scale",
                &format!("{:.0}%", self.scale.round()),
                None,
            )
            .clicked()
            {
                self.scale_input = Some(scale::ScaleDialog::new(self.scale));
            }
            Frame::NONE
                .inner_margin(Margin {
                    left: 16,
                    right: 16,
                    top: 0,
                    bottom: 16,
                })
                .show(ui, |ui| {
                    let slider = ui.add(
                        Slider::new(&mut self.scale, 80.0..=110.0)
                            .key_points(scale::POINTS)
                            .show_key_points(true)
                            .magnet_threshold(0.01),
                    );
                    if !slider.dragged() && !slider.is_pointer_button_down_on() {
                        self.scale = self.scale.round().clamp(80., 110.);
                    }
                    if !slider.dragged()
                        && !slider.is_pointer_button_down_on()
                        && self.scale != self.applied_scale
                    {
                        let ctx = ui.ctx();
                        ctx.set_zoom_factor(ctx.zoom_factor() * self.scale / self.applied_scale);
                        self.applied_scale = self.scale;
                        message = Some(format!("Global scale {:.0}%", self.scale));
                    }
                });
        });
        ui.add(SmallTitle::new("Navigation"));
        group(ui, self.squircle, |ui| {
            ui.add(
                GlassDropdownPreference::new(
                    "Transition Style",
                    &mut self.transition_style,
                    &["Miuix", "AOSP", "Expansion"],
                )
                .backdrop_texture(crate::gpu::OVERLAY_GLASS),
            );
            ui.add(
                SwitchPreference::new("Enable Corner Clip", &mut self.corner_clip)
                    .summary("Clip the top scene with rounded corners during transitions"),
            );
            ui.add(
                SwitchPreference::new("Enable Dim", &mut self.dim)
                    .summary("Dim the scene behind during transitions"),
            );
            ui.add(
                SwitchPreference::new("Block Input During Transition", &mut self.block_input)
                    .summary("Block touch input on the non-target scene"),
            );
            ui.add(
                SwitchPreference::new("Enable Swipe Back", &mut self.swipe_back)
                    .summary("Swipe a pushed page to pop it; direction follows layout"),
            );
        });
        if let Some(dialog) = &mut self.scale_input
            && dialog.show(ui.ctx(), &mut self.scale, self.blur)
        {
            self.scale_input = None;
            ui.ctx().request_repaint();
        }
        message
    }

    fn preview(&self, ui: &Ui, rect: Rect, dark: bool, name: &str) {
        let p = Palette::of(ui);
        let selected = self.dark == dark;
        let painter = ui.painter();
        let corners = |radius| if self.squircle { radius } else { 0. };
        if selected {
            painter.add(Shape::closed_line(
                squircle_points(rect.shrink(1.5), corners(24.5)),
                Stroke::new(3_f32, p.primary),
            ));
        }
        let area = rect.shrink(6.);
        let monet = self.monet.then(|| self.controller(dark).resolve(ui.ctx()));
        let (top, bottom) = if let Some(colors) = monet {
            (colors.background, colors.background)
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
        let width = if self.wide {
            area.width() * 0.7
        } else {
            area.width()
        };
        let inset = (area.width() - width) * 0.5;
        let unit = vec2(width, area.height()) / 680.;
        let draw = |x, y, w, h, r, c| {
            let bounds = Rect::from_min_size(
                area.min + vec2(inset, 0.) + vec2(x, y) * unit,
                vec2(w, h) * unit,
            );
            fill_squircle(painter, bounds, corners(r * unit.min_elem()), c);
        };
        for (i, y) in [148., 356.].into_iter().enumerate() {
            let (panel, line) = if let Some(colors) = monet {
                if i == 0 {
                    (
                        colors.secondary_container_variant,
                        colors.on_secondary_container_variant,
                    )
                } else {
                    (colors.surface_container, colors.on_surface_container)
                }
            } else {
                (panel, line)
            };
            draw(48., y, 584., 176., 44., panel);
            draw(112., y + 52., 460., 24., 12., line);
            draw(112., y + 100., 312., 24., 12., line);
        }
        let color = if selected {
            p.primary
        } else {
            miuix::Colors::of(ui).on_surface_secondary
        };
        let label = settings_text(ui, name, 14., color, width);
        painter.galley(
            rect.center_bottom() + vec2(0., 16.) - label.size() * 0.5,
            label,
            color,
        );
    }

    pub(crate) fn set_about_inset(&mut self, inset: f32) {
        self.about_inset = inset.max(0.);
    }
}

const SEEDS: [C; 7] = [
    rgb(0x3482ff),
    rgb(0x36d167),
    rgb(0x7c4dff),
    rgb(0xffb21d),
    rgb(0xff5722),
    rgb(0xe91e63),
    rgb(0x00bcd4),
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

fn glass_group(ui: &mut Ui, rows: impl FnOnce(&mut Ui)) {
    Frame::NONE
        .inner_margin(Margin::symmetric(12, 0))
        .show(ui, |ui| {
            GlassCard::new().padding(0).show(ui, rows);
        });
    ui.add_space(12.);
}

fn settings_text(
    ui: &Ui,
    text: &str,
    size: f32,
    ink: C,
    width: f32,
) -> std::sync::Arc<egui::Galley> {
    let family = egui::FontFamily::Name("Miuix Subtitle".into());
    let demi = ui.fonts(|fonts| fonts.families().contains(&family));
    let font = if demi {
        FontId::new(size, family)
    } else {
        FontId::proportional(size)
    };
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, ink);
    job.sections[0].format.extra_letter_spacing = if demi { -0.023 * size } else { -0.16 };
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(1.));
    ui.painter().layout_job(job)
}

// Settings uses a medium-weight title and a taller hit area for switch rows.
// Lay out the trailing control first so long titles can elide without touching it.
fn setting_row<R>(
    ui: &mut Ui,
    title: &str,
    height: f32,
    trailing: impl FnOnce(&mut Ui) -> R,
) -> (Response, R) {
    let scale = ui.pixels_per_point();
    let height = (height * scale).round() / scale;
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    let p = Palette::of(ui);
    let active = response.enabled();
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, active, title));
    let row = rect.shrink2(vec2(16.5_f32.min(rect.width() * 0.2), 0.));
    if active && (response.hovered() || response.has_focus()) {
        let strength = if response.is_pointer_button_down_on() {
            0.14
        } else {
            0.06
        };
        fill_squircle(
            ui.painter(),
            rect,
            16.,
            p.on_surface.gamma_multiply(strength),
        );
    }
    let mut end = row;
    end.min.x += row.width() * 0.4;
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(end)
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
    );
    child.shrink_clip_rect(end);
    let inner = trailing(&mut child);
    let color = if active {
        p.on_surface
    } else {
        p.disabled_text
    };
    let text = settings_text(
        ui,
        title,
        17.,
        color,
        child.min_rect().left() - row.left() - 8.,
    );
    let truncated = text.elided;
    ui.painter().galley(
        row.left_center() - vec2(0.5, text.size().y * 0.5 + 0.85),
        text,
        color,
    );
    let mut response = response.on_hover_cursor(CursorIcon::PointingHand);
    if truncated {
        response = response.on_hover_text(title);
    }
    (response, inner)
}

fn toggle(ui: &mut Ui, title: &str, state: &mut bool) -> bool {
    let old = *state;
    let (row, control) = setting_row(ui, title, 60.5, |ui| ui.add(Switch::new(state)));
    if row.clicked() && !control.changed() {
        *state = !*state;
    }
    if old != *state {
        ui.ctx().request_repaint();
    }
    old != *state
}

fn arrow(ui: &mut Ui, title: &str, value: &str, summary: Option<&str>) -> Response {
    if let Some(text) = summary {
        Preference::new(title)
            .summary(text)
            .clickable()
            .show(ui, |ui| trailing(ui, value, false))
            .response
    } else {
        setting_row(ui, title, 56.5, |ui| trailing(ui, value, false)).0
    }
}

fn trailing(ui: &mut Ui, value: &str, dropdown: bool) {
    let color = if ui.visuals().dark_mode {
        C::from_white_alpha(102)
    } else {
        C::from_black_alpha(102)
    };
    let mut job = TextStyle::new(14.).layout_job(ui, value, color, f32::INFINITY);
    job.wrap = egui::text::TextWrapping::truncate_at_width((ui.available_width() - 18.).max(1.));
    let text = ui.painter().layout_job(job);
    let (r, _) = ui.allocate_exact_size(
        vec2(
            text.size().x + if value.is_empty() { 10. } else { 18. },
            20.,
        ),
        Sense::hover(),
    );
    let shift = TextStyle::new(14.).top_offset(ui);
    ui.painter().galley(
        r.left_center() - vec2(0., text.size().y * 0.5 - shift),
        text,
        color,
    );
    let stroke = Stroke::new(1.45_f32, color);
    let center = r.right_center() - vec2(5., 0.);
    if dropdown {
        for dir in [-1., 1.] {
            ui.painter().add(Shape::line(
                vec![
                    center + vec2(-4.4, 3.5 * dir),
                    center + vec2(0., 7.9 * dir),
                    center + vec2(4.4, 3.5 * dir),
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

fn dropdown(ui: &mut Ui, title: &str, selected: &mut usize, labels: &[&str]) -> Response {
    ui.push_id(("settings.dropdown", title), |ui| {
        ui.add(
            GlassDropdownPreference::new(title, selected, labels)
                .row(|ui, end| setting_row(ui, title, 56.5, end).0)
                .backdrop_texture(crate::gpu::OVERLAY_GLASS),
        )
    })
    .inner
}

fn choice(ui: &mut Ui, title: &str, labels: [&str; 2], selected: &mut bool) {
    let mut index = usize::from(*selected);
    if dropdown(ui, title, &mut index, &labels).changed() {
        *selected = index == 1;
        ui.ctx().request_repaint();
    }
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
