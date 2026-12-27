// Copyright 2025, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of SettingsPage.kt, ThemeSettingsPage.kt and AboutPage.kt.
// The original examples are distributed under Apache-2.0.

use egui::{
    Align2, Color32 as C, Context, CursorIcon, FontId, Frame, Margin, Mesh, Painter, Rect,
    Response, Sense, Shape, Stroke, Ui, Vec2, WidgetInfo, WidgetType, pos2, vec2,
};
use miuix::{
    Button, Card, ColorSchemeMode, Dialog, GlassCard, GlassDropdownPreference, PALETTE_STYLES,
    Palette, Preference, Slider, SmallTitle, SpinnerPreference, Switch, SwitchPreference,
    TextField, ThemeColorSpec, ThemeController,
    geometry::{fill_squircle, squircle_points, squircle_shape},
    typography::TextStyle,
};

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
    pub toolbar: bool,
    pub fab: bool,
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
    scale_input: Option<String>,
    license: Option<bool>,
    pub transition_style: usize,
    pub corner_clip: bool,
    pub dim: bool,
    pub block_input: bool,
    pub swipe_back: bool,
    swipe_origin: Option<egui::Pos2>,
    about_started: Option<f64>,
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
            toolbar: false,
            fab: false,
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
            license: None,
            transition_style: 0,
            corner_clip: true,
            dim: true,
            block_input: false,
            swipe_back: false,
            swipe_origin: None,
            about_started: None,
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

    pub fn show(&mut self, ui: &mut Ui) -> Option<String> {
        if self.sub != 2 {
            self.about_started = None;
        }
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
                toggle(ui, "Show Navigation Badge", &mut self.badges);
                if self.wide {
                    choice(
                        ui,
                        "Sidebar Style",
                        ["Original", "Glass"],
                        &mut self.glass_rail,
                    );
                } else {
                    toggle(ui, "Use FloatingNavigationBar", &mut self.floating);
                    if !self.floating {
                        ui.add(SpinnerPreference::new(
                            "NavigationBar Mode",
                            &mut self.nav_mode,
                            &["IconAndText", "IconOnly", "IconWithSelectedLabel"],
                        ));
                    }
                }
                if self.floating && !self.wide {
                    choice(
                        ui,
                        "FloatingNavigationBar Style",
                        ["Original", "Glass"],
                        &mut self.glass,
                    );
                    if !self.glass {
                        ui.add(SpinnerPreference::new(
                            "FloatingNavigationBar Position",
                            &mut self.floating_position,
                            &["Center", "Start", "End"],
                        ));
                    }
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
        let height = if self.wide {
            (width - 12.) * 0.5 + 12.
        } else {
            width
        };
        // The top bar reserves an extra subtitle line on the root Settings page.
        ui.add_space(-14.8);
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
            toggle(ui, "Monet Dynamic Color", &mut self.monet);
            if self.monet {
                ui.add(SpinnerPreference::new(
                    "Key Color",
                    &mut self.seed,
                    &[
                        "Default", "Blue", "Green", "Purple", "Yellow", "Orange", "Pink", "Teal",
                    ],
                ));
                if self.seed > 0 {
                    ui.add(SpinnerPreference::new(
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
                    ));
                    let year = ThemeColorSpec::Spec2025.effective_year(PALETTE_STYLES[self.style]);
                    if year == 2025 {
                        ui.add(SpinnerPreference::new(
                            "Color Spec",
                            &mut self.spec,
                            &["Spec2021", "Spec2025"],
                        ));
                    } else {
                        let mut fixed = 0;
                        let label = if year == 2026 { "Spec2026" } else { "Spec2021" };
                        ui.add_enabled(
                            false,
                            SpinnerPreference::new("Color Spec", &mut fixed, &[label]),
                        );
                    }
                }
            }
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
            p.on_surface.gamma_multiply(0.8)
        };
        let label = settings_text(ui, name, 14., color, width);
        painter.galley(
            rect.center_bottom() + vec2(0., 16.) - label.size() * 0.5,
            label,
            color,
        );
    }

    fn about(&mut self, ui: &mut Ui) -> Option<String> {
        let p = Palette::of(ui);
        let mut message = None;
        let (header, _) = ui.allocate_exact_size(vec2(ui.available_width(), 485.5), Sense::hover());
        let now = ui.input(|i| i.time);
        let elapsed = (now - *self.about_started.get_or_insert(now)) as f32;
        let top = ui.ctx().screen_rect().top();
        let progress = ((top - header.top()) / (header.height() - 100.)).clamp(0., 1.);
        about_background(ui, p.dark, elapsed, progress);
        let origin = pos2(header.center().x, top);
        let stage = |start: f32| ((progress - start) / 0.15).clamp(0., 1.);
        let layer = |fade: f32| {
            let mut painter = ui.painter().clone();
            painter.multiply_opacity(1. - fade);
            painter
        };
        let logo_scale = 1. - 0.05 * stage(0.35);
        let painter = layer(stage(0.35));
        let logo = Rect::from_center_size(origin + vec2(0., 239.2), Vec2::splat(88. * logo_scale));
        fill_squircle(&painter, logo, 24. * logo_scale, C::WHITE);
        brand(&painter, logo.center(), logo_scale);
        let size = 35.0_f32.min(header.width() / 7.8) * (1. - 0.05 * stage(0.20));
        let painter = layer(stage(0.20));
        let style = TextStyle::new(size).bold();
        let mut job = egui::text::LayoutJob::simple_singleline(
            "Miuix for Rust".to_owned(),
            style.font_id(ui),
            C::WHITE,
        );
        job.sections[0].format.extra_letter_spacing = -size * 0.035;
        let mut title = painter.layout_job(job);
        let width = title.size().x.max(1.);
        let colors = if p.dark {
            [rgb(0x5674bc), rgb(0x4875ea), rgb(0x6081e9)]
        } else {
            [rgb(0x7e49a3), rgb(0x89539f), rgb(0x935f93)]
        };
        // Tint the actual glyph vertices so the ink follows the backdrop gradient.
        for row in &mut std::sync::Arc::make_mut(&mut title).rows {
            let row = std::sync::Arc::make_mut(&mut row.row);
            for vertex in &mut row.visuals.mesh.vertices {
                let t = (2. * vertex.pos.x / width).clamp(0., 2.);
                let i = usize::from(t >= 1.);
                vertex.color = colors[i].lerp_to_gamma(colors[i + 1], t - i as f32);
            }
        }
        let at = origin + vec2(0., 315.5) - title.size() * 0.5;
        painter.galley(at, title, colors[1]);
        let painter = layer(stage(0.05));
        painter.text(
            origin + vec2(0., 350.),
            Align2::CENTER_CENTER,
            concat!("v", env!("CARGO_PKG_VERSION")),
            FontId::proportional(14. * (1. - 0.05 * stage(0.05))),
            p.on_surface.gamma_multiply(if p.dark { 0.5 } else { 0.6 }),
        );
        glass_group(ui, |ui| {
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
        glass_group(ui, |ui| {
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

fn choice(ui: &mut Ui, title: &str, labels: [&str; 2], selected: &mut bool) {
    let p = Palette::of(ui);
    let row = setting_row(ui, title, 56.5, |ui| {
        trailing(ui, labels[usize::from(*selected)], true)
    })
    .0;
    miuix::OverlayListPopup::new(&row)
        .align(miuix::ListPopupAlign::End)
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

// Vector approximation of the 74 dp launcher mark in the 88 dp logo tile.
// The two upper facets are lit from above, the base from its outer edges.
fn brand(painter: &Painter, center: egui::Pos2, scale: f32) {
    for (radius, middle, edge, top, bottom) in [
        (27.5, 0x326fe0, 0x2d61de, 0x36a5fe, 0x215cc7),
        (16.6, 0x2e529a, 0x2d5096, 0x2a4990, 0x2e529a),
        (11.1, 0xe8f3ff, 0xe8f3ff, 0xe8f3ff, 0xe8f3ff),
    ] {
        let radius = radius * scale;
        let vertex = |i: f32| {
            egui::Pos2::ZERO
                + Vec2::angled(i * std::f32::consts::FRAC_PI_3 - std::f32::consts::FRAC_PI_2)
                    * radius
        };
        let mut mesh = Mesh::default();
        mesh.colored_vertex(center, rgb(middle));
        for i in 0..6 {
            let corner = vertex(i as f32);
            let start = corner.lerp(vertex(i as f32 - 1.), 0.14);
            let end = corner.lerp(vertex(i as f32 + 1.), 0.14);
            for j in 0..=8 {
                let t = j as f32 / 8.;
                let v = start.lerp(corner, t).lerp(corner.lerp(end, t), t);
                let color = if radius > 20. && v.y > 0. {
                    rgb(0x347eff).lerp_to_gamma(rgb(bottom), (v.y / radius * 2. - 1.).clamp(0., 1.))
                } else {
                    rgb(edge)
                        .lerp_to_gamma(rgb(top), (1. - v.x.abs() / (radius * 0.82)).clamp(0., 1.))
                };
                mesh.colored_vertex(center + v.to_vec2(), color);
            }
        }
        let n = mesh.vertices.len() as u32 - 1;
        for i in 0..n {
            mesh.add_triangle(0, i + 1, (i + 1) % n + 1);
        }
        painter.add(mesh);
    }
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

fn field_noise(at: Vec2) -> f32 {
    let hash = |x: f32, y: f32| {
        let p = (x * 0.13).rem_euclid(1.);
        let q = (y * 0.13).rem_euclid(1.);
        let v = p * (q + 3.333) + q * (p + 3.333) + p * (p + 3.333);
        ((p + q + 2. * v) * (p + v)).rem_euclid(1.)
    };
    let x = at.x.floor();
    let y = at.y.floor();
    let u = smooth(at.x - x);
    let v = smooth(at.y - y);
    let row = |y| hash(x, y) * (1. - u) + hash(x + 1., y) * u;
    smooth(row(y) * (1. - v) + row(y + 1.) * v)
}

// Sample the four moving control points from BgEffectPainter and OS3BgFrag
// on a coarse mesh. This keeps the same field on both native GPU backends.
fn about_background(ui: &Ui, dark: bool, elapsed: f32, progress: f32) {
    let screen = ui.ctx().screen_rect();
    let mut bounds = screen;
    bounds.min.x = ui.max_rect().left();
    bounds.max.x = ui.max_rect().right();
    if !bounds.is_positive() || progress >= 1. {
        return;
    }

    let moving = ui.style().animation_time > 0.;
    let time = if dark { 0.93 } else { 3.31 } + if moving { elapsed } else { 0. };
    if moving {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(33));
    }

    let colors: [[f32; 4]; 4] = if dark {
        [
            [0.07, 0.15, 0.79, 0.5],
            [0.62, 0.21, 0.67, 0.5],
            [0.06, 0.25, 0.84, 0.5],
            [0., 0.20, 0.78, 0.5],
        ]
    } else {
        [
            [0.58, 0.74, 1., 1.],
            [1., 0.90, 0.93, 1.],
            [0.74, 0.76, 1., 1.],
            [0.97, 0.77, 0.84, 1.],
        ]
    };
    let offset = if dark { 0.4 } else { 0.2 };
    let points = [(0.8, 0.2), (0.8, 0.9), (0.2, 0.9), (0.2, 0.2)].map(|(x, y)| {
        let x = x + (time + y).sin() * offset;
        vec2(x, y + (time + x).cos() * offset)
    });
    let h = (bounds.width() / bounds.height()).max(0.8);
    let mut mesh = Mesh::default();
    const NX: u32 = 32;
    const NY: u32 = 48;
    for i in 0..=NY {
        for j in 0..=NX {
            let uv = vec2(j as f32 / NX as f32, i as f32 / NY as f32);
            let at = vec2(uv.x, 0.5 + (0.4 - uv.y) / h);
            let noise = field_noise(vec2(uv.x, 1. - uv.y) * 1.5 - Vec2::splat(time));
            let mut rgb = [0_f32; 3];
            let mut alpha = 0.;
            for (point, c) in points.iter().zip(colors) {
                let t = smooth(1. - (at - *point).length());
                for (channel, value) in rgb.iter_mut().zip(c) {
                    *channel += (value * c[3] - *channel) * t;
                }
                alpha += (c[3] - alpha) * t;
            }
            // Desaturating HSV at fixed value is a mix with the largest channel.
            let peak = rgb[0].max(rgb[1]).max(rgb[2]);
            let saturation = if dark { 0.17 } else { 0.20 };
            let light = if dark { 0. } else { 0.1 };
            let [r, g, b] = rgb.map(|v| {
                let color = v + noise * ((peak - v) * saturation + light * alpha);
                (255. * color.min(alpha) * (1. - progress)).round() as u8
            });
            let a = (255. * alpha * (1. - progress)).round() as u8;
            mesh.colored_vertex(
                bounds.min + uv * bounds.size(),
                C::from_rgba_premultiplied(r, g, b, a),
            );
            if i > 0 && j > 0 {
                let n = (NX + 1) * i + j;
                mesh.add_triangle(n - NX - 2, n - 1, n);
                mesh.add_triangle(n - NX - 2, n, n - NX - 1);
            }
        }
    }
    ui.painter_at(bounds).add(mesh);
}
