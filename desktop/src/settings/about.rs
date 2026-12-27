// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from AboutPage.kt and BgEffectBackground.kt (Apache-2.0).

mod effect;
mod presets;

use super::{REPOSITORY, Settings, brand, glass_group};
use egui::{
    Align, Align2, Color32, CursorIcon, Galley, Key, Modifiers, PointerButton, Pos2, Rect,
    Response, Sense, Shape, Ui, Vec2, WidgetInfo, WidgetType, emath::TSTransform, pos2, vec2,
};
use miuix::{
    ArrowPreference, Button, Colors, Dialog, GlassBottomSheet, GlassDropdownPreference,
    SwitchPreference, Text, typography::TextStyle,
};
use std::sync::Arc;

const NAME: &str = "Miuix for Rust";
const VERSION: &str = concat!("v", env!("CARGO_PKG_VERSION"));
// The host places the back button at the midpoint of its 56 dp header.
// TopAppBarLayout centers the title within the 52 dp collapsed bar, then
// adds 4 dp of bottom padding below the group.
const ACTION_CENTER: f32 = 28.;
const COLLAPSED_HEIGHT: f32 = 52.;
const BOTTOM_PADDING: f32 = 4.;
const TILE: f32 = 88.;

pub(super) struct About {
    pub(super) sheet: bool,
    pub(super) variant: usize,
    pub(super) dynamic: bool,
    pub(super) full: bool,
    clock: effect::Clock,
}

impl Default for About {
    fn default() -> Self {
        Self {
            sheet: false,
            variant: 1,
            dynamic: true,
            full: true,
            clock: effect::Clock::default(),
        }
    }
}

struct Header {
    bounds: Rect,
    bar: Rect,
    bar_center: Pos2,
    logo: Pos2,
    title: Arc<Galley>,
    title_center: Pos2,
    version: Arc<Galley>,
    version_center: Pos2,
    spacer: f32,
}

impl Header {
    fn measure(ui: &Ui, inset: f32, colors: Colors) -> Self {
        // Use the scroll host, not the window, for a nested or inset page.
        // The scroll content's own max_rect moves with the list.
        let host = ui
            .stack()
            .iter()
            .find(|s| s.kind() == Some(egui::UiKind::ScrollArea))
            .and_then(|s| s.parent.as_ref())
            .map_or(ui.ctx().available_rect(), |p| p.max_rect);
        let bounds = Rect::from_x_y_ranges(ui.max_rect().x_range(), host.y_range());
        let ppp = ui.pixels_per_point();
        let dp = |v: f32| (v * ppp).round() / ppp;
        let mut bar = bounds;
        let bar_center = pos2(bounds.center().x, bounds.top() + dp(inset + ACTION_CENTER));
        let collapsed = dp(COLLAPSED_HEIGHT);
        bar.max.y = bar_center.y + (collapsed * ppp * 0.5).ceil() / ppp + dp(BOTTOM_PADDING);

        // Android measures ascent and descent in whole physical pixels.
        // Keep the label's baseline and wrapped line count together, instead
        // of including the extra font padding of the desktop MiSans files.
        let label = |name: &str, style: TextStyle, color: Color32, top: f32| {
            let line = style.line_height_points();
            let baseline = line * 0.5 + style.font_size * 0.365;
            let ascent = (baseline * ppp).ceil() / ppp;
            let descent = ((line - baseline) * ppp).ceil() / ppp;
            let mut job = style.layout_job(ui, name, color, bounds.width().max(1.));
            job.halign = Align::Center;
            for section in &mut job.sections {
                section.format.line_height = Some(ascent + descent);
            }
            let text = ui.painter().layout_job(job);
            let offset = text
                .rows
                .first()
                .and_then(|row| row.glyphs.first())
                .map_or(0., |g| ascent - g.pos.y);
            let center = pos2(bounds.center().x, top + text.size().y * 0.5 + offset);
            (text, center)
        };
        let logo = bar.center_bottom() + vec2(0., dp(40.) + dp(52.) + dp(TILE) * 0.5);
        let title_top = logo.y + dp(TILE) * 0.5 + dp(12.);
        let (title, title_center) =
            label(NAME, TextStyle::new(35.).bold(), Color32::WHITE, title_top);
        let version_top = title_top + title.size().y + dp(5.);
        let (version, version_center) = label(
            VERSION,
            TextStyle::new(14.),
            colors.on_surface_variant_summary,
            version_top,
        );
        let spacer = version_top + version.size().y - bar.bottom() + dp(126.);
        Self {
            bounds,
            bar,
            bar_center,
            logo,
            title_center,
            version_center,
            title,
            version,
            spacer,
        }
    }

    fn paint(&self, ui: &Ui, field: &effect::Field, colors: Colors, blur: bool, progress: f32) {
        let stage = |start: f32| ((progress - start) / 0.15).clamp(0., 1.);
        let layer = |fade: f32| {
            let mut painter = ui.painter().clone();
            painter.multiply_opacity(1. - fade);
            painter
        };
        let draw = |galley: Arc<Galley>, center: Pos2, fade: f32| {
            if fade >= 1. {
                return;
            }
            let mut shape = Shape::galley(
                center - galley.rect.center().to_vec2(),
                galley,
                colors.on_background,
            );
            let scaling = 1. - 0.05 * fade;
            shape.transform(TSTransform {
                scaling,
                translation: center.to_vec2() * (1. - scaling),
            });
            layer(fade).add(shape);
        };
        let fade = stage(0.35);
        brand::paint(&layer(fade), self.logo, 1. - 0.05 * fade);
        if stage(0.20) < 1. {
            let mut text = self.title.clone();
            let origin = self.title_center - text.rect.center().to_vec2();
            for row in &mut Arc::make_mut(&mut text).rows {
                let offset = origin + row.pos.to_vec2();
                for vertex in &mut Arc::make_mut(&mut row.row).visuals.mesh.vertices {
                    vertex.color = if blur {
                        // DstIn multiplies the blurred backdrop by the
                        // glyph's actual alpha, including the dark theme.
                        field
                            .ink(
                                offset + vertex.pos.to_vec2(),
                                self.bounds,
                                ui.pixels_per_point(),
                                colors.surface,
                                1. - progress,
                            )
                            .gamma_multiply_u8(colors.on_background.a())
                    } else {
                        colors.on_background
                    };
                }
            }
            draw(text, self.title_center, stage(0.20));
        }
        draw(self.version.clone(), self.version_center, stage(0.05));
    }

    fn top_bar(&self, ui: &Ui, progress: f32, colors: Colors, blur: bool) {
        let show = progress >= 0.45;
        let alpha = if ui.style().animation_time > 0. {
            ui.ctx()
                .animate_bool_with_time(ui.id().with("about.title"), show, 0.2)
        } else if show {
            1.
        } else {
            0.
        };
        if progress >= 1. {
            if blur {
                let screen = ui.ctx().screen_rect();
                let uv = Rect::from_min_max(
                    ((self.bar.min - screen.min) / screen.size()).to_pos2(),
                    ((self.bar.max - screen.min) / screen.size()).to_pos2(),
                );
                ui.painter().image(
                    egui::TextureId::User(u64::MAX - 1),
                    self.bar,
                    uv,
                    Color32::WHITE,
                );
            } else {
                ui.painter().rect_filled(self.bar, 0., colors.surface);
            }
        }
        if alpha > 0. {
            ui.painter().text(
                self.bar_center,
                Align2::CENTER_CENTER,
                "About",
                TextStyle::new(20.).medium().font_id(ui),
                colors.on_surface.gamma_multiply(alpha),
            );
        }
    }
}

impl Settings {
    pub(super) fn about(&mut self, ui: &mut Ui) -> Option<String> {
        let colors = Colors::of(ui);
        let header = Header::measure(ui, self.about_inset, colors);
        let progress = ((header.bounds.top() - ui.cursor().top()) / header.spacer).clamp(0., 1.);
        let state = &mut self.about_state;
        let phase = state.clock.sample(ui, state.dynamic, progress < 1.);
        let field = effect::Field::new(
            state.variant == 1,
            self.wide,
            colors.dark,
            state.full,
            header.bounds.size(),
            phase,
        );
        field.paint(ui, header.bounds, 1. - progress, colors.surface);
        header.paint(ui, &field, colors, self.blur, progress);

        ui.add_space(header.bar.height());
        ui.scope(|ui| {
            let mut body = header.bounds;
            body.min.y = header.bar.bottom();
            ui.shrink_clip_rect(body);
            let (rect, hit) =
                ui.allocate_exact_size(vec2(ui.available_width(), header.spacer), Sense::click());
            hit.widget_info(|| {
                WidgetInfo::labeled(WidgetType::Button, hit.enabled(), "Background Effect")
            });
            if hit.has_focus() {
                ui.painter().rect_stroke(
                    rect.shrink(4.),
                    16.,
                    (1.5, colors.primary),
                    egui::StrokeKind::Inside,
                );
            }
            if hit.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                state.sheet = true;
            }
            // LazyColumn's final item fills at least the viewport below the
            // top bar. Even a tall desktop window can collapse the whole logo.
            ui.scope(|ui| {
                ui.set_min_height(body.height().max(0.));
                glass_group(ui, |ui| {
                    for (name, site, url) in [
                        ("View Source", "GitHub", REPOSITORY),
                        ("Join Group", "Telegram", "https://t.me/YuKongA13579"),
                    ] {
                        if link(ui, name, site).on_hover_text(url).clicked() {
                            ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                        }
                    }
                });
                glass_group(ui, |ui| {
                    if link(ui, "License", "GPL-3.0-only").clicked() {
                        self.license = true;
                    }
                    if link(ui, "Third Party Licenses", "").clicked() {
                        self.sub = 3;
                    }
                });
            });
        });
        header.top_bar(ui, progress, colors, self.blur);
        state.overlays(ui, self.blur, &mut self.license);
        None
    }
}

fn link(ui: &mut Ui, name: &str, value: &str) -> Response {
    let tint = Colors::of(ui).on_surface_variant_actions;
    let response = ArrowPreference::new(name)
        .show(ui, |ui| {
            if !value.is_empty() {
                ui.add(Text::new(value).font_size(14.).color(tint).max_lines(1));
            }
        })
        .response;
    if response.gained_focus() {
        response.scroll_to_me(Some(Align::Center));
    }
    response
}

impl About {
    pub(super) fn pause(&mut self) {
        self.clock.pause();
    }

    fn overlays(&mut self, ui: &Ui, blur: bool, license: &mut bool) {
        let ctx = ui.ctx();
        let mouse_back = ctx.current_pass_index() == 0
            && ctx.input(|i| i.pointer.button_pressed(PointerButton::Extra1));
        if (self.sheet || *license)
            && !egui::Popup::is_any_open(ctx)
            && (mouse_back || ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::BrowserBack)))
        {
            self.sheet = false;
            *license = false;
        }
        let mut panel = GlassBottomSheet::new(ui.id().with("about.effect"))
            .title("Background Effect")
            .inside_margin(Vec2::ZERO);
        if blur {
            panel = panel.backdrop_texture(crate::gpu::OVERLAY_GLASS);
        }
        panel.show(ctx, &mut self.sheet, |ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            glass_group(ui, |ui| {
                let mut variant = GlassDropdownPreference::new(
                    "Effect Variant",
                    &mut self.variant,
                    &["OS2", "OS3"],
                );
                if blur {
                    variant = variant.backdrop_texture(crate::gpu::OVERLAY_GLASS);
                }
                let menu = variant.show(ui);
                if mouse_back && menu.expanded {
                    egui::Popup::close_id(ctx, egui::Popup::default_response_id(&menu.response));
                    menu.response.request_focus();
                    ctx.request_repaint();
                }
                ui.add(SwitchPreference::new(
                    "Dynamic Background",
                    &mut self.dynamic,
                ));
                ui.add(SwitchPreference::new(
                    "Full Screen Background",
                    &mut self.full,
                ));
            });
            ui.add_space(4.);
        });
        Dialog::new("GNU GPL v3.0")
            .id(ui.id().with("about.license"))
            .show_open(ctx, license, |ui| {
                if ui
                    .add(Button::new("Close").width(ui.available_width()))
                    .clicked()
                {
                    ui.close();
                }
                ui.add_space(12.);
                ui.add(
                    egui::Label::new(include_str!("../../../LICENSE"))
                        .wrap()
                        .selectable(true),
                );
            });
    }
}
