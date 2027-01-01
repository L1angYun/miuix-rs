// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of ComponentDemo.kt and the component destinations.
#[cfg(test)]
mod caption_tests;
pub(crate) mod dialog_snapshots;
mod expansion;
pub(crate) mod header;
mod link_rows;
mod load_more;
pub(crate) mod menu_snapshots;
mod multi;
mod navigation;
mod nested;
#[cfg(test)]
mod nested_tests;
pub(crate) mod sheets;
pub(crate) mod snapshots;
mod transition;
pub(crate) use transition::Transition;
#[cfg(test)]
mod transition_tests;
use crate::examples::Examples;
#[cfg(test)]
use egui::Rect;
use egui::{
    Context, Frame, Id, LayerId, Order, Sense, Ui, UiBuilder, Vec2, emath::TSTransform, vec2,
};
use miuix::nav::{
    NavDisplay, NavExpansion, NavLayer, NavLifecycle, NavPhase, NavSourceShape,
    NavTransitionSource, nav_is_returning, nav_transform_group,
};
use miuix::{ArrowPreference, Card, NavController, Palette, SmallTitle, Snackbar};
use std::collections::HashMap;

const NESTED_ROUTE: &str = "Nested Navigation Test";

// PersistentGlassNavigationRail changes AppNavHost with InstantNavTransition.
// Reconcile even a hidden settings pager now. Its next paint may be long
// after the old detail was popped, and must not start that pop animation.
pub(crate) fn switch_glass_destination<K: Clone + PartialEq>(
    ctx: &Context,
    bounds: egui::Rect,
    nav: &mut NavController<K>,
    display: &mut NavDisplay<K>,
    target: Option<K>,
) {
    use miuix::nav::{NavGraphicsTransition, NavMotion, NavSettleSpec, NavTransition};
    static INSTANT: NavGraphicsTransition = NavGraphicsTransition {
        motion: NavMotion {
            programmatic: NavSettleSpec::linear(std::time::Duration::ZERO),
            ..NavMotion::DEFAULT
        },
        ..NavGraphicsTransition::new(|_| Default::default())
    };
    let previous = display.current_id();
    let policy = display
        .transition
        .replace(NavTransition::Custom(&INSTANT).into());
    // Reconcile the complete edit once. The root keeps its scroll position
    // and widget IDs, and a same-depth replacement never reveals Main.
    nav.back_stack.truncate(1);
    if let Some(target) = target {
        nav.push(target);
    }
    display.update(ctx, nav, bounds, false);
    display.transition = policy;
    if previous.is_some() && previous != display.current_id() {
        ctx.memory_mut(|memory| {
            if let Some(id) = memory.focused() {
                memory.surrender_focus(id);
            }
        });
    }
}

const GROUPS: &[(&str, &[&str])] = &[
    (
        "miuix-ui",
        &[
            "PullToRefresh",
            "Dialog",
            "BottomSheet",
            "Snackbar",
            "Slider",
            "ColorPicker",
            "ColorPalette",
            "NumberPicker",
        ],
    ),
    ("miuix-preference", &["Preferences"]),
    (
        "miuix-blur",
        &["Texture Blur", "Foreground Blur", "Progressive Blur"],
    ),
    ("miuix-glass", &["Glass Component"]),
    (
        "Other",
        &[
            "Navigation test",
            "MultiScaffold Test",
            NESTED_ROUTE,
            "Overscroll + Load More Test",
        ],
    ),
];

pub struct Routes {
    nav: NavController<&'static str>,
    display: NavDisplay<&'static str>,
    // Depth already reconciled by the display, before callbacks edit the stack.
    presented_len: usize,
    covered_home: Option<Box<egui::Memory>>,
    link_sizes: crate::pages::catalog_metrics::Metrics,
    pages: HashMap<Id, Destination>,
    pub swipe_back: bool,
    pub style: usize,
    pub dim: bool,
    pub corner_clip: bool,
    pub squircle: bool,
    pub block_input: bool,
    pub(crate) show_top_app_bar: bool,
    pub(crate) start_inset: f32,
    pub(crate) title_obstruction: Option<f32>,
    pub(crate) bar_top: f32,
    pub(crate) search_insets: [f32; 2],
    pub(crate) glass_top: bool,
    pub(crate) blur: bool,
    pending: Option<NavTransitionSource>,
    anchors: HashMap<Id, NavTransitionSource>,
    lifecycle: NavLifecycle,
}

impl Default for Routes {
    fn default() -> Self {
        Self {
            nav: NavController::new("Home"),
            start_inset: 0.,
            title_obstruction: None,
            bar_top: miuix::GlassTopAppBar::MIN_TOP_INSET,
            search_insets: [0.; 2],
            display: NavDisplay::new("component-routes"),
            presented_len: 0,
            covered_home: None,
            link_sizes: Default::default(),
            pages: HashMap::new(),
            swipe_back: true,
            style: 0,
            dim: true,
            corner_clip: true,
            squircle: true,
            block_input: false,
            show_top_app_bar: true,
            glass_top: true,
            blur: true,
            pending: None,
            anchors: HashMap::new(),
            lifecycle: NavLifecycle::default(),
        }
    }
}

// Keep state per stack entry. Two copies of the same route must never share
// scroll position, controls, or an inner navigation stack.
struct Destination {
    // AppNavHost numbers Navigation and ExpansionDetail entries only. Keep
    // the number on this instance while it animates off the logical stack.
    navigation_title: Option<String>,
    // These demos have unrelated state, some with their own lists and
    // textures. Allocate only the ones this entry actually presents.
    examples: Option<Box<Examples>>,
    title_obstruction: Option<f32>,
    bar_top: f32,
    search_insets: [f32; 2],
    message: Option<Snackbar>,
    glass: Option<Box<crate::glass_page::GlassPage>>,
    effects: Option<Box<crate::effects::Effects>>,
    multi: multi::MultiScaffold,
    load_more: Option<Box<load_more::LoadMore>>,
    glass_top: bool,
    blur: bool,
    selected: Option<NavTransitionSource>,
    squircle: bool,
    expand_rows: bool,
    inner: NavController<usize>,
    nested: Option<Box<nested::NestedDisplay>>,
    show_top_app_bar: bool,
}

impl Destination {
    fn new(id: Id, route: &str) -> Self {
        let nested = (route == NESTED_ROUTE).then(|| Box::new(nested::NestedDisplay::new(id)));
        Self {
            navigation_title: None,
            examples: None,
            title_obstruction: None,
            bar_top: miuix::GlassTopAppBar::MIN_TOP_INSET,
            search_insets: [0.; 2],
            message: None,
            glass: None,
            effects: None,
            multi: Default::default(),
            load_more: None,
            selected: None,
            squircle: true,
            expand_rows: false,
            inner: if nested.is_some() {
                NavController::new(1)
            } else {
                NavController::default()
            },
            nested,
            show_top_app_bar: true,
            glass_top: true,
            blur: true,
        }
    }
}

impl Routes {
    // Tab and Shift+Tab have already been translated to focus traversal by
    // egui at begin_pass. Hiding just the events would still register Home's
    // editors in that traversal. Give the covered shell its own interaction
    // memory but keep widget state, layout, style and paint in the live pass.
    fn paint_covered_home(&mut self, ctx: &Context, shell: impl FnOnce(&mut Self)) {
        use std::mem::{swap, take};

        let mut covered = self.covered_home.take().unwrap_or_default();
        let mut swap_interaction = |memory: &mut egui::Memory| {
            swap(memory, &mut *covered);
            swap(&mut memory.data, &mut covered.data);
            swap(&mut memory.options, &mut covered.options);
            swap(&mut memory.caches, &mut covered.caches);
            swap(&mut memory.to_global, &mut covered.to_global);
            swap(memory.areas_mut(), covered.areas_mut());
        };
        ctx.memory_mut(&mut swap_interaction);
        // Move the event buffers and pointer history, including the raw view
        // of the same batch. The foreground receives them exactly once.
        let input = ctx.input_mut(|i| {
            (
                take(&mut i.events),
                take(&mut i.raw.events),
                take(&mut i.pointer),
                take(&mut i.keys_down),
                take(&mut i.modifiers),
                take(&mut i.raw.modifiers),
                take(&mut i.raw_scroll_delta),
                take(&mut i.smooth_scroll_delta),
            )
        });
        let (ime, mutable, cursor, events) = ctx.output(|o| {
            (
                o.ime,
                o.mutable_text_under_cursor,
                o.cursor_icon,
                o.events.len(),
            )
        });
        shell(self);
        ctx.output_mut(|o| {
            o.ime = ime;
            o.mutable_text_under_cursor = mutable;
            o.cursor_icon = cursor;
            o.events.truncate(events);
        });
        ctx.input_mut(|i| {
            (
                i.events,
                i.raw.events,
                i.pointer,
                i.keys_down,
                i.modifiers,
                i.raw.modifiers,
                i.raw_scroll_delta,
                i.smooth_scroll_delta,
            ) = input;
        });
        ctx.memory_mut(swap_interaction);
        covered.stop_text_input();
        self.covered_home = Some(covered);
    }

    pub fn links(&mut self, ui: &mut Ui, search: &str, mut begin_item: impl FnMut(&Ui)) -> bool {
        // Expansion needs the live source even while the home page is covered.
        let reuse = search.is_empty() && self.style != 2 && link_rows::can_skip_layout(ui);
        if reuse {
            self.link_sizes.begin(ui);
        }
        let mut any = false;
        for &(group, links) in GROUPS {
            let whole_group = search.is_empty() || group.to_lowercase().contains(search);
            let mut rows = links
                .iter()
                .copied()
                .filter(|name| whole_group || name.to_lowercase().contains(search))
                .enumerate()
                .peekable();
            if rows.peek().is_none() {
                continue;
            }
            any = true;
            ui.add_space(12.);
            if group != "miuix-ui" {
                begin_item(ui);
                if reuse {
                    link_rows::heading(ui, &mut self.link_sizes, group);
                } else {
                    ui.add(SmallTitle::new(group).inset(16.));
                }
            }
            Card::new().show(ui, |ui| {
                while let Some((index, name)) = rows.next() {
                    // groupedCardItems emits a lazy item per permanent row.
                    // MainPage keeps the glass title and its card together.
                    if group != "miuix-glass" {
                        begin_item(ui);
                    }
                    let row = ArrowPreference::new(name);
                    let row = match name {
                        "Navigation test" => row.summary("Navigate to a Navigation Page"),
                        "MultiScaffold Test" => row.summary("Navigate to a MultiScaffold Page"),
                        NESTED_ROUTE => row.summary("A NavDisplay nested inside an entry"),
                        "Overscroll + Load More Test" => {
                            row.summary("Fling to the bottom, then fling again")
                        }
                        _ => row,
                    };
                    let (response, origin) = if self.style == 2 {
                        let top = if index == 0 { 16. } else { 0. };
                        let bottom = if rows.peek().is_none() { 16. } else { 0. };
                        NavTransitionSource::capture_on_click(
                            ui,
                            NavSourceShape::Corners([top, top, bottom, bottom]),
                            Palette::of(ui).surface_container,
                            |ui| ui.add(row),
                        )
                    } else if reuse {
                        (link_rows::link(ui, &mut self.link_sizes, name, row), None)
                    } else {
                        (ui.add(row), None)
                    };
                    if response.clicked()
                        && self.nav.current() == Some(&"Home")
                        && !self.display.blocks_input()
                    {
                        self.pending = origin;
                        self.push(ui.ctx(), name);
                    }
                }
            });
        }
        any
    }

    pub(crate) fn home_active(&self) -> bool {
        self.nav.current() == Some(&"Home")
    }

    // AppNavHost's opaque transitions compose the covered neighbour at
    // depth one. The desktop shell skips painting it when fully occluded.
    pub(crate) fn retains_home(&self) -> bool {
        self.display.driver().depth() <= 1.
    }

    fn transition_shield(&self) -> bool {
        self.block_input && self.display.driver().depth().fract() != 0.
    }

    /// The pager reads raw touch and wheel events before egui hit testing
    /// can redirect them to a page being painted above Home.
    pub(crate) fn home_gestures_enabled(&self) -> bool {
        self.home_active() && !self.transition_shield() && !self.display.blocks_input()
    }

    pub(crate) fn current_route(&self) -> &'static str {
        self.nav.current().copied().unwrap_or("Home")
    }

    // Probe only the live route. An outgoing copy can still own its editors.
    pub(crate) fn current_preferences(&mut self) -> Option<&mut Examples> {
        if self.current_route() != "Preferences" {
            return None;
        }
        self.pages
            .get_mut(&self.display.current_id()?)?
            .examples
            .as_deref_mut()
    }

    pub(crate) fn glass_search_layer(&self, ctx: &Context) -> Option<LayerId> {
        let destination = self.pages.get(&self.display.current_id()?)?;
        destination.glass.as_ref()?.search_layer(ctx)
    }

    pub(crate) fn return_to_main(&mut self) {
        self.pending = None;
        self.nav.pop_until(|route| *route == "Home");
    }

    pub(crate) fn select_glass_destination(
        &mut self,
        ctx: &Context,
        bounds: egui::Rect,
        target: Option<&'static str>,
    ) {
        if self.current_route() == target.unwrap_or("Home") {
            return;
        }
        self.pending = None;
        switch_glass_destination(ctx, bounds, &mut self.nav, &mut self.display, target);
        self.presented_len = self.nav.back_stack.len();
        self.retain_presented_pages();
    }

    pub fn open(&mut self, name: &str) -> Result<(), String> {
        // Deep-link to the settled detail with its real parent. Only a
        // pointer activation can supply a transition source for the handoff.
        if name.eq_ignore_ascii_case("Expansion detail") {
            if !matches!(
                self.nav.current().copied(),
                Some("Navigation test" | "Expansion detail")
            ) {
                self.nav.push("Navigation test");
            }
            self.nav.push("Expansion detail");
            return Ok(());
        }
        let Some(&route) = GROUPS
            .iter()
            .flat_map(|(_, r)| r.iter())
            .find(|r| r.eq_ignore_ascii_case(name))
        else {
            return Err(format!("Unknown component: {name}"));
        };
        self.nav.push(route);
        Ok(())
    }

    fn push(&mut self, ctx: &Context, route: &'static str) {
        self.nav.push(route);
        ctx.request_repaint();
    }

    #[cfg(test)]
    fn show(&mut self, ctx: &Context, p: Palette) -> bool {
        self.present(ctx, p, |_| {})
    }

    fn update_display(&mut self, ctx: &Context, screen: egui::Rect, input: bool) {
        let previous = self.display.current_id();
        let depth = self.display.driver().depth();
        self.display.update(ctx, &mut self.nav, screen, input);
        let len = self.nav.back_stack.len();
        // A push/pop can replace an instance. Between stack edits only a
        // retreating depth can retire outgoing entries. In particular, idle
        // and forward frames need no scans of all three per-entry maps.
        if len != self.presented_len
            || previous != self.display.current_id()
            || self.display.driver().depth() < depth
        {
            self.retain_presented_pages();
        }
        self.presented_len = len;
    }

    fn retain_presented_pages(&mut self) {
        self.pages.retain(|id, _| self.display.contains(*id));
        self.anchors.retain(|id, _| self.display.contains(*id));
        self.lifecycle.retain(|id| self.display.contains(id));
    }

    /// Lay out the shell before the entry above it, so a returning expansion
    /// sees the live placement after scrolling, resizing or filtering.
    pub fn present(&mut self, ctx: &Context, p: Palette, shell: impl FnOnce(&mut Self)) -> bool {
        let viewport = ctx.available_rect();
        // The caption has already reserved its physical-pixel-aligned strip.
        // Capture it before the shell or the navigation rail takes any space.
        // Keep the same scope across fullscreen changes so open popup ids survive.
        let frame = miuix::WindowComponentFrame {
            insets: miuix::SafeInsets {
                top: (viewport.top() - ctx.screen_rect().top()).max(0.),
                ..Default::default()
            },
            ..Default::default()
        };
        let mut screen = viewport;
        screen.min.x += self.start_inset.max(0.).min(screen.width());
        let previous = self.display.current_id();
        let inner_owner = previous.filter(|id| {
            self.nav.current() == Some(&NESTED_ROUTE)
                && self
                    .pages
                    .get(id)
                    .is_some_and(|page| page.inner.back_stack.len() > 1)
        });
        self.display.swipe_enabled = self.swipe_back;
        self.display.system_back_enabled = inner_owner.is_none();
        // AppNavHost gives ExpansionDetail its own transition. It controls
        // its exit, but an ordinary push above it uses the new top's motion.
        let pushing = self.nav.back_stack.len() > self.presented_len;
        self.display.cross_activity = self.style == 1
            && self.pending.is_none()
            && (pushing || !previous.is_some_and(|id| self.anchors.contains_key(&id)));
        self.update_display(ctx, screen, true);
        let current = self.display.current_id();
        // The logical top owns Back even if a multi-pop has yet to bring
        // its card back into the visible window. Dispatch before painting
        // and before the outer transition shield filters pointer input.
        let inner_owner = inner_owner.filter(|id| Some(*id) == current);
        if let Some(id) = inner_owner
            && let Some(page) = self.pages.get_mut(&id)
        {
            page.update_inner(ctx, screen, true);
        }
        if let Some(source) = self.pending.take()
            && let Some(target) = current
            && previous != current
        {
            self.anchors.insert(target, source);
        }
        let blocked = self.display.blocks_input();
        if blocked || (previous.is_some() && previous != self.display.current_id()) {
            // Release focus from the old owner once. A newly revealed text
            // field can then keep focus through the rest of the transition.
            ctx.memory_mut(|m| {
                if let Some(id) = m.focused() {
                    m.surrender_focus(id);
                }
            });
        }
        let moving = self.display.driver().phase() != NavPhase::Idle;
        if !moving {
            self.covered_home = None;
        }
        let (home, upper) = {
            let mut layers = self.display.layers();
            (
                layers.next().filter(|layer| layer.index == 0),
                layers.next(),
            )
        };
        let expansion = upper.as_ref().and_then(|layer| self.anchors.get(&layer.id));
        let depth = self.display.driver().depth();
        if let (Some(source), Some(layer)) = (expansion, &upper) {
            source.request_live_at(ctx, 1. + depth - layer.index as f32);
        }
        let cross = (self.style == 1 && expansion.is_none() && upper.is_some())
            .then(|| self.display.cross_activity_sample(ctx, screen));
        // Home is entry zero. On the first pop frame its relative depth
        // is exactly one, still parked behind the departing page.
        let lower = cross
            .filter(|_| home.is_some())
            .map(|s| s.frame_at_depth(depth, false));
        let transform = match (home.as_ref(), lower) {
            (Some(_), Some(frame)) => frame.transform(screen),
            (Some(layer), _) if expansion.is_none() => {
                TSTransform::from_translation(vec2(layer.translation * screen.width(), 0.))
            }
            _ => TSTransform::IDENTITY,
        };
        ctx.set_transform_layer(LayerId::background(), transform);
        let has_home = home.is_some();
        // Home normally paints the entire background. A pushed destination
        // covers only the content pane. Fill the exposed rail gutter before
        // any page widget requests the shared glass capture, or it records
        // the GPU clear color instead of the page surface.
        if !has_home && screen.left() > viewport.left() {
            let gutter = egui::Rect::from_min_max(viewport.min, screen.left_bottom());
            egui::Painter::new(ctx.clone(), LayerId::background(), gutter).rect_filled(
                gutter,
                0.,
                p.page_surface,
            );
        }
        let home_interactive = home.as_ref().is_some_and(|layer| layer.interactive);
        let home_opacity = if expansion.is_some() {
            1.
        } else {
            lower.map_or_else(|| home.as_ref().map_or(1., |l| l.opacity), |f| f.opacity)
        };
        let upper_id = upper.map(|layer| layer.id);
        if !moving && has_home {
            shell(self);
            return false;
        }
        let shield = self.transition_shield();
        if blocked || shield {
            ctx.input_mut(|i| {
                i.raw_scroll_delta = Vec2::ZERO;
                i.smooth_scroll_delta = Vec2::ZERO;
                i.events.retain(|e| {
                    !matches!(
                        e,
                        egui::Event::Touch { .. } | egui::Event::MouseWheel { .. }
                    )
                });
            });
        }
        if cross.is_some() {
            // AOSP moves both pages. Paint a stationary surface in the space
            // revealed by the drift, even if Home itself has a layer transform.
            // Include the stationary surface beneath a glass sidebar even
            // when the moving Home layer is clipped to the content pane.
            let backdrop = if has_home {
                ctx.available_rect()
            } else {
                screen
            };
            let bounds = transform.inverse() * backdrop;
            egui::Painter::new(ctx.clone(), LayerId::background(), bounds)
                .rect_filled(bounds, 0., p.surface);
        }
        let (corner_clip, squircle) = (self.corner_clip, self.squircle);
        let render_home = || {
            if home_interactive && !shield {
                shell(self);
            } else {
                self.paint_covered_home(ctx, shell);
            }
        };
        if lower.is_some() {
            transition::show_cross_activity_home(
                ctx,
                screen,
                depth,
                transform,
                corner_clip,
                squircle,
                render_home,
            );
        } else if has_home {
            render_home();
        }
        let id = Id::new("component-viewport");
        let overlay = LayerId::new(Order::Middle, id);
        if has_home {
            ctx.move_to_top(overlay);
        }
        // Keep leaving widgets on Home's layer for hit testing, and lift
        // only their paint commands over the shell after layout.
        let background = LayerId::background();
        let saved = (home_interactive && !shield)
            .then(|| ctx.graphics_mut(|g| std::mem::take(g.entry(background))));
        let layer_id = if has_home && saved.is_none() {
            overlay
        } else {
            background
        };
        let mut host = Ui::new(
            ctx.clone(),
            id,
            miuix::Squircle::new(self.squircle)
                .attach(UiBuilder::new().layer_id(layer_id).max_rect(screen)),
        );
        host.spacing_mut().item_spacing = Vec2::ZERO;
        if has_home && home_opacity < 1. {
            host.painter().rect_filled(
                screen,
                0.,
                p.page_surface.gamma_multiply(1. - home_opacity),
            );
        }
        let transition = Transition {
            screen,
            palette: p,
            upper_id,
            // The shell may mutate Routes. Reborrow the original anchor
            // afterwards instead of cloning its contour and texture leases.
            expansion: upper_id.and_then(|id| self.anchors.get(&id)),
            cross,
            driver: self.display.driver(),
            dim: self.dim,
            corner_clip: self.corner_clip,
            squircle: self.squircle,
        };
        for mut layer in self.display.layers().filter(|layer| layer.index != 0) {
            let page = self
                .pages
                .entry(layer.id)
                .or_insert_with(|| Destination::new(layer.id, layer.key));
            if *layer.key == NESTED_ROUTE && Some(layer.id) != inner_owner {
                page.update_inner(ctx, screen, false);
            }
            page.show_top_app_bar = self.show_top_app_bar;
            page.title_obstruction = self.title_obstruction;
            page.bar_top = self.bar_top;
            page.search_insets = self.search_insets;
            page.glass_top = self.glass_top;
            page.blur = self.blur;
            page.expand_rows = self.style == 2;
            page.squircle = self.squircle;
            if shield {
                layer.interactive = false;
            }
            transition.show(&mut host, &mut self.lifecycle, layer, |ui, layer| {
                frame.scope(ui, |ui| page.show(ui, p, layer, &mut self.nav));
            });
            if let Some(origin) = page.selected.take() {
                self.pending = Some(origin);
            }
        }
        // A header click or "Pop all" edits the logical stack during paint.
        // Reconcile a newly revealed nested page now, without reading the
        // same event twice. Its ID must already own the next frame's Back.
        if self.nav.back_stack.len() < self.presented_len
            && self.nav.current() == Some(&NESTED_ROUTE)
        {
            self.update_display(ctx, screen, false);
        }
        if shield {
            host.interact(
                screen,
                id.with("transition-shield"),
                Sense::click_and_drag(),
            );
        } else if blocked {
            self.display.shield(&mut host, screen);
        }
        drop(host);
        if let Some(saved) = saved {
            ctx.graphics_mut(|graphics| {
                let leaving = std::mem::replace(graphics.entry(background), saved);
                *graphics.entry(overlay) = leaving;
            });
        }
        !has_home
    }
}

impl Destination {
    fn show(
        &mut self,
        ui: &mut Ui,
        p: Palette,
        layer: &NavLayer<'_, &'static str>,
        nav: &mut NavController<&'static str>,
    ) {
        let route = *layer.key;
        let chrome = header::Header::new(self);
        let routed_back = match route {
            "MultiScaffold Test" => Some(self.multi.show(ui, chrome)),
            "Overscroll + Load More Test" => {
                Some(self.load_more.get_or_insert_default().show(ui, chrome))
            }
            "PullToRefresh" => Some(
                self.examples
                    .get_or_insert_default()
                    .show_refresh_styled(ui, chrome),
            ),
            _ => None,
        };
        if let Some(back) = routed_back {
            if back && layer.interactive && nav.pop() {
                ui.ctx().request_repaint();
            }
            return;
        }
        if route == "Glass Component" {
            let glass = self.glass.get_or_insert_default();
            glass.squircle = self.squircle;
            glass.blur = self.blur;
            glass.title_obstruction = self.title_obstruction;
            glass.bar_top = self.bar_top;
            glass.search_insets = self.search_insets;
            if glass.show(ui, self.effects.get_or_insert_default()) && layer.interactive {
                nav.pop();
                ui.ctx().request_repaint();
            }
            return;
        }
        let mut navigation_title = self.navigation_title.take();
        let title = match route {
            "Navigation test" | "Expansion detail" => navigation_title
                .get_or_insert_with(|| {
                    let parents = nav
                        .back_stack
                        .iter()
                        .take(layer.index)
                        .filter(|route| !matches!(**route, "Navigation test" | "Expansion detail"))
                        .count();
                    let depth = layer.index + 1 - parents;
                    format!("Navigate Test {depth}")
                })
                .as_str(),
            NESTED_ROUTE => "Nested Navigation",
            _ => route,
        };
        let back = chrome.show(ui, route, title, |ui| {
            match route {
                NESTED_ROUTE => self.show_nested(ui, p, nav),
                "Navigation test" | "Expansion detail" => self.navigation_page(ui, nav),
                route if route.ends_with("Blur") => {
                    Frame::NONE
                        .inner_margin(egui::Margin::same(12))
                        .show(ui, |ui| {
                            self.effects.get_or_insert_default().show(ui, route)
                        });
                    ui.add_space(12.);
                }
                _ => {
                    let output = self
                        .examples
                        .get_or_insert_default()
                        .show_content(ui, route);
                    if let Some(text) = output.message {
                        self.message = Some(Snackbar::new(text));
                    }
                    return output.page_edge;
                }
            }
            None
        });
        self.navigation_title = navigation_title;
        if let Some(examples) = self.examples.as_mut() {
            examples.show_overlay(ui, route);
        }
        // Header Back always addresses this outer entry. A departing copy of
        // the same route must not pop a newly pushed entry during a handoff.
        if back
            && layer.interactive
            && nav.back_stack.len() == layer.index + 1
            && nav.current() == Some(layer.key)
            && nav.pop()
        {
            ui.ctx().request_repaint();
        }
        if layer.interactive
            && let Some(msg) = &mut self.message
            && msg.show(ui.ctx()).finished
        {
            self.message = None;
        }
    }

    fn navigation_page(&mut self, ui: &mut Ui, nav: &mut NavController<&'static str>) {
        if let Some((steps, origin)) = navigation::continuous(ui, self.expand_rows) {
            if steps == 0 {
                nav.pop_until(|route| !matches!(*route, "Navigation test" | "Expansion detail"));
            } else {
                self.selected = origin;
                for _ in 0..steps {
                    nav.push("Navigation test");
                }
            }
            ui.ctx().request_repaint();
        }
        if let Some(origin) = expansion::section(ui, self.squircle) {
            self.selected = Some(origin);
            nav.push("Expansion detail");
            ui.ctx().request_repaint();
        }
        navigation::details(ui);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, PointerButton, Pos2, pos2};

    fn escape() -> Vec<Event> {
        [true, false]
            .map(|pressed| Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Modifiers::NONE,
            })
            .into()
    }

    fn draw_with_hit(
        ctx: &Context,
        routes: &mut Routes,
        time: f64,
        events: Vec<Event>,
    ) -> (bool, bool) {
        let mut root = false;
        let mut clicked = false;
        let _ = ctx.run(
            egui::RawInput {
                time: Some(time),
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420., 840.))),
                events,
                ..Default::default()
            },
            |ctx| {
                root = !routes.show(ctx, Palette::LIGHT);
                if root {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let hit = ui.interact(ui.max_rect(), Id::new("root-hit"), Sense::click());
                        clicked |= hit.clicked();
                        if hit.clicked() {
                            hit.request_focus();
                        }
                    });
                }
            },
        );
        (root, clicked)
    }

    fn draw(ctx: &Context, routes: &mut Routes, time: f64, events: Vec<Event>) -> bool {
        let (root, clicked) = draw_with_hit(ctx, routes, time, events);
        assert!(!clicked, "a press leaked through the moving page");
        root
    }

    fn click() -> Vec<Event> {
        [true, false]
            .map(|pressed| Event::PointerButton {
                pos: pos2(210.0, 300.0),
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            })
            .into()
    }

    #[test]
    fn home_gets_input_and_keeps_focus_while_the_leaving_page_is_visible() {
        let ctx = Context::default();
        let mut routes = Routes::default();
        assert!(draw(&ctx, &mut routes, 0.0, vec![]));
        routes.open("Navigation test").unwrap();
        draw(&ctx, &mut routes, 0.1, vec![]);
        assert!(draw(&ctx, &mut routes, 0.2, click()));
        assert!(!draw(&ctx, &mut routes, 0.7, vec![]));
        let id = routes.display.current_id().unwrap();
        draw(&ctx, &mut routes, 0.8, escape());
        assert_eq!(routes.nav.current(), Some(&"Home"));
        assert!(draw(&ctx, &mut routes, 0.88, vec![]));
        assert!(routes.pages.contains_key(&id));
        // The center is still inside both pages. The leaving page must
        // remain visually in front while Home receives the press.
        let layer = routes.display.layers().last().unwrap();
        assert!(layer.removing && layer.translation < 0.5);
        assert_eq!(
            draw_with_hit(&ctx, &mut routes, 0.89, click()),
            (true, true)
        );
        assert!(draw(&ctx, &mut routes, 1.0, vec![]));
        assert_eq!(ctx.memory(|m| m.focused()), Some(Id::new("root-hit")));
        assert!(draw(&ctx, &mut routes, 1.4, vec![]));
        assert!(!routes.pages.contains_key(&id));
        assert!(
            ctx.layer_transform_to_global(LayerId::background())
                .is_none()
        );
    }

    #[test]
    fn revealed_inner_stack_can_handle_back_before_the_outer_pop_finishes() {
        let ctx = Context::default();
        let mut routes = Routes::default();
        routes.open("Nested Navigation Test").unwrap();
        draw(&ctx, &mut routes, 0.0, vec![]);
        let page = routes.display.current_id().unwrap();
        routes.pages.get_mut(&page).unwrap().inner.push(2);
        draw(&ctx, &mut routes, 0.1, vec![]);
        draw(&ctx, &mut routes, 0.7, vec![]);
        routes.open("Navigation test").unwrap();
        draw(&ctx, &mut routes, 0.8, vec![]);
        draw(&ctx, &mut routes, 1.4, vec![]);
        draw(&ctx, &mut routes, 1.5, escape());
        assert_eq!(routes.display.current_id(), Some(page));
        draw(&ctx, &mut routes, 1.58, escape());
        assert_eq!(routes.display.driver().phase(), NavPhase::Programmatic);
        assert_eq!(routes.display.current_id(), Some(page));
        assert_eq!(routes.pages[&page].inner.current(), Some(&1));
    }

    #[test]
    fn outer_page_temporarily_takes_back_ownership_from_inner_stack() {
        let ctx = Context::default();
        ctx.style_mut(|style| style.animation_time = 0.);
        let mut routes = Routes::default();
        routes.open("Nested Navigation Test").unwrap();
        draw(&ctx, &mut routes, 0.0, vec![]);
        let page = routes.display.current_id().unwrap();
        routes.pages.get_mut(&page).unwrap().inner.push(2);
        draw(&ctx, &mut routes, 0.1, vec![]);
        routes.open("Navigation test").unwrap();
        draw(&ctx, &mut routes, 0.2, vec![]);
        draw(&ctx, &mut routes, 0.3, escape());
        assert_eq!(routes.display.current_id(), Some(page));
        assert_eq!(routes.pages[&page].inner.current(), Some(&2));
        draw(&ctx, &mut routes, 0.4, escape());
        assert_eq!(routes.display.current_id(), Some(page));
        assert_eq!(routes.pages[&page].inner.current(), Some(&1));
        assert!(draw(&ctx, &mut routes, 0.5, escape()));
    }
    #[test]
    fn expansion_sources_match_the_visible_ends_of_each_catalog_card() {
        for (filter, title, expected) in [
            ("other", "Navigation test", [16., 16., 0., 0.]),
            ("other", NESTED_ROUTE, [0.; 4]),
            ("other", "Overscroll + Load More Test", [0., 0., 16., 16.]),
            ("nested", NESTED_ROUTE, [16.; 4]),
        ] {
            let ctx = Context::default();
            let mut routes = Routes {
                style: 2,
                ..Default::default()
            };
            let mut frame = |events| {
                ctx.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420., 640.))),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            routes.links(ui, filter, |_| {});
                        });
                    },
                )
            };
            let output = frame(vec![]);
            let position = |name| {
                output.shapes.iter().find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == name => {
                        Some(t.visual_bounding_rect().center())
                    }
                    _ => None,
                })
            };
            let pos = position(title).unwrap();
            assert!(position("A NavDisplay nested inside an entry").is_some());
            for pressed in [true, false] {
                frame(vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ]);
            }
            assert_eq!(routes.current_route(), title);
            assert!(
                matches!(routes.pending.unwrap().shape, NavSourceShape::Corners(r) if r == expected)
            );
        }
    }

    // These routes own their scroll containers, but must use the same
    // window breakpoints and compact-title clearance as ComponentPage.
    const CUSTOM_HEADERS: [(&str, &str, &str); 3] = [
        ("PullToRefresh", "PullToRefresh", "Pull Progress"),
        ("MultiScaffold Test", "Multi-Scaffold Test", "Top Left"),
        (
            "Overscroll + Load More Test",
            "Overscroll + Load More",
            "Item 1",
        ),
    ];

    fn route_label(
        route: &str,
        text: &str,
        glass: bool,
        size: Vec2,
        inset: f32,
        obstruction: Option<f32>,
    ) -> Rect {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut routes = Routes {
            glass_top: glass,
            start_inset: inset,
            title_obstruction: obstruction,
            ..Default::default()
        };
        routes.open(route).unwrap();
        let mut frame = |time| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                    time: Some(time),
                    ..Default::default()
                },
                |ctx| {
                    routes.show(ctx, Palette::LIGHT);
                },
            )
        };
        frame(0.);
        frame(1.)
            .shapes
            .iter()
            .find_map(|shape| {
                let egui::Shape::Text(label) = &shape.shape else {
                    return None;
                };
                let rect = label.galley.rect.translate(label.pos.to_vec2());
                (label.galley.text() == text && shape.clip_rect.contains(rect.center()))
                    .then_some(rect)
            })
            .unwrap_or_else(|| panic!("missing {text} in {route}, glass={glass}, window={size:?}"))
    }

    #[test]
    fn custom_headers_follow_the_window_ratio_even_in_a_narrow_pane() {
        for (route, _, body) in CUSTOM_HEADERS {
            // Keep the content width constant, so the hint above Item 1
            // always wraps identically. Only the title height can change.
            let sample = |glass, width, height| {
                route_label(route, body, glass, vec2(width, height), width - 420., None).top()
            };
            let pinned = sample(true, 900., 720.);
            for glass in [true, false] {
                let expanded = sample(glass, 420., 840.);
                assert!(expanded > pinned, "{route}, glass={glass}");
                for (width, height, wide) in [
                    (599., 600., false),
                    (600., 719., true),
                    (600., 720., false),
                    (660., 791., true),
                    (660., 792., false),
                    (839., 1050., false),
                    (840., 1050., true),
                ] {
                    assert_eq!(
                        sample(glass, width, height),
                        if wide { pinned } else { expanded },
                        "{route}, glass={glass}, {width}x{height}"
                    );
                }
            }
        }
    }

    #[test]
    fn custom_headers_keep_their_compact_title_before_the_sidebar() {
        let size = vec2(1024., 768.);
        let edge = 400.;
        for (route, title, _) in CUSTOM_HEADERS {
            for glass in [true, false] {
                let free = route_label(route, title, glass, size, 0., None);
                let clear = route_label(route, title, glass, size, 0., Some(edge));
                assert!(free.center().x > edge, "{route}, glass={glass}, {free:?}");
                assert!(clear.right() <= edge, "{route}, glass={glass}, {clear:?}");
            }
        }
    }

    #[test]
    fn each_route_opens_and_returns_to_home() {
        let ctx = egui::Context::default();
        let mut r = Routes::default();
        assert!(r.open("invalid").is_err());
        for &name in GROUPS.iter().flat_map(|(_, links)| links.iter()) {
            r.open(name).unwrap();
            for index in 0..4 {
                let mut input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420., 840.))),
                    ..Default::default()
                };
                if index == 3 {
                    input.events = escape();
                }
                let _ = ctx.run(input, |ctx| {
                    r.show(ctx, Palette::LIGHT);
                });
            }
            assert_eq!(r.nav.current(), Some(&"Home"), "{name}");
        }
    }
}
