// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from AboutPage.kt and BgEffectBackground.kt (Apache-2.0).

pub(crate) mod effect;
mod presets;
#[cfg(test)]
mod tests;

use super::{REPOSITORY, Settings, brand, glass_group};
use egui::{
    Align, Color32, CursorIcon, Galley, Pos2, Rect, Response, Sense, Shape, Ui, Vec2, WidgetInfo,
    WidgetType, emath::TSTransform, pos2, vec2,
};
use miuix::{
    ArrowPreference, Button, Colors, Dialog, GlassBottomSheet, GlassDropdownPreference,
    GlassTopAppBar, SwitchPreference,
    typography::{self, TextStyle},
};
use std::sync::Arc;

const NAME: &str = "Miuix for Rust";
const VERSION: &str = concat!("v", env!("CARGO_PKG_VERSION"));
const TILE: f32 = 88.;

pub(super) struct About {
    pub(super) sheet: bool,
    pub(super) variant: usize,
    pub(super) dynamic: bool,
    pub(super) full: bool,
    background: Option<Rect>,
    obstruction: Option<f32>,
    clock: effect::Clock,
    palette: effect::PaletteCycle,
}

impl Default for About {
    fn default() -> Self {
        Self {
            sheet: false,
            variant: 1,
            dynamic: true,
            full: true,
            background: None,
            obstruction: None,
            clock: effect::Clock::default(),
            palette: effect::PaletteCycle::default(),
        }
    }
}

struct Header {
    bounds: Rect,
    background: Rect,
    bar: Rect,
    inset: f32,
    logo: Pos2,
    title: Arc<Galley>,
    title_center: Pos2,
    version: Arc<Galley>,
    version_center: Pos2,
    spacer: f32,
}

impl Header {
    fn measure(ui: &Ui, inset: f32, colors: Colors, background: Option<Rect>) -> Self {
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
        // BgEffectBackground fills the host behind an overlay rail. Only the
        // foreground content consumes pageContentPadding. Keep the original
        // clip for a partially visible page during horizontal navigation.
        let visible = bounds.shrink(0.5 / ppp);
        let background = background
            .filter(|area| area.contains_rect(visible) && ui.clip_rect().contains_rect(visible))
            .unwrap_or(bounds);
        let dp = |v: f32| (v * ppp).round() / ppp;
        let inset = dp(inset);
        let mut bar = bounds;
        bar.max.y = bar.top() + Settings::about_bar_height(ui, inset);

        // Android measures ascent and descent in whole physical pixels.
        // Keep the label's baseline and wrapped line count together, instead
        // of including the extra font padding of the desktop MiSans files.
        let label = |name: &str, style: TextStyle, color: Color32, top: f32| {
            let line = style.line_height_for(ui);
            let baseline = line * 0.5 + style.font_size * 0.365;
            let ascent = (baseline * ppp).ceil() / ppp;
            let descent = ((line - baseline) * ppp).ceil() / ppp;
            let mut job = style.layout_job(ui, name, color, bounds.width().max(1.));
            job.halign = Align::Center;
            let desktop = typography::uses_platform_metrics(ui);
            if !desktop {
                for section in &mut job.sections {
                    section.format.line_height = Some(ascent + descent);
                }
            }
            let text = ui.painter().layout_job(job);
            let offset = if desktop {
                style.galley_offset(ui, &text).y
            } else {
                text.rows
                    .first()
                    .and_then(|row| row.glyphs.first())
                    .map_or(0., |g| ascent - g.pos.y)
            };
            let center = pos2(bounds.center().x, top + text.size().y * 0.5 + offset);
            (text, center)
        };
        // AboutContent adds both offsets to the same PaddingValues. Compose
        // rounds the combined padding only once, even at fractional density.
        // Column centers the tile at an integer pixel before the scroll
        // layer scales it. An odd spare pixel goes to the left.
        let free_px = (bar.width() * ppp).round() - (TILE * ppp).round();
        let logo = pos2(
            dp(bar.left()) + (free_px * 0.5).round() / ppp + dp(TILE) * 0.5,
            bar.bottom() + dp(40. + 52.) + dp(TILE) * 0.5,
        );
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
            background,
            bar,
            inset,
            logo,
            title_center,
            version_center,
            title,
            version,
            spacer,
        }
    }

    fn progress(&self, ui: &Ui) -> f32 {
        // LazyList's visible-item offset and size are both in physical pixels.
        let ppp = ui.pixels_per_point();
        let offset = ((self.bounds.top() - ui.cursor().top()) * ppp).round();
        (offset / (self.spacer * ppp).round().max(1.)).clamp(0., 1.)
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
        brand::paint(
            &layer(fade),
            self.logo,
            1. - 0.05 * fade,
            miuix::Squircle::of(ui),
        );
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
                                self.background,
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

    fn top_bar(
        &self,
        ui: &mut Ui,
        progress: f32,
        colors: Colors,
        glass: bool,
        blur: bool,
        obstruction: Option<f32>,
    ) {
        let show = progress >= 0.45;
        let alpha = if ui.style().animation_time > 0. {
            ui.ctx().animate_bool_with_time_and_easing(
                ui.id().with("about.title"),
                show,
                0.2,
                miuix::fast_out_slow_in,
            )
        } else if show {
            1.
        } else {
            0.
        };
        // AdaptiveTopAppBar uses the glass band's scroll mask immediately.
        // The classic BlurredBar waits until the spacer has left the viewport.
        if glass {
            let mut chrome = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt("about.pinned")
                    .max_rect(self.bar),
            );
            let mut bar = GlassTopAppBar::new("About")
                .top_inset(self.inset)
                .expandable(false)
                .is_content_scrolled(progress > 0.)
                .title_alpha(alpha);
            if let Some(start) = obstruction {
                bar = bar.center_obstruction_start(start);
            }
            let bar = crate::routes::header::glass_material(bar, blur);
            // PrimaryHeader owns the real button above the scroll view. Its
            // slot still contributes to alignment beside a collapsed rail.
            bar.show(
                &mut chrome,
                |nav| nav.set_min_width(GlassTopAppBar::BUTTON_SIZE),
                |_| {},
            );
            return;
        }
        if progress >= 1. {
            if blur {
                let screen = ui.ctx().screen_rect();
                let uv = Rect::from_min_max(
                    ((self.bar.min - screen.min) / screen.size()).to_pos2(),
                    ((self.bar.max - screen.min) / screen.size()).to_pos2(),
                );
                ui.painter()
                    .image(crate::gpu::NAV_BLUR, self.bar, uv, Color32::WHITE);
                ui.painter()
                    .rect_filled(self.bar, 0., colors.surface.gamma_multiply(0.8));
            } else {
                ui.painter().rect_filled(self.bar, 0., colors.surface);
            }
        }
        if alpha > 0. {
            let style = TextStyle::new(20.).medium();
            // TopAppBarLayout reserves the back button and 12 dp on each
            // occupied edge. If the capsule leaves <48 dp it hides the title.
            let leading = 16. + 40. + 12.;
            let limit = obstruction.map_or(self.bar.width() - 26., |start| start - 12.);
            if limit - leading < 48. {
                return;
            }
            let mut job = style.layout_job(
                ui,
                "About",
                colors.on_surface.gamma_multiply(alpha),
                limit - leading,
            );
            job.wrap.max_rows = 1;
            let title = ui.painter().layout_job(job);
            let mut center = self.bar.center_top() + vec2(0., self.inset + 26.);
            if obstruction.is_some() || center.x - title.size().x * 0.5 < self.bar.left() + leading
            {
                center.x = self.bar.left() + leading + title.size().x * 0.5;
            }
            let origin = center - title.rect.center().to_vec2() + style.galley_offset(ui, &title);
            ui.painter().galley(origin, title, colors.on_surface);
        }
    }
}

impl Settings {
    /// Supply the usable viewport before applying the glass rail's gutter.
    /// A regular side panel owns its area and uses the default content bounds.
    pub(crate) fn set_about_background(&mut self, bounds: Option<Rect>) {
        self.about_state.background = bounds;
    }

    pub(crate) fn set_about_chrome(&mut self, obstruction: Option<f32>) {
        self.about_state.obstruction = obstruction;
    }

    pub(crate) fn about_bar_height(ui: &Ui, inset: f32) -> f32 {
        let ppp = ui.pixels_per_point();
        let dp = |v: f32| (v * ppp).round() / ppp;
        // Both bar styles use TopAppBarLayout's 52 dp row plus 4 dp below.
        dp(inset) + dp(52.) + dp(4.)
    }

    pub(super) fn about(&mut self, ui: &mut Ui) -> Option<String> {
        let colors = Colors::of(ui);
        let header = Header::measure(ui, self.about_inset, colors, self.about_state.background);
        let progress = header.progress(ui);
        let state = &mut self.about_state;
        let os3 = state.variant == 1;
        let playing = state.dynamic && ui.style().animation_time > 0.;
        let phase = state.clock.sample(ui, playing, progress < 1., os3);
        let preset = presets::get(os3, self.wide, colors.dark);
        let palette = state
            .palette
            .sample(phase, playing, preset, (self.wide, colors.dark));
        let field = effect::Field::with_colors(
            preset,
            colors.dark,
            state.full,
            // Match the physical raster extent used by Background::paint.
            // A fractional scale can leave the logical bounds off by a
            // fraction of a pixel after egui rounds its layout.
            (header.background.size() * ui.pixels_per_point()).round(),
            phase,
            palette,
        );
        // Paint one field before the logo, preferences and sidebar, so the
        // glass samples the same frame and coordinate space as the title.
        let clip = ui.clip_rect();
        if header.background != header.bounds {
            ui.set_clip_rect(header.background);
        }
        field.paint(ui, header.background, 1. - progress, colors.surface);
        ui.set_clip_rect(clip);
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
                    if super::navigation::link(
                        ui,
                        self.transition_style,
                        3,
                        &mut self.pending,
                        |ui| link(ui, "Third Party Licenses", ""),
                    ) {
                        self.sub = 3;
                    }
                });
            });
        });
        header.top_bar(
            ui,
            progress,
            colors,
            self.glass_top,
            self.blur,
            state.obstruction,
        );
        state.overlays(ui, self.blur, &mut self.license);
        None
    }
}

fn link(ui: &mut Ui, name: &str, value: &str) -> Response {
    // The value inherits body2 and can wrap within the measured end slot.
    let response = ui.add(ArrowPreference::new(name).value_text(value));
    if response.gained_focus() {
        response.scroll_to_me(Some(Align::Center));
    }
    response
}

impl About {
    pub(super) fn pause(&mut self) {
        self.clock.pause();
        self.palette.pause();
    }

    fn overlays(&mut self, ui: &Ui, blur: bool, license: &mut bool) {
        let ctx = ui.ctx();
        // The picker, sheet and dialog arbitrate Back in stack order. A
        // second page-level handler would also close the sheet on key repeat.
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
                variant.show(ui);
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
