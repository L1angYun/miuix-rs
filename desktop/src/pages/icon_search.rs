// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from IconPage.kt's search overlay and legacy results.

use super::{Pages, icon_catalog, inset};
use egui::{Context, ScrollArea, TextEdit, TextureId, Ui};
use miuix::{Card, GlassSearchOverlay, Icon, Palette, Preference, Symbol};

const SUGGESTIONS: [&str; 3] = ["Alarm", "Search", "Settings"];
const MATERIAL_THRESHOLD: f32 = GlassSearchOverlay::VERTICAL_PADDING + 4.;
const RESULTS_ID: &str = "icon.results";

// The blur samples the entire results viewport. Its texture mesh limits the
// top-to-bottom gradient to the search band, including any rail clearance.
pub(crate) fn header_capture(ui: &Ui, texture: TextureId) -> egui::PaintCallback {
    egui::PaintCallback {
        rect: ui.max_rect().intersect(ui.clip_rect()),
        callback: std::sync::Arc::new(crate::effects::Preview {
            config: crate::effects::Config {
                radius: GlassSearchOverlay::PROGRESSIVE_BLUR_RADIUS,
                direction: 0,
                ..Default::default()
            },
            blend: 0,
            dark: ui.visuals().dark_mode,
            texture,
        }),
    }
}

/// The app-bar spring runs alongside the grid's scroll-to-item animation.
#[derive(Clone, Copy)]
pub(super) struct HeaderJump {
    start: f64,
    from: Option<f32>,
}

impl Pages {
    pub(super) fn reset_query(&mut self) {
        self.query.clear();
        self.last_query.clear();
        self.matches.clear();
        self.search_offset = 0.;
    }

    pub(super) fn take_search_target(&mut self, ctx: &Context, overlay: bool) -> Option<Symbol> {
        if self.searching {
            self.icon_jump = None;
        }
        if overlay || self.pending_icon.is_none() {
            return None;
        }
        let now = ctx.input(|i| i.time);
        let wait = self.jump_after - now;
        // IconPage uses a coroutine delay independent of the animation scale.
        if wait > 0. {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(wait));
            return None;
        }
        self.icon_jump = Some(HeaderJump {
            start: now,
            from: None,
        });
        self.pending_icon.take()
    }

    /// Keep the title's short snap independent of a long animated grid jump.
    /// The owner still feeds the actual scroll offset back to its ScrollArea.
    pub(crate) fn icon_jump_header(
        &mut self,
        ui: &Ui,
        offset: f32,
        travel: f32,
        grid: &egui::scroll_area::ScrollAreaOutput<bool>,
    ) -> f32 {
        let Some(jump) = &mut self.icon_jump else {
            return offset;
        };
        if travel <= 0. || grid.inner || grid.state.velocity().y != 0. {
            self.icon_jump = None;
            return offset;
        }
        // PrimaryHeader also reserves space for the title on a short list.
        // That extra travel alone does not make the grid scrollable.
        if grid.content_size.y <= grid.inner_rect.height() + travel {
            self.icon_jump = None;
            return 0.;
        }
        let from = *jump.from.get_or_insert((offset / travel).clamp(0., 1.));
        // MiuixScrollBehavior.snapAnimationSpec is critically damped, k=2500.
        let t = 50. * (ui.input(|i| i.time) - jump.start).max(0.) as f32;
        let remaining = travel * (1. - from) * (1. + t) * (-t).exp();
        if ui.style().animation_time <= 0. || remaining * ui.pixels_per_point() < 0.01 {
            // ScrollArea may apply the request a frame after the header snaps.
            if t == 0. && grid.state.offset.y <= 0. {
                ui.ctx().request_repaint();
                return travel;
            }
            self.icon_jump = None;
            if grid.state.offset.y <= 0. {
                return 0.;
            }
            return offset.max(travel);
        }
        ui.ctx().request_repaint();
        travel - remaining
    }

    pub(super) fn search_page_alpha(&self, ctx: &Context) -> f32 {
        self.icon_header_transition(ctx).0
    }

    // Sample the same transition as the grid after the search layer has
    // processed this frame's input, including an interrupted dismissal.
    pub(crate) fn icon_header_transition(&self, ctx: &Context) -> (f32, f32, f32) {
        if self.glass_top {
            GlassSearchOverlay::new("icon.search")
                .blur_enabled(self.blur_icons)
                .page_transition(ctx)
        } else {
            (1., 1., 0.)
        }
    }

    /// Retain the full grid while either search layer enters or exits.
    pub(super) fn show_icon_search(&mut self, ctx: &Context) -> bool {
        let overlay = if self.glass_top {
            self.glass_search(ctx)
        } else {
            self.plain_search(ctx)
        };
        if !overlay && !self.searching {
            self.reset_query();
        }
        overlay
    }

    fn glass_search(&mut self, ctx: &Context) -> bool {
        let screen = ctx.screen_rect();
        let (bounds, safe_top, search_top) = self.search_pager.area(screen);
        let previous_offset = self.search_offset;
        let overlay = GlassSearchOverlay::new("icon.search")
            .label("Search icons")
            .top_inset(safe_top)
            .search_top_padding(search_top)
            .horizontal_insets(
                bounds.left() - screen.left(),
                screen.right() - bounds.right(),
            )
            .scroll_offset(previous_offset)
            .scroll_material_threshold(MATERIAL_THRESHOLD)
            .backdrop_texture(crate::gpu::OVERLAY_GLASS)
            .progressive_texture(TextureId::User(u64::MAX - 3))
            .progressive_capture(header_capture)
            .foreground_filter(crate::gpu::popup_filter)
            .blur_enabled(self.blur_icons);
        let top = overlay.content_top();
        let mut open = self.searching;
        let mut query = std::mem::take(&mut self.query);
        let result = overlay.show(ctx, &mut open, &mut query, |ui, text| {
            self.search_pager.layer = Some((ctx.cumulative_pass_nr(), ui.layer_id()));
            if super::keyboard_back(ui) {
                ui.close();
            }
            let area = bounds.intersect(ui.max_rect());
            let mut results = ui.new_child(egui::UiBuilder::new().max_rect(area));
            results.shrink_clip_rect(area);
            self.search_results(&mut results, text, top)
        });
        self.searching = open;
        self.query = query;
        let Some(response) = result else {
            return false;
        };
        // TextEdit and ScrollArea resolve the live offset after the header.
        // Repaint this pass only when one of the header's two targets changes.
        let material = |offset: f32| {
            (
                offset * ctx.pixels_per_point() > 0.5,
                self.blur_icons && offset > MATERIAL_THRESHOLD,
            )
        };
        if open && material(previous_offset) != material(self.search_offset) {
            ctx.request_discard("Apply the current icon result offset to the search header");
            if !ctx.will_discard() {
                ctx.request_repaint();
            }
        }
        if let Some(word) = response.inner
            && self.searching
        {
            self.query = word.to_owned();
            let id = response.field.id;
            let mut state = TextEdit::load_state(ctx, id).unwrap_or_default();
            state
                .cursor
                .set_char_range(Some(egui::text::CCursorRange::one(
                    egui::text::CCursor::new(word.chars().count()),
                )));
            TextEdit::store_state(ctx, id, state);
            response.field.request_focus();
        }
        if self.searching && self.last_query != self.query {
            ctx.request_repaint();
        }
        true
    }

    pub(super) fn search_results(
        &mut self,
        ui: &mut Ui,
        query: &str,
        top: f32,
    ) -> Option<&'static str> {
        if query != self.last_query {
            query.clone_into(&mut self.last_query);
            self.matches = icon_catalog::search(query);
            // Replacing the search list cancels a previous fling or scroll
            // animation as well as returning to the first result.
            let id = ui.make_persistent_id(egui::Id::new(RESULTS_ID));
            egui::scroll_area::State::default().store(ui.ctx(), id);
        }
        let suggestions = self.glass_top && query.trim().is_empty();
        let empty = !suggestions && self.matches.is_empty();
        let scroll = ScrollArea::vertical()
            .id_salt(RESULTS_ID)
            .auto_shrink([false, false]);
        let result = scroll.show(ui, |ui| {
            let mut suggestion = None;
            ui.spacing_mut().item_spacing.y = 0.;
            ui.add_space(top);
            if suggestions {
                for title in SUGGESTIONS {
                    if row(ui, title, None, self.weight) {
                        suggestion = Some(title);
                    }
                }
            } else {
                for &icon in &self.matches {
                    if row(ui, icon.name(), Some(icon), self.weight) {
                        self.pending_icon = Some(icon);
                        // IconPage delays the jump for 400ms to let search leave.
                        self.jump_after = ui.input(|i| i.time) + 0.4;
                        ui.close();
                    }
                }
            }
            ui.add_space(100.);
            suggestion
        });
        // Header and bottom insets alone may exceed a very short viewport.
        self.search_offset = if empty { 0. } else { result.state.offset.y };
        result.inner
    }
}

fn row(ui: &mut Ui, title: &'static str, icon: Option<Symbol>, weight: f32) -> bool {
    let mut clicked = false;
    ui.add_space(4.);
    inset(ui, |ui| {
        Card::new().show(ui, |ui| {
            let mut row = Preference::new(title).clickable();
            if let Some(symbol) = icon {
                row = row.start_action(move |ui| {
                    let tint = symbol
                        .default_color()
                        .unwrap_or(Palette::of(ui).on_background);
                    ui.add(
                        Icon::new(symbol)
                            .size(24.)
                            .weight(weight)
                            .tint(tint)
                            .content_description(title),
                    );
                });
            }
            clicked = row.show(ui, |_| ()).response.clicked();
        });
    });
    ui.add_space(4.);
    clicked
}
