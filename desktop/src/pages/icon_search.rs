// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from IconPage.kt's search overlay and legacy results.

use super::{Pages, icon_catalog, inset};
use egui::{
    Context, Id, ScrollArea, TextEdit, TextureId, Ui,
    emath::GuiRounding,
    epaint::{TextureAtlas, mutex::Mutex},
};
use miuix::{Card, GlassSearchOverlay, Palette, Preference, Symbol};
use std::sync::{Arc, Weak};

const SUGGESTIONS: [&str; 3] = ["Alarm", "Search", "Settings"];
const MATERIAL_THRESHOLD: f32 = GlassSearchOverlay::VERTICAL_PADDING + 4.;
const RESULTS_ID: &str = "icon.results";
const RESULT_PADDING: f32 = 4.;

/// Unlike the icon grid, BasicComponent titles can wrap. Reserve one line
/// for unvisited rows and retain actual heights only for this result list.
/// Offsets allow a scrollbar jump without laying out the preceding titles.
#[derive(Default)]
pub(super) struct ResultRows {
    active_frame: Option<u64>,
    filter: icon_catalog::Filter,
    has_keyword: bool,
    scroll: Option<Id>,
    block_press: bool,
    block_wheel_tail: bool,
    atlas: Weak<Mutex<TextureAtlas>>,
    metrics: Option<(f32, f32, bool, miuix::typography::TextStyle)>,
    offsets: Vec<f32>,
}

impl ResultRows {
    fn prepare(&mut self, ui: &Ui, count: usize) {
        let density = ui.pixels_per_point();
        let native = miuix::typography::uses_platform_metrics(ui);
        let styles = miuix::typography::TextStyles::of(ui);
        let title = miuix::typography::TextStyle {
            font_size: styles.headline1.font_size,
            ..styles.main
        }
        .medium();
        let metrics = (ui.available_width(), density, native, title);
        // A replacement face can change wrapping without changing the text
        // style. Offscreen rows won't be measured again until scrolled into view.
        let atlas = ui.fonts(|fonts| fonts.texture_atlas());
        if self.metrics == Some(metrics)
            && self.offsets.len() == count + 1
            && std::ptr::eq(self.atlas.as_ptr(), Arc::as_ptr(&atlas))
        {
            return;
        }
        let dp = |v: f32| {
            if native {
                (v * density).round() / density
            } else {
                v
            }
        };
        let line = dp(title.line_height_for(ui)).max(dp(24.));
        let height = (2. * dp(16.) + line).max(dp(56.)).round_ui() + 2. * RESULT_PADDING;
        self.offsets.clear();
        self.offsets.extend((0..=count).map(|i| i as f32 * height));
        self.atlas = Arc::downgrade(&atlas);
        self.metrics = Some(metrics);
    }

    fn show(&mut self, ui: &mut Ui, count: usize, mut render: impl FnMut(&mut Ui, usize)) {
        self.prepare(ui, count);
        let clip = ui.clip_rect();
        if !clip.is_positive() || ui.opacity() == 0. {
            ui.add_space(self.offsets[count]);
            return;
        }
        let origin = ui.cursor().top();
        // The offsets include both 4 dp gaps. A gap alone must not keep a
        // clipped result in the tab order or accept Enter on an invisible row.
        let first = self
            .offsets
            .partition_point(|&y| y <= clip.top() - origin + RESULT_PADDING)
            .saturating_sub(1);
        ui.add_space(self.offsets[first]);
        // One push_id per row, even when the leading rows are virtualized.
        ui.skip_ahead_auto_ids(first);
        let mut end = first;
        let mut delta = 0.;
        while end < count && ui.cursor().top() + RESULT_PADDING < clip.bottom() {
            let top = ui.cursor().top();
            render(ui, end);
            let height = (ui.cursor().top() - top).round_ui();
            let bottom = self.offsets[end] + height;
            end += 1;
            delta = bottom - self.offsets[end];
            self.offsets[end] = bottom;
        }
        if delta != 0. {
            for offset in &mut self.offsets[end + 1..] {
                *offset += delta;
            }
        }
        ui.add_space(self.offsets[count] - self.offsets[end]);
    }
}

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
        self.query = String::new();
        self.last_query = String::new();
        self.matches = Vec::new();
        self.search_rows = ResultRows::default();
        self.search_offset = 0.;
    }

    /// IconPage's remembered editor and delayed jump leave composition together.
    pub(super) fn dispose_icon_search(&mut self) {
        self.searching = false;
        self.reset_query();
        self.search_pager = Default::default();
        self.pending_icon = None;
        self.jump_after = 0.;
        self.icon_jump = None;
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

    // AppPager retains one neighbor. Only an actual eviction drops
    // active_frame and the editor's query together.
    fn resuming_search(&self, ctx: &Context) -> bool {
        self.searching
            && self
                .search_rows
                .active_frame
                .is_some_and(|frame| ctx.cumulative_frame_nr().wrapping_sub(frame) > 1)
    }

    // Sample the same transition as the grid after the search layer has
    // processed this frame's input, including an interrupted dismissal.
    pub(crate) fn icon_header_transition(&self, ctx: &Context) -> (f32, f32, f32) {
        if self.glass_top {
            GlassSearchOverlay::new("icon.search")
                .retain_session(self.resuming_search(ctx))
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
            self.plain_search(ctx, self.resuming_search(ctx))
        };
        if overlay {
            self.search_rows.active_frame = Some(ctx.cumulative_frame_nr());
        } else if !self.searching && self.search_rows.active_frame.is_some() {
            // Even a cleared query can still own the last search's buffers.
            self.reset_query();
        }
        overlay
    }

    fn glass_search(&mut self, ctx: &Context) -> bool {
        let screen = ctx.screen_rect();
        let (bounds, safe_top, search_top) = self.search_pager.area(screen);
        let previous_offset = self.search_offset;
        let overlay = GlassSearchOverlay::new("icon.search")
            .retain_session(self.resuming_search(ctx))
            .label("Search icons")
            .top_inset(safe_top)
            .search_top_padding(search_top)
            .horizontal_insets(
                bounds.left() - screen.left(),
                screen.right() - bounds.right(),
            )
            .scroll_offset(previous_offset)
            .scroll_material_threshold(MATERIAL_THRESHOLD)
            .backdrop_texture(crate::gpu::SEARCH_GLASS)
            .backdrop_capture(crate::gpu::search_capture)
            .progressive_texture(TextureId::User(u64::MAX - 3))
            .progressive_capture(header_capture)
            .foreground_filter(crate::gpu::popup_filter)
            .blur_enabled(self.blur_icons);
        let top = overlay.content_top();
        let mut open = self.searching;
        let mut query = std::mem::take(&mut self.query);
        let result = overlay.show(ctx, &mut open, &mut query, |ui, text| {
            self.search_pager.layer = Some((ctx.cumulative_pass_nr(), ui.layer_id()));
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
        // Suggestion and Clear clicks arrive after TextEdit laid out the old
        // value. Rebuild the editor, IME bounds and results together on release.
        // Scroll alone only needs another pass when a header target changes.
        let material = |offset: f32| {
            (
                offset * ctx.pixels_per_point() > 0.5,
                self.blur_icons && offset > MATERIAL_THRESHOLD,
            )
        };
        if open
            && (response.inner.is_some()
                || response.clear.as_ref().is_some_and(egui::Response::clicked)
                || material(previous_offset) != material(self.search_offset))
        {
            ctx.request_discard("Synchronize icon search results and editor");
            if !ctx.will_discard() {
                ctx.request_repaint();
            }
        }
        if open && let Some(word) = response.inner {
            word.clone_into(&mut self.query);
            // The replacement list starts at zero. Let the retry draw its
            // header at that offset without requesting a third layout pass.
            self.search_offset = 0.;
            let id = response.field.id;
            let mut state = TextEdit::load_state(ctx, id).unwrap_or_default();
            state
                .cursor
                .set_char_range(Some(egui::text::CCursorRange::one(
                    egui::text::CCursor::new(self.query.chars().count()),
                )));
            TextEdit::store_state(ctx, id, state);
            response.field.request_focus();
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
            // IconPage scrolls to the top on every edit, but ranking ignores
            // surrounding whitespace and the case of ASCII icon names.
            let keyword = query.trim();
            if !keyword.eq_ignore_ascii_case(self.last_query.trim()) {
                self.search_rows
                    .filter
                    .search_into(keyword, &mut self.matches);
                self.search_rows.offsets.clear();
            }
            self.search_rows.has_keyword = !keyword.is_empty();
            query.clone_into(&mut self.last_query);
            self.search_rows.scroll = None;
            self.search_rows.block_press = false;
        }
        let suggestions = self.glass_top && !self.search_rows.has_keyword;
        let count = if suggestions {
            SUGGESTIONS.len()
        } else {
            self.matches.len()
        };
        if count == 0 {
            self.search_offset = 0.;
            return None;
        }
        let id = ui.make_persistent_id(Id::new(RESULTS_ID));
        let replaced = self.search_rows.scroll != Some(id);
        if replaced {
            // Closing and reopening with an empty query also replaces the
            // list. Forget a previous fling, pending scroll and drag target.
            egui::scroll_area::State::default().store(ui.ctx(), id);
            self.search_rows.scroll = Some(id);
            self.search_rows.block_wheel_tail = true;
        }
        // Don't transfer an in-progress press or drag to the new list.
        // Include the release frame, even after several query changes.
        let previous_press = self.search_rows.block_press;
        let blocked = replaced || previous_press;
        self.search_rows.block_press = blocked && ui.input(|i| i.pointer.any_down());
        let active = self.searching
            && ui.is_enabled()
            && ui.opacity() > 0.
            && !previous_press
            && !self.search_rows.block_press;
        let source = if !active || blocked {
            egui::scroll_area::ScrollSource::NONE
        } else {
            // Resetting ScrollArea doesn't clear the previous query's wheel
            // decay in egui's viewport. Ignore only its remaining samples,
            // leaving other controls, the thumb and new drags untouched.
            if self.search_rows.block_wheel_tail {
                self.search_rows.block_wheel_tail = ui.input(|input| {
                    input.raw_scroll_delta.y == 0.
                        && (input.smooth_scroll_delta.y != 0. || input.stable_dt == 0.)
                });
            }
            egui::scroll_area::ScrollSource {
                mouse_wheel: !self.search_rows.block_wheel_tail,
                ..egui::scroll_area::ScrollSource::ALL
            }
        };
        let scroll = ScrollArea::vertical()
            .id_salt(RESULTS_ID)
            .scroll_source(source)
            .auto_shrink([false, false]);
        let result = scroll.show(ui, |ui| {
            let mut hit = None;
            let fallback = Palette::of(ui).on_background;
            ui.spacing_mut().item_spacing.y = 0.;
            ui.add_space(miuix::typography::platform_dp(ui, top));
            self.search_rows.show(ui, count, |ui, i| {
                let (title, icon) = if suggestions {
                    (SUGGESTIONS[i], None)
                } else {
                    let symbol = self.matches[i];
                    (symbol.name(), Some(symbol))
                };
                // Text-only suggestions have no leading slot. Reusing their
                // measured height for an icon would require another layout
                // pass on selection. Keep two bounded sets of row IDs.
                if ui
                    .push_id((suggestions, i), |ui| {
                        row(ui, title, icon, self.weight, fallback, active)
                    })
                    .inner
                {
                    hit = Some(i);
                }
            });
            // IconPage applies pageBottomPadding to both result lists.
            // The rail layout can have no bottom navigation at all.
            ui.add_space(miuix::typography::platform_dp(
                ui,
                self.search_pager.result_bottom,
            ));
            hit
        });
        self.search_offset = result.state.offset.y;
        let index = result.inner?;
        if !active || blocked {
            return None;
        }
        if suggestions {
            return Some(SUGGESTIONS[index]);
        }
        self.pending_icon = Some(self.matches[index]);
        // IconPage delays the jump for 400ms to let search leave.
        self.jump_after = ui.input(|i| i.time) + 0.4;
        ui.close();
        None
    }
}

fn row(
    ui: &mut Ui,
    title: &'static str,
    icon: Option<Symbol>,
    weight: f32,
    fallback: egui::Color32,
    active: bool,
) -> bool {
    let mut clicked = false;
    ui.add_space(RESULT_PADDING);
    inset(ui, |ui| {
        Card::new().show(ui, |ui| {
            let mut row = Preference::new(title);
            if active {
                row = row.clickable();
            }
            if let Some(symbol) = icon {
                row = row.start_action(move |ui| {
                    let tint = symbol.default_color().unwrap_or(fallback);
                    // IconPage draws Symbol in a square at the current weight.
                    // An intrinsic painter would fit the regular advance first.
                    ui.add(
                        symbol
                            .widget()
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
    ui.add_space(RESULT_PADDING);
    clicked
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{CentralPanel, Frame, Pos2, RawInput, Rect, scroll_area::ScrollBarVisibility, vec2};

    #[test]
    fn results_use_the_same_square_mask_as_a_direct_symbol() {
        let ctx = Context::default();
        ctx.set_pixels_per_point(1.75);
        for (symbol, weight) in [(Symbol::Next, 330.), (Symbol::SpeedPlayback0Point5x, 700.)] {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420., 280.))),
                ..Default::default()
            };
            let out = ctx.run(input, |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    let tint = egui::Color32::BLACK;
                    row(ui, symbol.name(), Some(symbol), weight, tint, true);
                    let (_, rect) = ui.allocate_space(vec2(24., 24.));
                    symbol.paint_weighted(ui.painter(), rect, tint, weight);
                });
            });
            let masks: Vec<_> = out
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Mesh(m) if m.texture_id != TextureId::default() => {
                        Some(m.texture_id)
                    }
                    _ => None,
                })
                .collect();
            assert_eq!(masks.len(), 2);
            assert_eq!(masks[0], masks[1], "{symbol:?} at {weight}");
        }
    }

    fn pager_frame(ctx: &Context, pages: &mut Pages, position: f32) {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420., 640.))),
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            pages.retain_pager_resources(position, miuix::Colors::fixed(false));
            if position == 1. {
                pages.show_icon_search(ctx);
            }
        });
    }

    #[test]
    fn pager_retains_the_query_only_while_icons_are_within_one_neighbor() {
        for glass in [false, true] {
            let ctx = Context::default();
            ctx.style_mut(|s| s.animation_time = 0.);
            let mut pages = Pages::default();
            pages.icon_options(glass, false);
            pages.toggle_search();
            pager_frame(&ctx, &mut pages, 1.);
            pages.query.push_str("Search");
            pager_frame(&ctx, &mut pages, 1.);
            assert_eq!(pages.matches.first(), Some(&Symbol::Search));
            let matches = pages.matches.as_ptr();
            for neighbor in [0., 2., 2.99] {
                pager_frame(&ctx, &mut pages, neighbor);
                pager_frame(&ctx, &mut pages, 1.);
                assert!(pages.searching);
                assert_eq!(pages.query, "Search");
                assert_eq!(pages.matches.as_ptr(), matches);
            }
            pager_frame(&ctx, &mut pages, 3.);
            assert!(!pages.searching);
            assert_eq!(pages.query.capacity(), 0);
            assert_eq!(pages.matches.capacity(), 0);
            pager_frame(&ctx, &mut pages, 1.);
            assert!(!pages.searching && pages.query.is_empty());
            assert!(pages.search_pager.layer.is_none());

            pages.pending_icon = Some(Symbol::Search);
            pages.jump_after = 0.4;
            pager_frame(&ctx, &mut pages, 2.);
            assert_eq!(pages.pending_icon, Some(Symbol::Search));
            pager_frame(&ctx, &mut pages, 3.);
            assert!(pages.pending_icon.is_none());
        }
    }

    #[test]
    fn retained_icon_search_applies_the_first_edit_to_the_existing_selection() {
        use egui::{
            Event, ImeEvent, Key, Modifiers,
            text::{CCursor, CCursorRange},
        };
        for glass in [false, true] {
            let ctx = Context::default();
            ctx.style_mut(|s| s.animation_time = 0.);
            let mut pages = Pages::default();
            pages.icon_options(glass, false);
            pages.toggle_search();
            pager_frame(&ctx, &mut pages, 1.);
            let input = |pages: &mut Pages, event| {
                let out = ctx.run(
                    RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420., 640.))),
                        events: vec![event],
                        ..Default::default()
                    },
                    |ctx| {
                        pages.retain_pager_resources(1., miuix::Colors::fixed(false));
                        assert!(pages.show_icon_search(ctx));
                        if glass {
                            assert_eq!(pages.search_page_alpha(ctx), 0.);
                        }
                    },
                );
                assert!(out.platform_output.ime.is_some());
                ctx.memory(|m| m.focused()).unwrap()
            };
            let id = input(&mut pages, Event::Text("ss".into()));
            assert_eq!(pages.query, "ss");
            pager_frame(&ctx, &mut pages, 2.);
            pager_frame(&ctx, &mut pages, 2.);
            let backspace = Event::Key {
                key: Key::Backspace,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            };
            assert_eq!(input(&mut pages, backspace), id);
            assert_eq!(pages.query, "s");
            assert_eq!(pages.last_query, pages.query);
            assert_eq!(pages.matches, icon_catalog::search("s"));

            let mut state = TextEdit::load_state(&ctx, id).unwrap();
            state
                .cursor
                .set_char_range(Some(CCursorRange::two(CCursor::new(1), CCursor::new(0))));
            TextEdit::store_state(&ctx, id, state);
            pager_frame(&ctx, &mut pages, 0.);
            ctx.style_mut(|s| s.animation_time = 0.2);
            let commit = Event::Ime(ImeEvent::Commit("Search".into()));
            assert_eq!(input(&mut pages, commit), id);
            assert_eq!(pages.query, "Search");
            assert_eq!(pages.last_query, pages.query);
            assert_eq!(pages.matches.first(), Some(&Symbol::Search));
        }
    }

    #[test]
    fn closing_a_cleared_plain_search_releases_its_buffers() {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut pages = Pages::default();
        pages.icon_options(false, false);
        pages.toggle_search();
        pager_frame(&ctx, &mut pages, 1.);
        pages.query.push('S');
        pager_frame(&ctx, &mut pages, 1.);
        pages.query.clear();
        pager_frame(&ctx, &mut pages, 1.);
        assert!(pages.last_query.is_empty() && pages.search_rows.scroll.is_none());
        assert!(pages.search_rows.offsets.capacity() > 0);
        pages.toggle_search();
        pager_frame(&ctx, &mut pages, 1.);
        assert_eq!(pages.query.capacity(), 0);
        assert_eq!(pages.last_query.capacity(), 0);
        assert_eq!(pages.search_rows.offsets.capacity(), 0);
    }

    #[test]
    fn result_scroll_limit_tracks_the_host_bottom_navigation() {
        let ctx = Context::default();
        for glass in [false, true] {
            let mut pages = Pages::default();
            pages.icon_options(glass, false);
            pages.toggle_search();
            let mut draw = |bottom| {
                pages.icon_search_insets(0., 0., bottom);
                let input = RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(380., 96.))),
                    ..Default::default()
                };
                let _ = ctx.run(input, |ctx| {
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        if let Some(id) = pages.search_rows.scroll {
                            let mut state = egui::scroll_area::State::default();
                            state.offset.y = 10_000.;
                            state.store(ctx, id);
                        }
                        pages.search_results(ui, "VerticalSplit", 0.);
                    });
                });
                pages.search_offset
            };
            draw(80.);
            let first = draw(80.);
            assert!(first > 0.);
            assert_eq!(draw(112.) - first, 32.);
            assert_eq!(draw(0.), 0.);
        }
    }

    #[test]
    fn editing_during_wheel_decay_keeps_the_replacement_at_the_top() {
        use egui::{Event, Modifiers, MouseWheelUnit, pos2};

        for glass in [false, true] {
            let ctx = Context::default();
            let mut pages = Pages::default();
            pages.icon_options(glass, false);
            pages.toggle_search();
            let mut frame = 0;
            let mut draw = |query: &str, delta: f32| {
                frame += 1;
                let mut events = vec![Event::PointerMoved(pos2(120., 100.))];
                if delta != 0. {
                    events.push(Event::MouseWheel {
                        unit: MouseWheelUnit::Point,
                        delta: vec2(0., delta),
                        modifiers: Modifiers::NONE,
                    });
                }
                let input = RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(360., 240.))),
                    time: Some(f64::from(frame) / 60.),
                    events,
                    ..Default::default()
                };
                let _ = ctx.run(input, |ctx| {
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        pages.search_results(ui, query, 0.);
                    });
                });
                pages.search_offset
            };
            draw("S", 0.);
            assert!(draw("S", -200.) > 0.);
            // A case-only edit keeps the same long result set, so short
            // content cannot hide a second scroll after scrollToItem(0).
            assert_eq!(draw("s", 0.), 0.);
            for _ in 0..20 {
                assert_eq!(draw("s", 0.), 0.);
            }
            let fresh = draw("s", -80.);
            assert!(fresh > 0.);
            assert!(draw("s", 0.) > fresh);
        }
    }

    #[test]
    fn filtering_reuses_empty_row_storage_only_until_the_search_closes() {
        let ctx = Context::default();
        let mut pages = Pages::default();
        pages.toggle_search();
        let draw = |pages: &mut Pages, query| {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(320., 240.))),
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    pages.search_results(ui, query, 0.);
                });
            });
        };
        draw(&mut pages, "S");
        let capacity = pages.search_rows.offsets.capacity();
        assert!(capacity > SUGGESTIONS.len() + 1);
        let matches = pages.matches.as_ptr();
        let mut tail = egui::scroll_area::State::default();
        tail.offset.y = 1_000_000.;
        tail.store(&ctx, pages.search_rows.scroll.unwrap());
        draw(&mut pages, "S");
        assert!(pages.search_offset > 0.);
        assert_eq!(pages.matches.as_ptr(), matches);
        draw(&mut pages, " s \t");
        assert_eq!(pages.matches.as_ptr(), matches);
        assert_eq!(pages.last_query, " s \t");
        assert_eq!(pages.search_offset, 0.);
        draw(&mut pages, "NoSuchIconName");
        assert!(pages.matches.is_empty() && pages.matches.capacity() > 0);
        assert!(pages.search_rows.offsets.is_empty());
        assert_eq!(pages.search_rows.scroll, None);
        draw(&mut pages, "");
        assert_eq!(pages.search_rows.offsets.len(), SUGGESTIONS.len() + 1);
        assert_eq!(pages.search_rows.offsets.capacity(), capacity);
        draw(&mut pages, "S");
        assert_eq!(pages.matches.as_ptr(), matches);
        pages.reset_query();
        assert_eq!(pages.matches.capacity(), 0);
        assert_eq!(pages.search_rows.offsets.capacity(), 0);
    }

    #[test]
    fn lazy_rows_keep_wrapped_heights_and_widget_ids_across_scroll() {
        let ctx = Context::default();
        let count = Symbol::ALL.len();
        let mut rows = ResultRows::default();
        let line = 56. + 2. * RESULT_PADDING;
        let mut draw = |width, offset| {
            let mut visible = Vec::new();
            let mut extent = 0.;
            // CentralPanel expands its minimum size to fill the screen before
            // the callback. Resize the viewport itself, not its minimum width.
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 2. * line))),
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    visible.clear();
                    ScrollArea::vertical()
                        .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden)
                        .vertical_scroll_offset(offset)
                        .show(ui, |ui| {
                            assert_eq!(ui.available_width(), width);
                            ui.spacing_mut().item_spacing.y = 0.;
                            let top = ui.cursor().top();
                            rows.show(ui, count, |ui, i| {
                                let wraps = i == 1 && ui.available_width() < 450.;
                                let h = if wraps { line * 1.5 } else { line };
                                let out = ui.push_id(i, |ui| ui.add_space(h));
                                visible.push((i, out.response.id));
                            });
                            extent = ui.cursor().top() - top;
                            // Allow the last result to align to the viewport top.
                            ui.add_space(line);
                        });
                });
            });
            (visible, extent)
        };
        let (start, extent) = draw(400., 0.);
        assert_eq!(start.len(), 2);
        assert_eq!(extent, line * (count as f32 + 0.5));
        let (next, scrolled) = draw(400., line);
        assert_eq!(next[0], start[1]);
        assert_eq!(scrolled, extent);
        // Only the first row's bottom gap, or the third row's top gap,
        // intersects the viewport. Neither should register another widget.
        assert_eq!(draw(400., line - 2.), (next, extent));
        assert_eq!(draw(400., line * 0.5 + 2.), (start, extent));
        let (tail, jumped) = draw(400., extent - line);
        assert_eq!(tail.len(), 1);
        assert_eq!(tail[0].0, count - 1);
        assert_eq!(jumped, extent);
        // An old wrap measurement cannot be reused after a width change.
        let (wide_tail, resized) = draw(500., line * (count - 1) as f32);
        assert_eq!(wide_tail, tail);
        assert_eq!(resized, line * count as f32);
        assert_eq!(draw(500., 0.).1, resized);
        assert_eq!(draw(400., 0.).1, extent);
        // Replace the face under the same family while the wrapped row is
        // offscreen. Its old half-line must not shift the last result.
        let mut fonts = egui::FontDefinitions::default();
        let mono = fonts.families[&egui::FontFamily::Monospace].clone();
        fonts.families.insert(egui::FontFamily::Proportional, mono);
        ctx.set_fonts(fonts);
        assert_eq!(draw(400., resized - line), (tail, resized));
        assert_eq!(draw(400., 0.).1, extent);
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400., 2. * line))),
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                ui.set_opacity(0.);
                let top = ui.cursor().top();
                rows.show(ui, count, |_, _| panic!("transparent row was built"));
                assert_eq!(ui.cursor().top() - top, extent);
            });
        });
    }
}
