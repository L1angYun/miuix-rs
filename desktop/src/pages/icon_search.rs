// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from IconPage.kt's search overlay and legacy results.

use super::{Pages, icon_catalog, inset};
use egui::{Context, ScrollArea, TextEdit, TextureId, Ui};
use miuix::{Card, GlassSearchOverlay, Icon, Palette, Preference, Symbol};

const SUGGESTIONS: [&str; 3] = ["Alarm", "Search", "Settings"];

impl Pages {
    pub(super) fn reset_query(&mut self) {
        self.query.clear();
        self.last_query.clear();
        self.matches.clear();
        self.search_offset = 0.;
    }

    pub(super) fn take_search_target(&mut self, ctx: &Context, overlay: bool) -> Option<Symbol> {
        if overlay || self.pending_icon.is_none() {
            return None;
        }
        let wait = self.jump_after - ctx.input(|i| i.time);
        if wait > 0. && ctx.style().animation_time > 0. {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(wait));
            return None;
        }
        self.pending_icon.take()
    }

    pub(super) fn search_page_alpha(&self, ctx: &Context) -> f32 {
        if self.glass_top {
            GlassSearchOverlay::new("icon.search")
                .page_transition(ctx)
                .0
        } else {
            1.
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
        let (bounds, inset) = self.search_pager.area(screen);
        let overlay = GlassSearchOverlay::new("icon.search")
            .label("Search icons")
            .top_inset(inset)
            .horizontal_insets(
                bounds.left() - screen.left(),
                screen.right() - bounds.right(),
            )
            .scroll_offset(self.search_offset)
            .scroll_material_threshold(GlassSearchOverlay::VERTICAL_PADDING + 4.)
            .backdrop_texture(crate::gpu::OVERLAY_GLASS)
            .progressive_texture(TextureId::User(u64::MAX - 3))
            .foreground_texture(TextureId::User(u64::MAX - 4))
            .blur_enabled(self.blur_icons);
        let top = overlay.content_top();
        let mut open = self.searching;
        let mut query = std::mem::take(&mut self.query);
        let result = overlay.show(ctx, &mut open, &mut query, |ui, text| {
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
        // The overlay lays out results before editing its floating field.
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
        let mut scroll = ScrollArea::vertical()
            .id_salt("icon.results")
            .auto_shrink([false, false]);
        if query != self.last_query {
            self.last_query = query.to_owned();
            self.matches = icon_catalog::search(query);
            scroll = scroll.vertical_scroll_offset(0.);
        }
        let result = scroll.show(ui, |ui| {
            let mut suggestion = None;
            ui.spacing_mut().item_spacing.y = 0.;
            ui.add_space(top);
            if self.glass_top && query.trim().is_empty() {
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
        self.search_offset = result.state.offset.y;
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
