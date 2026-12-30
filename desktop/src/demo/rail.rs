// SPDX-License-Identifier: GPL-3.0-only
//! The ordinary rail reserves a column. The glass version stays above the
//! entire navigation stack, including a component pushed from its menu.
use super::*;
use crate::routes::Routes;
use egui::{Id, LayerId, Order, Ui, UiBuilder};
use miuix::GlassNavigationRail;

#[derive(Clone, Copy)]
pub(super) struct Layout {
    pub screen: Rect,
    pub safe_top: f32,
    pub wide: bool,
    pub glass: bool,
    pub progress: f32,
    pub obstruction: Option<f32>,
    pub start: f32,
}

impl Layout {
    // AppContent and AdaptiveTopAppBar reserve the minimum top inset only
    // in compact windows and alongside the floating glass sidebar.
    pub(super) fn bar_top(self) -> f32 {
        if self.wide && !self.glass {
            self.safe_top
        } else {
            self.safe_top.max(miuix::GlassTopAppBar::MIN_TOP_INSET)
        }
    }

    /// Extra search clearance above the page's own safe inset (AppContent.kt).
    pub(super) fn search_top(self) -> f32 {
        if !self.glass {
            return 0.;
        }
        let rail_inset = (GlassNavigationRail::MIN_TOP_INSET - self.safe_top).max(0.);
        let capsule_bottom =
            rail_inset + GlassNavigationRail::COLLAPSED_TOP + GlassNavigationRail::COLLAPSED_HEIGHT;
        (capsule_bottom + 4.) * (1. - self.progress)
    }
}

fn id() -> Id {
    Id::new("demo.glass-sidebar")
}

// AppContent hoists the glass expansion state, but both rails create their
// own rememberScrollState inside the conditional branch. Reusing egui's
// widget IDs must not bring a removed destination column back mid-scroll.
fn column_remounted(ctx: &Context, glass: bool) -> bool {
    let frame = ctx.cumulative_frame_nr();
    ctx.data_mut(|data| {
        data.get_temp_mut_or_default::<Option<u64>>(id().with(("column", glass)))
            .replace(frame)
            .is_some_and(|previous| frame.wrapping_sub(previous) > 1)
    })
}

impl Demo {
    pub(crate) fn is_wide(size: Vec2) -> bool {
        // AdaptiveUtils.kt compares the rounded Float ratio. Multiplying
        // first can make a 660 × 792 dp window switch one pixel too soon.
        size.x >= 840. || (size.x >= 600. && size.y / size.x < 1.2)
    }

    // AdaptiveUtils.kt uses LocalPlatformDensity and the whole window.
    // Recover the integer client size before dividing by the platform DPI
    // so zoom cannot move an exact 600, 840 or 1200 dp boundary.
    fn platform_window(ctx: &Context) -> Vec2 {
        ctx.input(|i| {
            let size = i.screen_rect.size();
            let native = i.viewport().native_pixels_per_point.unwrap_or(1.);
            if native == i.pixels_per_point {
                size
            } else {
                (size * i.pixels_per_point).round() / native
            }
        })
    }

    pub(crate) fn is_wide_screen(ctx: &Context) -> bool {
        Self::is_wide(Self::platform_window(ctx))
    }

    pub(super) fn rail_layout(&mut self, ctx: &Context) -> Layout {
        let screen = ctx.available_rect();
        let window = Self::platform_window(ctx);
        let wide = Self::is_wide(window);
        let default = window.x >= 1200.;
        if self.expand_by_default != Some(default) {
            self.expanded = default;
            self.original_rail_expanded = None;
            self.expand_by_default = Some(default);
        }
        let s = &mut self.settings;
        s.wide = wide;
        let glass = wide && s.nav && s.glass_rail;
        let progress = if glass {
            GlassNavigationRail::layout_progress(ctx, id(), self.expanded)
        } else {
            1.
        };
        let obstruction = if glass && !self.expanded {
            GlassNavigationRail::collapsed_start(ctx, id())
        } else {
            None
        };
        let start = if glass {
            let d = ctx.pixels_per_point();
            (GlassNavigationRail::expanded_inset() * progress * d).round() / d
        } else {
            0.
        };
        // AppContent remembers the glass state outside the layout branch.
        // PersistentNavigationRail owns a separate state only while visible.
        if wide && s.nav && !glass {
            let expanded = self.original_rail_expanded.get_or_insert(default);
            let before = *expanded;
            let mut top = 0.;
            let mut bar = NavigationRail::new(&mut self.page, &LABELS).expanded_state(expanded);
            if column_remounted(ctx, false) {
                bar = bar.scroll_offset(&mut top);
            }
            let response = destinations(bar, s.badges).show_side_panel(ctx, "sidebar");
            if response.changed() || (response.clicked() && before == *expanded) {
                self.routes.return_to_main();
                s.sub = 0;
                self.pager.request_page(self.page);
                ctx.request_repaint();
            }
        } else {
            self.original_rail_expanded = None;
        }
        Layout {
            screen,
            // The 720x1563 reference has 80 pixels above the app bar.
            safe_top: if self.readme { 80. / 1.75 } else { 0. },
            wide,
            glass,
            progress,
            obstruction,
            start,
        }
    }

    pub(super) fn glass_sidebar(&mut self, ctx: &Context, layout: Layout, routes: &mut Routes) {
        if !layout.glass {
            return;
        }
        // Both search pages sit below the rail in Compose. Keep the rail
        // above the active search, below independent menus and dialogs.
        let search = routes
            .glass_search_layer(ctx)
            .or_else(|| self.catalog.icon_search_layer(ctx));
        let layer = if let Some(search) = search {
            let layer = LayerId::new(search.order, id().with("overlay"));
            ctx.set_sublayer(search, layer);
            layer
        } else {
            let layer = LayerId::new(Order::Middle, id().with("overlay"));
            ctx.move_to_top(layer);
            layer
        };
        // The rail's own margin already includes its minimum top inset.
        let mut viewport = layout.screen;
        viewport.min.y += (layout.safe_top - GlassNavigationRail::MIN_TOP_INSET).max(0.);
        let mut ui = Ui::new(
            ctx.clone(),
            layer.id,
            UiBuilder::new().max_rect(viewport).layer_id(layer),
        );
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let s = &mut self.settings;
        let mut selected = match routes.current_route() {
            "Home" if s.sub == 0 => self.page,
            "Preferences" => 5,
            "Glass Component" => 6,
            _ => usize::MAX,
        };
        let labels = [
            "Home",
            "Icon",
            "Color",
            "TextStyle",
            "Settings",
            "Preferences",
            "Glass",
        ];
        let icons = [
            ICONS[0],
            ICONS[1],
            ICONS[2],
            ICONS[3],
            ICONS[4],
            Symbol::Custom,
            Symbol::Wallpaper,
        ];
        let mut top = 0.;
        let mut rail = GlassNavigationRail::new(&mut selected, &labels, &icons)
            .id(id())
            .overlay(true)
            .expanded(&mut self.expanded)
            .secondary_start(5);
        // Only bind the initial offset. A live column still handles focus
        // changes and reveals destinations as the available height changes.
        if column_remounted(ctx, true) {
            rail = rail.scroll_offset(&mut top);
        }
        if s.badges {
            rail = rail.badge(1, Badge::new("8")).badge(3, Badge::dot());
        }
        if s.blur {
            rail = rail.backdrop_texture(BACKDROP);
        }
        if !ui.add(rail).changed() {
            return;
        }
        match selected {
            0..=4 => {
                routes.return_to_main();
                s.sub = 0;
                self.page = selected;
                self.pager.request_page(selected);
            }
            5 | 6 => {
                routes.return_to_main();
                s.sub = 0;
                routes
                    .open(if selected == 5 {
                        "Preferences"
                    } else {
                        "Glass Component"
                    })
                    .expect("known sidebar route");
            }
            _ => return,
        }
        ctx.request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, PointerButton, Pos2, RawInput};

    fn frame(ctx: &Context, demo: &mut Demo, size: Vec2, events: Vec<Event>) -> egui::FullOutput {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            events,
            ..Default::default()
        };
        ctx.run(input, |ctx| demo.show(ctx))
    }
    fn click(ctx: &Context, demo: &mut Demo, p: Pos2) {
        click_at_size(ctx, demo, vec2(1280., 800.), p);
    }
    fn click_at_size(ctx: &Context, demo: &mut Demo, size: Vec2, p: Pos2) {
        for pressed in [true, false] {
            frame(
                ctx,
                demo,
                size,
                vec![
                    Event::PointerMoved(p),
                    Event::PointerButton {
                        pos: p,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
        }
        for _ in 0..4 {
            frame(ctx, demo, size, vec![]);
        }
    }

    fn search_field(ctx: &Context) -> Rect {
        let modal = ctx.memory(|m| m.top_modal_layer()).unwrap();
        ctx.read_response(modal.id.with("query")).unwrap().rect
    }

    // SearchPager reserves 12 dp below the safe inset. IconPage adds its
    // own 12 dp inside the row for both pinned and fully expanded titles.
    fn icon_search_gap(glass: bool) -> f32 {
        if glass { 4. } else { 12. + 12. }
    }

    // egui swaps this_pass and prev_pass when run returns. Read the active
    // editor before that swap to compare the rail and field on the same tick.
    fn search_frame(ctx: &Context, demo: &mut Demo, size: Vec2) -> Rect {
        let mut rect = Rect::NOTHING;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            demo.show(ctx);
            rect = search_field(ctx);
        });
        rect
    }

    #[test]
    fn pushed_pages_apply_the_host_top_inset_once_as_rail_style_changes() {
        // The rail keeps its own top margin. The page only needs the
        // minimum clearance if the glass sidebar floats above it.
        for (route, title) in [
            ("Navigation test", "Navigate Test 1"),
            ("PullToRefresh", "PullToRefresh"),
            ("Overscroll + Load More Test", "Overscroll + Load More"),
            ("MultiScaffold Test", "Multi-Scaffold Test"),
            ("Glass Component", "Glass Component"),
        ] {
            for glass in [false, true] {
                let ctx = Context::default();
                ctx.style_mut(|s| s.animation_time = 0.);
                let mut demo = Demo::new(0, false, false);
                demo.settings.glass_top = glass;
                demo.routes.open(route).unwrap();
                let mut sample = |sidebar, nav| {
                    demo.settings.nav = nav;
                    demo.rail_style(sidebar).unwrap();
                    let size = vec2(1280., 800.);
                    frame(&ctx, &mut demo, size, vec![]);
                    let out = frame(&ctx, &mut demo, size, vec![]);
                    out.shapes
                        .iter()
                        .find_map(|item| {
                            let egui::Shape::Text(t) = &item.shape else {
                                return None;
                            };
                            let r = t.galley.rect.translate(t.pos.to_vec2());
                            (t.galley.text() == title
                                && r.center().x > 260.
                                && item.clip_rect.contains(r.center()))
                            .then_some(r.top())
                        })
                        .unwrap_or_else(|| panic!("missing {title}, glass={glass}, {sidebar}"))
                };
                let plain = sample("original", true);
                let padded = sample("glass", true);
                assert_eq!(
                    padded - plain,
                    miuix::GlassTopAppBar::MIN_TOP_INSET,
                    "{route} {glass}"
                );
                assert_eq!(sample("glass", false), plain);
                assert_eq!(sample("original", true), plain);
            }
        }
    }

    #[test]
    fn secondary_routes_and_root_share_one_persistent_sidebar() {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut demo = Demo::new(0, false, false);
        for _ in 0..3 {
            frame(&ctx, &mut demo, vec2(1280., 800.), vec![]);
        }
        for (y, dest) in [
            (345., "Preferences"),
            (391., "Glass Component"),
            (345., "Preferences"),
            (143., "Home"),
        ] {
            click(&ctx, &mut demo, pos2(106., y));
            assert_eq!(demo.routes.current_route(), dest, "at y={y}");
        }
        assert_eq!(demo.page, 1);
        assert_eq!(demo.pager.position(), 1.);
        assert_eq!(demo.settings.sub, 0);
    }

    #[test]
    fn sidebar_selection_is_empty_on_about_and_reselecting_settings_goes_back() {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut demo = Demo::new(6, false, false);
        for _ in 0..3 {
            frame(&ctx, &mut demo, vec2(1280., 800.), vec![]);
        }
        assert_eq!(demo.settings.sub, 2);
        assert!(demo.routes.home_active());
        click(&ctx, &mut demo, pos2(106., 281.));
        assert_eq!(demo.settings.sub, 0);
        assert_eq!(demo.page, 4);
        assert!(demo.routes.home_active());
    }

    #[test]
    fn split_pane_uses_the_window_ratio_at_the_physical_pixel_boundary() {
        let ctx = Context::default();
        let mut demo = Demo::new(0, false, false);
        let mut input = crate::events::Input::default();
        for (size, wide) in [
            ([1049, 1199], false),
            ([1050, 1199], true),
            ([1155, 1385], true),
            ([1155, 1386], false),
            ([1155, 1387], false),
            ([1469, 1880], false),
            ([1470, 1880], true),
        ] {
            let raw = input.take(size, 1.75, ctx.input(|i| i.time) + 1. / 60.);
            let _ = ctx.run(raw, |ctx| {
                let layout = demo.rail_layout(ctx);
                assert_eq!(layout.wide, wide, "{size:?}");
                assert_eq!(layout.glass, wide, "{size:?}");
            });
        }
    }

    #[test]
    fn global_scale_does_not_move_the_platform_window_breakpoints() {
        let ctx = Context::default();
        let mut demo = Demo::new(0, false, false);
        let mut input = crate::events::Input::default();
        for percent in [80., 110., 100.] {
            demo.settings.applied_scale = percent;
            for (size, wide, expanded) in [
                ([1049, 1199], false, false),
                ([1050, 1199], true, false),
                ([1155, 1386], false, false),
                ([1470, 1880], true, false),
                ([2099, 1400], true, false),
                ([2100, 1400], true, true),
            ] {
                let raw = input.take_zoomed(
                    &ctx,
                    size,
                    1.75,
                    ctx.cumulative_frame_nr() as f64 / 60.,
                    demo.density_scale(),
                );
                let _ = ctx.run(raw, |ctx| {
                    assert_eq!(Demo::is_wide_screen(ctx), wide);
                    assert_eq!(demo.rail_layout(ctx).wide, wide);
                    assert_eq!(demo.expanded, expanded);
                });
            }
        }
    }

    #[test]
    fn short_rail_keeps_scroll_while_mounted_and_resets_after_bottom_navigation() {
        // Sample the center of Icon in each expanded rail. The original
        // toggle has 24 dp of space on both sides. Glass pins its header.
        for (style, icon_y, pitch) in [
            ("original", 24. + 56. + 24. + 56. + 28., 56.),
            ("glass", GlassNavigationRail::MARGIN + 64. + 46. + 21., 46.),
        ] {
            for remount in [false, true] {
                let ctx = Context::default();
                ctx.style_mut(|s| s.animation_time = 0.);
                let mut demo = Demo::new(0, false, false);
                demo.rail_style(style).unwrap();
                let size = vec2(1280., 260.);
                let p = pos2(106., icon_y);
                frame(&ctx, &mut demo, size, vec![Event::PointerMoved(p)]);
                frame(&ctx, &mut demo, size, vec![]);
                // One wheel step moves Color into Icon's old hit target.
                let raw = RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                    ..Default::default()
                };
                let _ = ctx.run(raw, |ctx| {
                    if ctx.current_pass_index() == 0 {
                        ctx.input_mut(|input| input.smooth_scroll_delta.y = -pitch);
                    }
                    demo.show(ctx);
                });
                frame(&ctx, &mut demo, size, vec![]);
                if remount {
                    frame(&ctx, &mut demo, vec2(420., 800.), vec![]);
                    assert!(!demo.settings.wide);
                }
                frame(&ctx, &mut demo, size, vec![]);
                click_at_size(&ctx, &mut demo, size, p);
                assert_eq!(
                    demo.page,
                    if remount { 1 } else { 2 },
                    "{style}, remount={remount}"
                );
            }
        }
    }

    #[test]
    fn original_rail_initializes_from_width_without_overwriting_the_glass_toggle() {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut demo = Demo::new(0, false, false);
        let size = vec2(900., 720.);
        frame(&ctx, &mut demo, size, vec![]);
        let toggle = ctx.read_response(id().with("toggle")).unwrap();
        click_at_size(&ctx, &mut demo, size, toggle.rect.center());
        assert!(demo.expanded);

        demo.rail_style("original").unwrap();
        frame(&ctx, &mut demo, size, vec![]);
        assert_eq!(demo.original_rail_expanded, Some(false));
        demo.rail_style("glass").unwrap();
        frame(&ctx, &mut demo, size, vec![]);
        assert_eq!(demo.original_rail_expanded, None);
        assert_eq!(
            demo.routes.start_inset,
            GlassNavigationRail::expanded_inset()
        );

        demo.rail_style("original").unwrap();
        frame(&ctx, &mut demo, size, vec![]);
        click_at_size(&ctx, &mut demo, size, pos2(40., 28.));
        assert_eq!(demo.original_rail_expanded, Some(true));
        frame(&ctx, &mut demo, vec2(480., 720.), vec![]);
        assert_eq!(demo.original_rail_expanded, None);
        frame(&ctx, &mut demo, size, vec![]);
        assert_eq!(demo.original_rail_expanded, Some(false));
        frame(&ctx, &mut demo, vec2(1200., 720.), vec![]);
        assert_eq!(demo.original_rail_expanded, Some(true));
        frame(&ctx, &mut demo, vec2(1199., 720.), vec![]);
        assert_eq!(demo.original_rail_expanded, Some(false));
    }

    #[test]
    fn adaptive_overlay_reserves_only_the_expanded_leading_edge() {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut demo = Demo::new(0, false, false);
        for (size, wide, gutter, obstruction) in [
            (vec2(420., 860.), false, 0., false),
            (vec2(600., 720.), false, 0., false),
            (vec2(600., 719.), true, 0., true),
            (vec2(840., 1130.), true, 0., true),
            (vec2(1280., 800.), true, 262., false),
            (vec2(820., 600.), true, 0., true),
            (vec2(540., 640.), false, 0., false),
        ] {
            for _ in 0..3 {
                frame(&ctx, &mut demo, size, vec![]);
            }
            assert_eq!(demo.settings.wide, wide, "{size:?}");
            assert_eq!(demo.routes.start_inset, gutter, "{size:?}");
            assert_eq!(
                demo.routes.title_obstruction.is_some(),
                obstruction,
                "{size:?}"
            );
        }
    }

    #[test]
    fn icon_search_tracks_the_capsule_in_both_directions_and_clears_inactive_insets() {
        for glass in [false, true] {
            let ctx = Context::default();
            let mut demo = Demo::new(1, false, false);
            demo.settings.glass_top = glass;
            let gap = icon_search_gap(glass);
            let large = vec2(1280., 800.);
            let small = vec2(840., 1130.);
            frame(&ctx, &mut demo, small, vec![]);
            let launch = ctx.read_response(Id::new("icon.search.launch"));
            assert_eq!(launch.is_some(), !glass);
            demo.catalog.toggle_search();
            frame(&ctx, &mut demo, small, vec![]);
            if !glass {
                let edit = Id::new("icon.search.pager").with("query");
                let start = ctx.read_response(edit).unwrap().rect.top();
                // The launch hit area includes the padding above the capsule.
                assert_eq!(start, launch.unwrap().rect.top() + 12.);
            }
            for _ in 0..24 {
                frame(&ctx, &mut demo, small, vec![]);
            }
            assert_eq!(search_frame(&ctx, &mut demo, small).top(), gap + 60.);
            for (size, top) in [(large, gap), (small, gap + 60.)] {
                let mut intermediate = false;
                for _ in 0..24 {
                    let field = search_frame(&ctx, &mut demo, size);
                    let start = demo.routes.start_inset;
                    intermediate |= start > 0. && start < 262.;
                    let expected = gap + 60. * (1. - start / 262.);
                    assert!((field.top() - expected).abs() < 1., "{glass} {start}");
                    assert_eq!(field.left(), start + 12.);
                }
                assert!(intermediate);
                assert_eq!(search_frame(&ctx, &mut demo, size).top(), top);
            }
            demo.settings.nav = false;
            assert_eq!(search_frame(&ctx, &mut demo, small).top(), gap);
            demo.settings.nav = true;
            demo.settings.glass_rail = false;
            assert_eq!(search_frame(&ctx, &mut demo, small).top(), gap);
            // The compact title is still fully expanded at the top of the list.
            let compact = search_frame(&ctx, &mut demo, vec2(420., 840.));
            assert_eq!(compact.top(), if glass { 4. } else { 24. });
            assert_eq!(search_frame(&ctx, &mut demo, small).top(), gap);
        }
    }

    #[test]
    fn glass_component_search_tracks_the_live_rail_and_window_class() {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut demo = Demo::new(0, false, false);
        demo.routes.open("Glass Component").unwrap();
        let wide = vec2(660., 720.);
        for _ in 0..4 {
            frame(&ctx, &mut demo, wide, vec![]);
        }
        // Locate the trailing glass action beside the navigation capsule.
        let out = frame(&ctx, &mut demo, wide, vec![]);
        let search = ctx
            .tessellate(out.shapes, out.pixels_per_point)
            .iter()
            .find_map(|job| {
                let egui::epaint::Primitive::Mesh(mesh) = &job.primitive else {
                    return None;
                };
                let rect = mesh.calc_bounds();
                (mesh.texture_id == BACKDROP
                    && rect.center().y > wide.y / 2.
                    && (rect.width() - rect.height()).abs() < 1.)
                    .then(|| rect.center())
            })
            .expect("missing glass search button");
        click_at_size(&ctx, &mut demo, wide, search);
        let toggle = || ctx.read_response(id().with("toggle")).unwrap();
        let collapsed = search_frame(&ctx, &mut demo, wide);
        assert_eq!(toggle().layer_id.order, Order::Foreground);
        assert!(collapsed.top() >= toggle().rect.bottom());
        click_at_size(&ctx, &mut demo, wide, toggle().rect.center());
        assert!(demo.expanded);
        let expanded = search_frame(&ctx, &mut demo, wide);
        assert!(expanded.top() < collapsed.top());
        assert_eq!(expanded.left(), collapsed.left() + demo.routes.start_inset);
        let portrait = search_frame(&ctx, &mut demo, vec2(660., 900.));
        assert_eq!(portrait.left(), collapsed.left());
        assert_eq!(portrait.top(), expanded.top());
        assert_eq!(search_frame(&ctx, &mut demo, wide), expanded);
        let cancel = ctx
            .memory(|m| m.top_modal_layer())
            .unwrap()
            .id
            .with("cancel");
        click_at_size(
            &ctx,
            &mut demo,
            wide,
            ctx.read_response(cancel).unwrap().rect.center(),
        );
        assert_eq!(demo.routes.current_route(), "Glass Component");
        assert_eq!(toggle().layer_id.order, Order::Middle);
        assert!(ctx.memory(|m| m.top_modal_layer().is_none()));
    }

    #[test]
    fn search_keeps_the_rail_interactive_and_does_not_duplicate_host_padding() {
        for glass in [false, true] {
            let ctx = Context::default();
            ctx.style_mut(|s| s.animation_time = 0.);
            let mut demo = Demo::new(1, false, true);
            demo.settings.glass_top = glass;
            let size = vec2(840., 1130.);
            frame(&ctx, &mut demo, size, vec![]);
            demo.catalog.toggle_search();
            for _ in 0..3 {
                frame(&ctx, &mut demo, size, vec![]);
            }
            let toggle = || ctx.read_response(id().with("toggle")).unwrap();
            let field = || search_field(&ctx);
            let top = 80. / 1.75 + icon_search_gap(glass);
            assert!((field().top() - top - 52.).abs() < 1.);
            assert!((toggle().rect.center().y - (80. / 1.75 + 26.)).abs() < 1.);
            assert_eq!(toggle().layer_id.order, Order::Foreground);
            click_at_size(&ctx, &mut demo, size, toggle().rect.center());
            assert!(demo.expanded && demo.catalog.icon_overlay_active());
            assert!((field().top() - top).abs() < 1.);
            // A dialog presented over the search page must still own input.
            for _ in 0..3 {
                let _ = ctx.run(Default::default(), |ctx| {
                    demo.show(ctx);
                    egui::Modal::new(Id::new("dialog")).show(ctx, |ui| ui.label("Confirm"));
                });
            }
            let rail = toggle().layer_id;
            assert!(!ctx.memory(|m| m.allows_interaction(rail)));
            demo.catalog.toggle_search();
            for _ in 0..3 {
                frame(&ctx, &mut demo, size, vec![]);
            }
            assert_eq!(toggle().layer_id.order, Order::Middle);
        }
    }

    #[test]
    fn glass_search_blur_uses_its_own_gradient_and_covers_the_live_rail_clearance() {
        use crate::effects::{Config, Preview};
        use egui::{TextureId, epaint::Primitive};

        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut demo = Demo::new(1, false, false);
        let compact = vec2(840., 800.);
        let texture = TextureId::User(u64::MAX - 3);
        let inspect = |out: egui::FullOutput, size: Vec2, height: Option<f32>| {
            let jobs = ctx.tessellate(out.shapes, out.pixels_per_point);
            let mut count = 0;
            for (i, job) in jobs.iter().enumerate() {
                let Primitive::Mesh(mesh) = &job.primitive else {
                    continue;
                };
                if mesh.texture_id != texture {
                    continue;
                }
                let Primitive::Callback(marker) = &jobs[i - 1].primitive else {
                    panic!("missing search header capture");
                };
                let preview = marker.callback.downcast_ref::<Preview>().unwrap();
                let config = preview.config;
                assert_eq!((preview.texture, preview.blend), (texture, 0));
                assert_eq!(
                    (config.direction, config.radius, config.curve),
                    (0, 20., 1.)
                );
                assert_eq!((config.start, config.end, config.noise), (0., 1., 0.));
                assert_eq!(marker.rect, Rect::from_min_size(Pos2::ZERO, size));
                let band = Rect::from_min_size(Pos2::ZERO, vec2(size.x, height.unwrap()));
                assert_eq!(mesh.calc_bounds(), band);
                for vertex in &mesh.vertices {
                    assert_eq!(vertex.uv.to_vec2(), vertex.pos.to_vec2() / size);
                }
                count += 1;
            }
            assert_eq!(count, usize::from(height.is_some()));
        };
        ctx.data_mut(|d| {
            d.insert_temp(
                Id::new("blur-configuration"),
                Config {
                    radius: 73.,
                    direction: 3,
                    curve: 2.,
                    noise: 0.5,
                    ..Default::default()
                },
            );
        });
        demo.catalog.toggle_search();
        for _ in 0..3 {
            frame(&ctx, &mut demo, compact, vec![]);
        }
        inspect(
            frame(&ctx, &mut demo, compact, vec![Event::Text("S".into())]),
            compact,
            None,
        );
        frame(
            &ctx,
            &mut demo,
            compact,
            vec![
                Event::PointerMoved(pos2(370., 290.)),
                Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: vec2(0., -240.),
                    modifiers: Modifiers::NONE,
                },
            ],
        );
        for (size, height) in [(compact, 130.), (vec2(1280., 800.), 70.), (compact, 130.)] {
            inspect(frame(&ctx, &mut demo, size, vec![]), size, Some(height));
        }
        assert_eq!(Config::get(&ctx).direction, 3);
        demo.settings.blur = false;
        inspect(frame(&ctx, &mut demo, compact, vec![]), compact, None);
    }
}
