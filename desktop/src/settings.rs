// Copyright 2025, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of SettingsPage.kt, ThemeSettingsPage.kt and AboutPage.kt.
// The original examples are distributed under Apache-2.0.

use egui::{
    Color32 as C, Context, CursorIcon, FontId, Frame, Margin, Mesh, Painter, Rect, Response, Sense,
    Shape, Stroke, Ui, WidgetInfo, WidgetType, vec2,
};
use miuix::{
    ArrowPreference, Card, ColorSchemeMode, GlassCard, GlassDropdownPreference, PALETTE_STYLES,
    Palette, Preference, Slider, SmallTitle, Switch, SwitchPreference, ThemeColorSpec,
    ThemeController,
    geometry::{DEFAULT_EXTENSION, fill_squircle, squircle_points_with_extension},
    typography::{TextStyle, TextStyles, uses_platform_metrics},
};

pub(crate) mod about;
mod brand;
mod floating;
mod licenses;
pub(crate) use licenses::listed_crate_url;
mod navigation;
pub(crate) use navigation::SettingsNavigation;
#[cfg(test)]
mod preview_tests;
mod scale;
pub(crate) use scale::digit;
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
    pub(crate) applied_scale: f32,
    scale_input: Option<scale::ScaleDialog>,
    pub(crate) scroll_end_haptic: bool,
    license: bool,
    pub transition_style: usize,
    pub corner_clip: bool,
    pub dim: bool,
    pub block_input: bool,
    pub swipe_back: bool,
    pending: Option<miuix::nav::NavTransitionSource>,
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
            pending: None,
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
        self.pending = None;
    }

    #[cfg(test)]
    pub fn show(&mut self, ui: &mut Ui) -> Option<String> {
        self.show_entry(ui, self.sub)
    }

    pub(crate) fn show_entry(&mut self, ui: &mut Ui, sub: usize) -> Option<String> {
        let previous = self.sub;
        let message = ui
            .push_id(("settings", sub), |ui| {
                ui.spacing_mut().item_spacing.y = 0.;
                match sub {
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
        if previous != self.sub {
            self.license = false;
            self.scale_input = None;
            ui.ctx().request_repaint();
        }
        message
    }

    fn main_page(&mut self, ui: &mut Ui) {
        // The first grouped card has its own 12-point outer top padding.
        ui.add_space(dp(ui, 12.));
        group(ui, self.squircle, |ui| {
            toggle(ui, "Show FPS Monitor", &mut self.fps);
            self.destination(ui, 1, |ui| arrow(ui, "Theme Settings", "", None));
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
            // GroupedCardItems reads all visibility targets before clicks
            // update AppState. Match the scaffold's sampling order.
            let (nav, floating, glass) = (self.nav, self.floating, self.glass);
            toggle(
                ui,
                if self.wide {
                    "Show NavigationRail"
                } else {
                    "Show NavigationBar"
                },
                &mut self.nav,
            );
            if self.wide {
                if self.nav {
                    choice(
                        ui,
                        "Sidebar Style",
                        ["Original", "Glass"],
                        &mut self.glass_rail,
                    );
                    toggle(ui, "Show Navigation Badge", &mut self.badges);
                }
            } else {
                // Keep the compact controls separate from the wide badge
                // switch, even when resizing with a key or pointer held.
                ui.push_id("settings.navigation-bar-options", |ui| {
                    navigation_item(ui, "navigationBadge", nav, |ui| {
                        toggle(ui, "Show Navigation Badge", &mut self.badges);
                    });
                    navigation_item(ui, "navigationBarMode", nav && !floating, |ui| {
                        dropdown(
                            ui,
                            "NavigationBar Mode",
                            &mut self.nav_mode,
                            &["IconAndText", "IconOnly", "IconWithSelectedLabel"],
                        );
                    });
                    navigation_item(ui, "useFloatingNavigationBar", nav, |ui| {
                        toggle(ui, "Use FloatingNavigationBar", &mut self.floating);
                    });
                    navigation_item(ui, "floatingNavigationBarStyle", nav && floating, |ui| {
                        choice(
                            ui,
                            "FloatingNavigationBar Style",
                            ["Original", "Glass"],
                            &mut self.glass,
                        );
                    });
                    navigation_item(
                        ui,
                        "floatingNavigationBarPosition",
                        nav && floating && !glass,
                        |ui| {
                            dropdown(
                                ui,
                                "FloatingNavigationBar Position",
                                &mut self.floating_position,
                                &["Center", "Start", "End"],
                            );
                        },
                    );
                });
            }
            self.floating_actions.options(ui);
        });
        ui.add(SmallTitle::new("Other"));
        group(ui, self.squircle, |ui| {
            self.destination(ui, 2, |ui| {
                arrow(ui, "About", "", Some("About this example App"))
            });
        });
    }

    fn theme(&mut self, ui: &mut Ui) -> Option<String> {
        let mut message = None;
        let previews = preview_row(ui, self.wide);
        // Resolve both hits before painting the selected outline.
        for preview in &previews {
            if preview.response.clicked() {
                self.dark = preview.dark;
                self.follow_system = false;
                ui.ctx().request_repaint();
            }
        }
        for preview in &previews {
            self.preview(ui, preview);
        }
        group(ui, self.squircle, |ui| {
            if toggle(ui, "Follow System", &mut self.follow_system) {
                self.sync_system(ui.ctx());
            }
        });
        ui.add(SmallTitle::new("Dynamic Color"));
        group(ui, self.squircle, |ui| {
            // GroupedCardItems samples these three visibility targets
            // together, before either the switch or the dropdown can edit them.
            let monet = self.monet;
            let custom = monet && self.seed > 0;
            toggle(ui, "Monet Dynamic Color", &mut self.monet);
            navigation_item(ui, "keyColor", monet, |ui| {
                dropdown(
                    ui,
                    "Key Color",
                    &mut self.seed,
                    &[
                        "Default", "Blue", "Green", "Purple", "Yellow", "Orange", "Pink", "Teal",
                    ],
                );
            });
            navigation_item(ui, "paletteStyle", custom, |ui| {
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
            });
            navigation_item(ui, "colorSpec", custom, |ui| {
                let year = ThemeColorSpec::Spec2025.effective_year(PALETTE_STYLES[self.style]);
                if year == 2025 {
                    dropdown(ui, "Color Spec", &mut self.spec, &["Spec2021", "Spec2025"]);
                } else {
                    let label = if year == 2026 { "Spec2026" } else { "Spec2021" };
                    ui.add_enabled_ui(false, |ui| dropdown(ui, "Color Spec", &mut 0, &[label]));
                }
            });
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
            message = self.scale_preference(ui);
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
        // ThemeSettingsPage places a final spacer after the navigation group.
        ui.add_space(dp(ui, 12.));
        if let Some(dialog) = &mut self.scale_input
            && dialog.show(ui.ctx(), &mut self.scale, self.blur)
        {
            self.scale_input = None;
            ui.ctx().request_repaint();
        }
        message
    }

    fn scale_preference(&mut self, ui: &mut Ui) -> Option<String> {
        let value = format!("{:.0}%", self.scale.round());
        let mut released = false;
        let mut track = |ui: &mut Ui| {
            let slider = ui.add(
                Slider::new(&mut self.scale, 80.0..=110.0)
                    .key_points(scale::POINTS)
                    .haptic_effect(miuix::SliderHapticEffect::Step)
                    .show_key_points(true)
                    .magnet_threshold(0.01),
            );
            released = !slider.dragged() && !slider.is_pointer_button_down_on();
        };
        let action = if uses_platform_metrics(ui) {
            // The slider is the bottom action of this preference. Its gap is
            // measured from the actual title, inside the same padded row.
            ui.add(
                ArrowPreference::new("Global Scale")
                    .hold_down_state(self.scale_input.is_some())
                    .end_actions(|ui| {
                        ui.add(
                            miuix::Text::new(&value)
                                .style(action_value_style(ui))
                                .color(miuix::Colors::of(ui).on_surface_variant_actions),
                        );
                    })
                    .bottom_action(track),
            )
        } else {
            let header = arrow(ui, "Global Scale", &value, None);
            Frame::NONE
                .inner_margin(Margin {
                    left: 16,
                    right: 16,
                    top: 0,
                    bottom: 16,
                })
                .show(ui, &mut track);
            header
        };
        if action.clicked() {
            self.scale_input = Some(scale::ScaleDialog::new(self.scale));
        }
        if !released {
            return None;
        }
        self.scale = self.scale.round().clamp(80., 110.);
        if self.scale == self.applied_scale {
            return None;
        }
        // Commit only after release. The next native input batch and the
        // layout consuming it must switch density at the same boundary.
        self.applied_scale = self.scale;
        ui.ctx().request_repaint();
        Some(format!("Global scale {:.0}%", self.scale))
    }

    fn preview(&self, ui: &Ui, preview: &Preview) {
        let dark = preview.dark;
        let rect = preview.border;
        let p = Palette::of(ui);
        let selected = self.dark == dark;
        let painter = ui.painter();
        let response = &preview.response;
        response.widget_info(|| {
            WidgetInfo::selected(
                WidgetType::RadioButton,
                response.enabled(),
                selected,
                preview.name,
            )
        });
        if response.has_focus() && !response.hovered() {
            painter.rect_stroke(
                rect.expand(2.),
                26.,
                (1., p.primary),
                egui::StrokeKind::Outside,
            );
        }
        // The non-squircle variant keeps each corner radius.
        let extension = if self.squircle { DEFAULT_EXTENSION } else { 1. };
        if selected {
            miuix::squircle_border_with_extension(painter, rect, 26., extension, (3., p.primary));
        }
        let area = preview.image;
        let monet = self.monet.then(|| self.controller(dark).resolve(ui.ctx()));
        let (top, bottom) = if let Some(colors) = monet {
            (colors.background, colors.background)
        } else {
            (rgb(0x406eff), rgb(0x55b9fa))
        };
        gradient(painter, area, 20., extension, top, bottom);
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
            gradient(painter, bounds, r * unit.min_elem(), extension, c, c);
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
        let mut position = preview.label_top;
        if uses_platform_metrics(ui) {
            position += preview.label_style.galley_offset(ui, &preview.label);
        }
        // ThemeModePreview fills the card width. Keep its physical center,
        // including the half pixel of an odd-width card, when selection changes.
        miuix::typography::paint_galley(painter, position, preview.label.clone(), color);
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

fn dp(ui: &Ui, value: f32) -> f32 {
    let density = ui.pixels_per_point();
    (value * density).round() / density
}

// GroupedCardItems.kt combines fade with a bottom-aligned
// expandVertically/shrinkVertically for each conditional row independently.
#[derive(Clone, Copy, Default)]
struct NavigationItem {
    motion: Option<crate::demo::Reveal>,
    height: f32,
    frame: u64,
}

pub(crate) fn navigation_item(
    ui: &mut Ui,
    key: &'static str,
    visible: bool,
    body: impl FnOnce(&mut Ui),
) {
    let id = ui.make_persistent_id(key);
    let frame = ui.ctx().cumulative_frame_nr();
    let mut item = ui
        .data(|d| d.get_temp::<NavigationItem>(id))
        .filter(|s| frame.wrapping_sub(s.frame) <= 1)
        .unwrap_or_default();
    item.frame = frame;
    let progress = crate::demo::Reveal::sample(&mut item.motion, ui, visible);
    if progress == 0. {
        // Even a hidden row owns its slot in the parent. Inserting Mode
        // above the Floating switch must not move focus or press ownership.
        ui.skip_ahead_auto_ids(1);
    } else {
        let mut bounds = ui.available_rect_before_wrap();
        let mut clip = bounds;
        if progress < 1. {
            let shown = dp(ui, item.height * progress);
            bounds.min.y -= item.height - shown;
            clip.max.y = clip.min.y + shown;
        }
        let mut child = ui.new_child(egui::UiBuilder::new().id_salt(key).max_rect(bounds));
        if progress < 1. {
            child.shrink_clip_rect(clip);
            child.multiply_opacity(progress);
        }
        body(&mut child);
        let height = child.min_rect().height();
        if progress < 1. && dp(ui, height) != dp(ui, item.height) {
            // A newly entering row may never have been measured. Reuse
            // this pass's measurement without guessing its text height.
            ui.ctx().request_discard("settings navigation item height");
        }
        item.height = height;
        let extent = if progress == 1. {
            height
        } else {
            dp(ui, height * progress)
        };
        ui.add_space(extent);
    }
    ui.data_mut(|d| d.insert_temp(id, item));
}

struct Preview {
    response: Response,
    dark: bool,
    name: &'static str,
    border: Rect,
    image: Rect,
    label_top: egui::Pos2,
    label_style: TextStyle,
    label: std::sync::Arc<egui::Galley>,
}

// Allocate the two equal weights in whole pixels. Compose corrects any
// rounding excess on the first child so the final edge stays within the row.
fn preview_row(ui: &mut Ui, wide: bool) -> [Preview; 2] {
    let density = ui.pixels_per_point();
    let px = |v: f32| (v * density).round();
    let total = px(ui.available_width());
    let side = px(12.).min((total * 0.5).floor());
    let gap = px(4.).min(total - side * 2.);
    let available = total - side * 2. - gap;
    let top = px(8.);
    let inner = px(6.);
    let label_gap = px(8.);
    let label_style = TextStyles::of(ui).body2.medium();
    let line_height = px(label_style.line_height_for(ui));
    let mut height = 0_f32;
    let rtl = ui.layout().prefer_right_to_left();
    let children = [(false, "Light Mode"), (true, "Dark Mode")].map(|(dark, name)| {
        let w = if dark {
            (available * 0.5).ceil()
        } else {
            (available * 0.5).floor()
        };
        let x = if dark != rtl { total - side - w } else { side };
        let pad = inner.min(w * 0.5);
        let image_h = ((w - 2. * pad) / if wide { 2. } else { 1. }).round();
        let border_h = image_h + inner * 2.;
        let mut job = if uses_platform_metrics(ui) {
            label_style.layout_job(ui, name, C::PLACEHOLDER, w / density)
        } else {
            settings_job(ui, name, label_style.font_size, C::PLACEHOLDER)
        };
        job.halign = egui::Align::Center;
        job.wrap.max_width = (w / density).max(1.);
        for section in &mut job.sections {
            section.format.line_height = Some(line_height / density);
        }
        let label = ui.painter().layout_job(job);
        let card_h = inner + border_h + label_gap + label.rows.len() as f32 * line_height + inner;
        height = height.max(card_h);
        (dark, name, x, w, card_h, pad, border_h, label)
    });
    let (row, _) = ui.allocate_exact_size(
        vec2(ui.available_width(), (top + height + px(12.)) / density),
        Sense::hover(),
    );
    children.map(|(dark, name, x, w, card_h, pad, border_h, label)| {
        let card = Rect::from_min_size(row.min + vec2(x, top) / density, vec2(w, card_h) / density);
        let border = Rect::from_min_size(
            card.min + vec2(0., inner / density),
            vec2(w, border_h) / density,
        );
        let image = border.shrink2(vec2(pad, inner) / density);
        let label_top = border.center_bottom() + vec2(0., label_gap / density);
        let response = ui
            .interact(card, ui.auto_id_with(name), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        Preview {
            response,
            dark,
            name,
            border,
            image,
            label_top,
            label_style,
            label,
        }
    })
}

fn group(ui: &mut Ui, squircle: bool, rows: impl FnOnce(&mut Ui)) {
    let inset = dp(ui, 12.).min(ui.available_width() * 0.5);
    let bounds = ui.available_rect_before_wrap().shrink2(vec2(inset, 0.));
    ui.scope_builder(egui::UiBuilder::new().max_rect(bounds), |ui| {
        if squircle {
            Card::new().show(ui, rows);
        } else {
            let background = ui.painter().add(Shape::Noop);
            let color = miuix::Colors::of(ui).surface_container;
            let rect = ui.scope(rows).response.rect;
            ui.painter()
                .set(background, Shape::rect_filled(rect, 16., color));
        }
    });
    ui.add_space(dp(ui, 12.));
}

fn glass_group(ui: &mut Ui, rows: impl FnOnce(&mut Ui)) {
    Frame::NONE
        .inner_margin(Margin::symmetric(12, 0))
        .show(ui, |ui| {
            GlassCard::new().padding(0).show(ui, rows);
        });
    ui.add_space(12.);
}

fn settings_job(ui: &Ui, text: &str, size: f32, ink: C) -> egui::text::LayoutJob {
    let family = egui::FontFamily::Name("Miuix Subtitle".into());
    let demi = ui.fonts(|fonts| fonts.families().contains(&family));
    let font = if demi {
        FontId::new(size, family)
    } else {
        FontId::proportional(size)
    };
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, ink);
    job.sections[0].format.extra_letter_spacing = if demi { -0.023 * size } else { -0.16 };
    job
}

// The compact mobile typography has a separate subtitle face and tracking.
// On desktop the shared preferences measure the actual title and trailing slot.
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
    let row = rect.shrink2(vec2(dp(ui, 16.).min(rect.width() * 0.2), 0.));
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
    // BasicComponent limits the trailing slot to 60% after reserving
    // the gap. The integer division is done in physical pixels.
    let spacing = dp(ui, 8.);
    let max_end = ((row.width() - spacing).max(0.) * scale).round() as i32 * 6 / 10;
    let mut end = row;
    end.min.x = row.right() - max_end as f32 / scale;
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
    let mut job = settings_job(ui, title, 17., color);
    let gap = if child.min_rect().width() > 0. {
        spacing
    } else {
        0.
    };
    job.wrap = egui::text::TextWrapping::truncate_at_width(
        (child.min_rect().left() - row.left() - gap).max(1.),
    );
    let text = ui.painter().layout_job(job);
    let truncated = text.elided;
    ui.painter().galley(
        row.left_center() - vec2(0., text.size().y * 0.5),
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
    if uses_platform_metrics(ui) {
        return ui.add(SwitchPreference::new(title, state)).changed();
    }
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
    if uses_platform_metrics(ui) {
        let mut row = ArrowPreference::new(title);
        if let Some(summary) = summary {
            row = row.summary(summary);
        }
        if !value.is_empty() {
            row = row.value_text(value);
        }
        return ui.add(row);
    }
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

// GlobalScalePreference overrides only the size of the default main text.
fn action_value_style(ui: &Ui) -> TextStyle {
    let roles = TextStyles::of(ui);
    TextStyle {
        font_size: roles.body2.font_size,
        ..roles.main
    }
}

fn trailing(ui: &mut Ui, value: &str, dropdown: bool) {
    let color = if ui.visuals().dark_mode {
        C::from_white_alpha(102)
    } else {
        C::from_black_alpha(102)
    };
    let style = action_value_style(ui);
    let mut job = style.layout_job(ui, value, color, f32::INFINITY);
    job.wrap = egui::text::TextWrapping::truncate_at_width((ui.available_width() - 18.).max(1.));
    let text = ui.painter().layout_job(job);
    let (r, _) = ui.allocate_exact_size(
        vec2(
            text.size().x + if value.is_empty() { 10. } else { 18. },
            20.,
        ),
        Sense::hover(),
    );
    let shift = style.top_offset(ui);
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
        let mut preference = GlassDropdownPreference::new(title, selected, labels)
            .backdrop_texture(crate::gpu::OVERLAY_GLASS);
        if !uses_platform_metrics(ui) {
            preference = preference.row(|ui, end| setting_row(ui, title, 56.5, end).0);
        }
        ui.add(preference)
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

fn preview_ramp(ctx: &Context, top: C, bottom: C) -> egui::TextureId {
    let key = egui::Id::new("settings.theme.illustration");
    if let Some((a, b, texture)) = ctx.data(|d| d.get_temp::<(C, C, egui::TextureHandle)>(key))
        && (a, b) == (top, bottom)
    {
        return texture.id();
    }
    let texture = ctx.load_texture(
        "settings.theme.illustration",
        egui::ColorImage::new([1, 2], vec![top, bottom]),
        egui::TextureOptions::LINEAR,
    );
    let id = texture.id();
    ctx.data_mut(|d| d.insert_temp(key, (top, bottom, texture)));
    id
}

fn gradient(painter: &Painter, rect: Rect, radius: f32, extension: f32, top: C, bottom: C) {
    if !painter.is_visible()
        || painter.opacity() <= 0.
        || !painter.clip_rect().intersect(rect).is_positive()
    {
        return;
    }
    let points = squircle_points_with_extension(rect, radius, extension);
    let count = points.len();
    if count < 3 {
        return;
    }
    // The illustrations are clipped by an antialiased squircle. Triangulate
    // from the center so the long translucent bars don't form almost flat
    // triangles at their tangents, which can blend a pixel more than once.
    let mut mesh = Mesh::default();
    mesh.reserve_vertices(2 * count + 1);
    mesh.reserve_triangles(3 * count);
    let tint = if top == bottom { top } else { C::WHITE };
    mesh.colored_vertex(rect.center(), tint);
    let half_pixel = (0.5 / painter.pixels_per_point()).min(rect.size().min_elem() * 0.5);
    for (i, &point) in points.iter().enumerate() {
        let previous = points[(i + count - 1) % count];
        let next = points[(i + 1) % count];
        let normal = ((point - previous).normalized() + (next - point).normalized())
            .rot90()
            .normalized();
        let edge = normal * half_pixel;
        mesh.colored_vertex(point - edge, tint);
        mesh.colored_vertex(point + edge, C::TRANSPARENT);
        let a = 1 + 2 * i as u32;
        let b = 1 + 2 * ((i + 1) % count) as u32;
        mesh.add_triangle(0, a, b);
        mesh.add_triangle(a, a + 1, b + 1);
        mesh.add_triangle(a, b + 1, b);
    }
    if top != bottom {
        // Brush.verticalGradient varies only with y. Rounding the colors of
        // individual fan vertices first introduces horizontal color shifts.
        // Map the entire image between the two texel centers, including AA.
        mesh.texture_id = preview_ramp(painter.ctx(), top, bottom);
        for vertex in &mut mesh.vertices {
            let t = (vertex.pos.y - rect.top()) / rect.height();
            vertex.uv = egui::pos2(0.5, 0.25 + 0.5 * t);
        }
    }
    painter.add(mesh);
}
