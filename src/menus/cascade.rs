// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from CascadingListPopupLayout.kt and CascadingMorphContent.kt.

use super::{
    CascadingDropdownResponse, Items, MenuLayout, MenuPlacement, Options, Row, focus_start,
    host::Host, morph::Morph, popup_activation, request_window, rows::*,
};
use crate::{
    Colors, ListPopupAlign, PopupPositionProvider,
    list_popup::{
        Motion, RecordedRows, Visibility, fit_recording, paint_thumb, replay_rows,
        store_popup_with_input, viewport_key,
    },
    nav::{NavFilter, NavSourceShape},
};
use egui::{
    Area, Color32, Context, Id, Key, LayerId, Modifiers, Order, Popup, Rect, Response, ScrollArea,
    Sense, Shape, Ui, UiBuilder, Vec2, emath::TSTransform, layers::ShapeIdx,
    scroll_area::ScrollBarVisibility, vec2,
};

type Index = (usize, usize);
type Activation = (usize, usize, Option<usize>);
pub(super) type Surface<'a> = dyn Fn(&egui::Painter, Rect, &[egui::Pos2]) + 'a;

mod popup;

/// A two-level popup attached to an existing widget. Keep calling
/// [Self::show] during dismissal so the exit animation and its callback finish.
///
/// ```
/// use miuix::{DropdownEntry, DropdownItem, OverlayCascadingListPopup};
/// fn sort_menu(ui: &mut egui::Ui, open: &mut bool, sort: &mut usize) {
///     let anchor = ui.button("Actions");
///     let choices = [DropdownItem::new("Name"), DropdownItem::new("Date")];
///     let items = [DropdownItem::new("Sort by").children(&choices)];
///     let entries = [DropdownEntry::new(&items)];
///     let result = OverlayCascadingListPopup::new(&anchor, &entries).open(open).show(ui);
///     if let Some((0, 0, Some(index))) = result.activated {
///         *sort = index;
///     }
/// }
/// ```
#[must_use = "Call show every frame"]
pub struct CascadingListPopup<'a> {
    response: Response,
    items: Options<'a>,
    visibility: Visibility<'a>,
    window: bool,
    root_scaffold: bool,
    bounds: Rect,
    align: ListPopupAlign,
    rtl: Option<bool>,
    margin: Option<egui::epaint::MarginF32>,
    provider: Option<&'a PopupPositionProvider<'a>>,
    dim: bool,
    min_width: f32,
    max_height: f32,
    collapse: bool,
    back: f32,
    pub(super) surface: Option<Box<Surface<'a>>>,
    pub(super) expansion: Option<Box<dyn FnOnce(bool) + 'a>>,
    item_click: Option<Box<dyn FnOnce(Activation) + 'a>>,
    dismiss: Option<Box<dyn FnOnce() + 'a>>,
    finished: Option<Box<dyn FnOnce() + 'a>>,
}

/// The default overlay host for [CascadingListPopup].
pub type OverlayCascadingListPopup<'a> = CascadingListPopup<'a>;

/// Supply the host's offscreen compositor to clip text and backgrounds together.
pub fn set_popup_filter(ctx: &Context, filter: NavFilter) {
    ctx.data_mut(|d| d.insert_temp(Id::new("miuix.popup.filter"), filter));
}
pub(crate) fn popup_filter(ctx: &Context) -> Option<NavFilter> {
    ctx.data(|d| d.get_temp(Id::new("miuix.popup.filter")))
}
#[derive(Default, Clone)]
struct State {
    motion: Motion,
    morph: Morph,
    open: Option<Index>,
    displayed: Option<Index>,
    focus_pending: bool,
    back_requested: bool,
    back_on_child: Option<bool>,
    input_transform: TSTransform,
    input_bounds: Option<Rect>,
    primary: Option<Panel>,
    child: Option<Panel>,
    primary_scroll: Option<Id>,
    child_scroll: Option<Id>,
    child_geometry: Option<(super::CascadingMenuLayout, bool, bool)>,
}
#[derive(Clone)]
struct Panel {
    layout: MenuLayout,
    rect: Rect,
    radius: [f32; 4],
    corners: crate::Squircle,
    fill: Color32,
    rows: RecordedRows,
}

#[derive(Clone, Copy)]
struct PanelMotion {
    progress: f32,
    alpha: f32,
    fit: TSTransform,
}

fn panel_transform(layout: MenuLayout, progress: f32, scale: f32) -> (TSTransform, Rect) {
    let (enter, reveal) = layout.reveal(progress);
    let local = TSTransform::new(layout.pivot.to_vec2() * (1. - scale), scale);
    (enter * local, reveal)
}

impl Panel {
    fn capture(
        ui: &Ui,
        start: ShapeIdx,
        layout: MenuLayout,
        rect: Rect,
        radius: [f32; 4],
        fill: Color32,
        previous: Option<Self>,
    ) -> Self {
        Self {
            layout,
            rect,
            radius,
            corners: crate::Squircle::of(ui),
            fill,
            rows: RecordedRows::capture(
                ui.ctx(),
                ui.layer_id(),
                start.0,
                rect,
                previous.map(|panel| panel.rows),
            ),
        }
    }

    fn paint(
        &self,
        painter: &egui::Painter,
        motion: PanelMotion,
        scale: f32,
        primary_mask: Option<Color32>,
        surface: Option<&Surface<'_>>,
    ) {
        let PanelMotion {
            progress,
            alpha,
            fit,
        } = motion;
        if progress <= 0. || alpha <= 0. {
            return;
        }
        let (enter, reveal) = panel_transform(self.layout, progress, scale);
        let transform = fit * enter;
        let rect = (transform * self.rect).intersect(fit * reveal);
        if !rect.is_positive() {
            return;
        }
        let radii = self.radius.map(|v| v * transform.scaling);
        let path = NavSourceShape::Corners(radii).outline(rect, self.corners.enabled());
        if path.len() < 3 {
            return;
        }
        if primary_mask.is_some() && surface.is_none() {
            let px = |v: f32| (v * transform.scaling).round() as u8;
            painter.add(
                egui::epaint::Shadow {
                    blur: px(24.),
                    offset: [0, px(6.) as i8],
                    color: Color32::from_black_alpha((46. * alpha) as u8),
                    ..Default::default()
                }
                .as_shape(rect, px(16.)),
            );
        }
        let filter = popup_filter(painter.ctx());
        let mut painter = painter.with_clip_rect(rect);
        let start = painter.add(Shape::Noop);
        if filter.is_none() {
            painter.set_opacity(alpha);
        }
        if let Some(surface) = surface {
            surface(&painter, rect, &path);
        } else {
            painter.add(Shape::convex_polygon(
                path.clone(),
                self.fill,
                egui::Stroke::NONE,
            ));
        }
        // The child morph keeps moving after dismiss. Translate its recorded
        // rows during replay so the frozen text and clips stay unchanged.
        let shift = TSTransform::from_translation(self.rect.min - self.rows.host.min);
        replay_rows(&painter, &self.rows.shapes, rect, transform * shift);
        if let Some(mask) = primary_mask
            && mask.a() > 0
        {
            painter.add(Shape::convex_polygon(
                path.clone(),
                mask,
                egui::Stroke::NONE,
            ));
        }
        if let Some(filter) = filter {
            filter(&painter, start, &path, alpha);
        }
    }
}

// egui resolves wheel hover against registered Areas. The transformed row
// layer is a sublayer of the host Area, so ScrollArea's direct layer check
// misses it. Route only wheel input over the exposed, interactive panel.
fn panel_wheel(panel: &Ui) -> f32 {
    if !panel.is_enabled() || panel.input(|i| i.smooth_scroll_delta == Vec2::ZERO) {
        return 0.;
    }
    let layer = panel.layer_id();
    let Some(host) = panel.memory(|m| m.areas().parent_layer(layer)) else {
        return 0.;
    };
    let ctx = panel.ctx();
    let transform = ctx.layer_transform_to_global(layer).unwrap_or_default();
    if !ctx.rect_contains_pointer(host, transform * panel.clip_rect()) {
        return 0.;
    }
    let delta = panel.input_mut(|i| std::mem::take(&mut i.smooth_scroll_delta));
    if panel.style().always_scroll_the_only_direction {
        delta.x + delta.y
    } else {
        delta.y
    }
}

/// A measured list may be taller than the animated viewport. Lay out once at
/// its final width, then clip the recording instead of reflowing the labels.
fn panel<R>(
    root: &mut Ui,
    id: Id,
    rect: Rect,
    clip: Rect,
    rtl: bool,
    active: bool,
    content: impl FnOnce(&mut Ui) -> R,
) -> (R, Id) {
    let mut panel = root.new_child(
        UiBuilder::new()
            .max_rect(rect)
            .id_salt(id)
            .ui_stack_info(super::direction_info(rtl)),
    );
    panel.set_clip_rect(root.clip_rect().intersect(clip));
    panel.set_width(rect.width());
    if !active {
        // Keep the closing panel visible while releasing pointer and keyboard focus.
        panel.disable();
        panel.set_opacity(1.);
    }
    panel.spacing_mut().item_spacing = Vec2::ZERO;
    let wheel = panel_wheel(&panel);
    let scroll = ScrollArea::vertical()
        // Wheel packets have already been smoothed by egui.
        .animated(wheel == 0. && panel.style().animation_time > 0.)
        .id_salt(viewport_key(root.ctx(), id))
        .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden)
        .scroll_source(if active {
            egui::scroll_area::ScrollSource::ALL
        } else {
            egui::scroll_area::ScrollSource::NONE
        })
        .min_scrolled_height(0.)
        .max_height(rect.height())
        .auto_shrink([false, true])
        .show(&mut panel, |ui| {
            ui.set_width(rect.width());
            ui.shrink_clip_rect(clip);
            if wheel != 0. {
                ui.scroll_with_delta(vec2(0., wheel));
            }
            super::with_menu(ui, id, content)
        });
    paint_thumb(&panel, &scroll, Colors::of(&panel).on_surface, rtl);
    (scroll.inner, scroll.id)
}

fn start(ui: &Ui) -> ShapeIdx {
    ui.ctx().graphics_mut(|g| g.entry(ui.layer_id()).next_idx())
}

impl State {
    // Only the top panel owns pointer input. Its hit targets move with the
    // same reveal and scale as the recording. The backdrop stays stationary.
    fn input_clip(&mut self, ui: &Ui, layout: MenuLayout, rect: Rect, scale: f32) -> Rect {
        let (transform, reveal) = panel_transform(layout, self.motion.values().0, scale);
        if transform != self.input_transform {
            ui.ctx().set_transform_layer(ui.layer_id(), transform);
            self.input_transform = transform;
        }
        let visible = (transform * rect).intersect(reveal);
        self.input_bounds = Some(visible);
        rect.intersect(transform.inverse() * visible)
    }

    fn prepare_exit(&mut self, ctx: &Context, screen: Rect) -> TSTransform {
        // Both panels share one fit so the shrinking child still meets its
        // anchor after a resize. The child's layout includes the full morph.
        let mut bounds = Rect::NOTHING;
        for panel in [&mut self.primary, &mut self.child].into_iter().flatten() {
            panel.rows.refresh(ctx);
            bounds = bounds.union(panel.layout.rect);
        }
        if !bounds.is_positive() || !screen.is_positive() || screen.contains_rect(bounds) {
            return TSTransform::IDENTITY;
        }
        let scale = fit_recording(bounds.size(), screen.size());
        let last = (screen.max - bounds.size() * scale).max(screen.min);
        let origin = bounds.min.clamp(screen.min, last);
        TSTransform::new(origin.to_vec2() - bounds.min.to_vec2() * scale, scale)
    }

    fn release_child(&mut self, ctx: &Context) {
        self.child = None;
        self.child_geometry = None;
        if let Some(id) = self.child_scroll.take() {
            ctx.data_mut(|d| d.remove::<egui::scroll_area::State>(id));
        }
    }

    fn collapse(&mut self, ctx: &Context, id: Id) {
        if let Some(index) = self.open.take() {
            ctx.memory_mut(|m| m.request_focus(id.with(index)));
            ctx.request_repaint();
        }
    }
    fn layout(
        &mut self,
        ui: &mut Ui,
        anchor: &Response,
        placement: MenuPlacement,
        provider: Option<&PopupPositionProvider<'_>>,
        rows: &[Row<'_>],
        options: Options<'_>,
    ) -> Option<Activation> {
        let colors = options.colors;
        let id = Popup::default_response_id(anchor);
        let fill = Colors::of(ui).surface_container;
        let (t, _) = self.morph.values();
        let constraints = placement.constraints();
        let width = menu_width(ui, rows).clamp(constraints.min.x, constraints.max.x);
        let mut primary = RowList::primary(ui, rows, width);
        let position = placement.primary_position(primary.size);
        let rtl = position.rtl;
        let layout = position.resolve(provider);
        let rect = layout.rect;
        let primary_clip = if self.open.is_none() {
            self.input_clip(
                ui,
                layout,
                rect,
                super::CascadingPopupDefaults::primary_scale(t),
            )
        } else {
            rect
        };
        let mut activated = None;
        let begin = start(ui);
        if self.focus_pending && ui.is_enabled() && !ui.is_sizing_pass() {
            focus_start(ui.ctx(), id, rows);
            self.focus_pending = false;
        }
        let (selected, scroll) = panel(
            ui,
            id,
            rect,
            primary_clip,
            rtl,
            ui.is_enabled() && self.open.is_none(),
            |ui| draw_list(ui, id, &mut primary, colors),
        );
        self.primary_scroll = Some(scroll);
        self.primary = Some(Panel::capture(
            ui,
            begin,
            layout,
            rect,
            [16.; 4],
            fill,
            self.primary.take(),
        ));

        let sub = id.with("children");
        let was_collapsed = self.open.is_none();
        if was_collapsed
            && let Some(index) = selected
            && let Some(row) = rows.iter().find(|r| r.index == index && r.item.enabled)
        {
            if row.item.children.is_empty() {
                activated = Some((index.0, index.1, None));
            } else {
                if self.displayed != Some(index) {
                    self.release_child(ui.ctx());
                }
                self.open = Some(index);
                self.displayed = Some(index);
                ui.ctx().request_repaint();
            }
        }
        if self.open.is_some() {
            ui.interact(rect, id.with("mask"), Sense::CLICK | Sense::DRAG);
        }
        let previous_child = self.child.take();
        if let Some(pos) = self.displayed
            && let Some(i) = rows
                .iter()
                .position(|r| r.index == pos && !r.item.children.is_empty())
            // The primary row can move after a density, font or host change.
            // Read this layout's row even when the primary panel is disabled.
            && let Some(anchor) = ui.ctx().read_response(id.with(pos)).map(|r| r.rect)
        {
            let row = rows[i];
            let children: Vec<_> = Items::Single(row.item.children)
                .rows(None)
                .map(|mut child| {
                    child.item = child.item.at(options.icons, pos, Some(child.index.1));
                    child
                })
                .collect();
            if was_collapsed && self.open.is_some() {
                // The trigger opened during primary layout. Without animation
                // the child's initial focus must see its expanded viewport,
                // not a clip only as tall as the trigger. ScrollArea commits
                // scroll_to_me immediately in this mode.
                if ui.style().animation_time <= 0. {
                    self.morph.update(ui.input(|i| i.time), true, 0., false);
                }
                if children.iter().any(|child| child.item.enabled) {
                    focus_start(ui.ctx(), sub, &children);
                } else {
                    ui.memory_mut(|m| m.request_focus(sub.with("header")));
                }
            }
            let width = secondary_width(ui, row, &children)
                .max(rect.width())
                .min(placement.constraints().max.x);
            let header_layout = Layout::header(ui, row, width);
            let mut child_list = RowList::children(ui, &children, width);
            let height = header_layout.height + divider_height(ui) + child_list.size.y;
            let data = placement.secondary(rect, anchor, vec2(width, height));
            let first = i == 0;
            let last = i + 1 == rows.len();
            let shrank = self
                .child_geometry
                .is_some_and(|(old, _, _)| data.secondary.height() < old.secondary.height());
            self.child_geometry = Some((data, first, last));
            let (t, arrow) = self.morph.values();
            let frame = data.morph(t, first, last);
            let union = MenuLayout {
                rect: data.union,
                pivot: data.union.min + data.union.size() * layout.pivot_fraction,
                ..layout
            };
            let child_clip = if self.open.is_some() {
                self.input_clip(ui, union, frame.rect, 1.)
            } else {
                frame.rect
            };
            let begin = start(ui);
            let ((header, picked), scroll) = panel(
                ui,
                sub,
                frame.content,
                child_clip,
                rtl,
                self.open.is_some(),
                |ui| {
                    let header = draw_header(
                        ui,
                        sub.with("header"),
                        row,
                        header_layout,
                        (t, arrow),
                        (data.anchor.height(), if i == 0 { 20. } else { 12. }),
                        colors,
                    );
                    draw_divider(ui);
                    let picked = draw_list(ui, sub, &mut child_list, colors);
                    if shrank && ui.is_enabled() && !header.clicked() && picked.is_none() {
                        crate::list_popup::keep_popup_focus_visible(ui);
                    }
                    (header, picked)
                },
            );
            self.child_scroll = Some(scroll);
            let radius = [
                frame.top_radius,
                frame.top_radius,
                frame.bottom_radius,
                frame.bottom_radius,
            ];
            self.child = Some(Panel::capture(
                ui,
                begin,
                union,
                frame.rect,
                radius,
                fill,
                previous_child,
            ));
            if self.open.is_some() {
                if header.clicked() {
                    self.collapse(ui.ctx(), id);
                } else if let Some((_, which)) = picked {
                    activated = Some((pos.0, pos.1, Some(which)));
                }
            }
        }
        activated
    }
}

pub(super) fn present(anchor: &Response) -> bool {
    let key = viewport_key(
        &anchor.ctx,
        Popup::default_response_id(anchor).with("cascade"),
    );
    anchor.ctx.data(|d| d.get_temp::<State>(key).is_some())
}

fn run(ui: &Ui, popup: CascadingListPopup<'_>, host: Host) -> CascadingDropdownResponse {
    let mut response = popup.response;
    let items = popup.items;
    let collapse = popup.collapse;
    let controlled = popup.visibility.controlled();
    let requested = popup.visibility.requested();
    let ctx = ui.ctx();
    let id = host.id;
    let layer = host.layer;
    let state_key = viewport_key(ctx, id.with("cascade"));
    let input = LayerId::new(layer.order, state_key);
    let stored = ctx.data_mut(|d| d.remove_temp::<State>(state_key));
    let was_open = host.is_open(ctx);
    let clicked = !controlled && response.clicked();
    if stored.is_none() && !was_open && !clicked && requested != Some(true) {
        #[cfg(feature = "accesskit")]
        super::accessibility::trigger(&response, controlled, false, None);
        return CascadingDropdownResponse {
            response,
            expanded: false,
            activated: None,
            submenu: None,
        };
    }
    let mut state = stored.unwrap_or_default();
    let was_visible = state.motion.open;
    // Match ListPopup: use the client for both measured panels and the
    // frozen exit. Keep the title strip inside the window's input barrier.
    let mut screen = host.bounds;
    if host.window
        && let Some(frame) = crate::WindowComponentFrame::of(ui)
    {
        screen = screen.intersect(frame.bounds(ctx.screen_rect()));
    }
    let allowed = response.enabled() && screen.is_positive();
    let external_close = requested == Some(false) && !clicked;
    let opening = !was_open && (clicked || (requested == Some(true) && !state.motion.open));
    let back = host.preview(ctx, popup.back, allowed && opening);
    let rows = if allowed && !external_close && (opening || was_open) {
        items.rows()
    } else {
        Vec::new()
    };
    let rows = rows.as_slice();
    let rtl = popup.rtl.unwrap_or_else(|| super::menu_rtl(ui));
    let now = ctx.input(|i| i.time);
    let animate = ctx.style().animation_time > 0.;
    let mut activated = None;
    let mut dismiss_requested = false;
    let mut side_button_parent = None;
    let child_back = if back > 0. {
        *state.back_on_child.get_or_insert(state.open.is_some())
    } else {
        state.back_on_child = None;
        false
    };
    let morph_back = if child_back { back } else { 0. };
    let back_requested = std::mem::take(&mut state.back_requested);
    let displayed_parent = state
        .displayed
        .and_then(|index| rows.iter().find(|r| r.index == index && r.item.enabled));
    let invalid_child = state.displayed.is_some()
        && displayed_parent.is_none_or(|row| row.item.children.is_empty());
    if rows.is_empty() || (was_open && clicked) {
        dismiss_requested = was_open && clicked && !rows.is_empty();
        if was_open || state.motion.open {
            host.close(ctx);
        }
    } else if opening {
        Popup::open_id(ctx, id);
        state.focus_pending = true;
    } else if was_open {
        let has_child = state.open.is_some();
        let reverse = if rtl { Key::ArrowRight } else { Key::ArrowLeft };
        let dismiss = host.takes_back(ctx)
            && ctx.input_mut(|i| {
                // Resolve a semantic back-button click before registering
                // primary rows, just as for the reverse arrow key.
                #[cfg(feature = "accesskit")]
                if has_child
                    && i.has_accesskit_action_request(
                        id.with("children").with("header"),
                        egui::accesskit::Action::Click,
                    )
                {
                    return true;
                }
                crate::nav::take_discrete_back(i)
                    || back_requested
                    || (has_child && i.consume_key(Modifiers::NONE, reverse))
            });
        // A release belongs to the previous frame's visible hit map.
        let outside = host.tap_on(ctx, Some(input)).is_some_and(|p| {
            !screen.contains(p) || state.input_bounds.is_some_and(|bounds| !bounds.contains(p))
        });
        // A live data update can remove the focused submenu. Treat this like
        // Back only while this menu owns focus, so a pending confirmation
        // cannot activate the row that replaces the child.
        let restore_focus = has_child
            && invalid_child
            && host.takes_back(ctx)
            && ctx
                .memory(|m| m.focused())
                .and_then(|focused| ctx.read_response(focused))
                .is_some_and(|hit| hit.layer_id == input);
        if dismiss || outside || restore_focus {
            if has_child || controlled {
                // Both a restored parent and a controlled menu still draw live
                // rows. Do not activate a row while requesting dismissal.
                ctx.input_mut(|input| {
                    super::consume_confirmation(input);
                    let forward = if rtl { Key::ArrowLeft } else { Key::ArrowRight };
                    input.consume_key(Modifiers::NONE, forward);
                    if input.pointer.button_pressed(egui::PointerButton::Extra1) {
                        side_button_parent = state.open;
                    }
                });
            }
            if has_child && displayed_parent.is_none() {
                // The old parent is disabled or gone. Focus a live primary row.
                state.focus_pending = true;
            } else if has_child {
                state.collapse(ctx, id);
            } else {
                dismiss_requested = true;
            }
        } else if collapse && !controlled {
            // Release the live hit targets on this pass, before registering
            // the fading picture. The next tap must reach the underlying UI.
            if let Some(parent) = state.open {
                if let Some(row) = displayed_parent {
                    let children = Items::Single(row.item.children).rows(None);
                    activated = popup_activation(ui, id.with("children"), children)
                        .map(|child| (parent.0, parent.1, Some(child.index.1)));
                }
            } else {
                // Submenu triggers must handle their key in the live layout,
                // before focus moves into the newly opened children.
                let leaves = rows
                    .iter()
                    .copied()
                    .filter(|row| row.item.children.is_empty());
                activated =
                    popup_activation(ui, id, leaves).map(|row| (row.index.0, row.index.1, None));
            }
            dismiss_requested = activated.is_some();
        }
        if dismiss_requested && !controlled {
            host.close(ctx);
        }
    }

    let mut expanded = host.is_open(ctx);
    if expanded && invalid_child {
        state.displayed = None;
        state.open = None;
        state.release_child(ctx);
        state.morph = Morph::default();
    }
    if !expanded {
        state.open = None;
    }
    state
        .morph
        .update(now, state.open.is_some(), morph_back, animate);
    if state.open.is_none() && state.morph.collapsed() {
        state.displayed = None;
        state.release_child(ctx);
    }
    let entering_back = if child_back { 0. } else { back };
    if expanded {
        host.keep_open(ctx);
        state.motion.update(now, true, entering_back, animate);
        ctx.set_sublayer(layer, input);
        let mut placement = MenuPlacement::for_popup(&response, popup.provider)
            .bounds(screen)
            .align(popup.align)
            .min_width(popup.min_width)
            .cascading(true)
            .max_height(popup.max_height)
            .rtl(rtl)
            .constrain_height_to_viewport(host.window);
        if let Some(margin) = popup.margin {
            placement = placement.margin_sides(margin);
        }
        let before = state.open;
        let selected = Area::new(layer.id)
            .order(Order::Foreground)
            .movable(false)
            .fixed_pos(host.bounds.min)
            .constrain(false)
            .fade_in(false)
            .default_size(host.bounds.size())
            .sense(Sense::click())
            .show(ctx, |area| {
                area.set_min_size(host.bounds.size());
                area.set_clip_rect(host.bounds);
                super::block_popup_background(area, id, host.bounds);
                let mut content = area.new_child(
                    crate::Squircle::of(ui)
                        .attach(UiBuilder::new().layer_id(input).max_rect(screen)),
                );
                content.shrink_clip_rect(screen);
                super::with_owner_text_styles(ui, &mut content, |panel| {
                    state.layout(panel, &response, placement, popup.provider, rows, items)
                })
            })
            .inner;
        // egui clears focus while registering a row if the pointer was
        // pressed elsewhere, even after Back consumed the side-button event.
        if let Some(index) = side_button_parent
            && state.open.is_none()
            && rows.iter().any(|r| r.index == index && r.item.enabled)
        {
            ctx.memory_mut(|m| {
                if m.focused().is_none() && m.allows_interaction(input) {
                    m.request_focus(id.with(index));
                }
            });
        }
        if controlled && state.open.is_none() && host.takes_back(ctx) {
            super::retain_popup_focus(ctx, id, rows);
        }
        host.consume_scroll(ctx);
        if before != state.open {
            state
                .morph
                .update(now, state.open.is_some(), morph_back, animate);
        }
        if let Some(choice) = selected {
            activated = Some(choice);
            if collapse {
                dismiss_requested = true;
                if controlled {
                    state.collapse(ctx, id);
                } else {
                    state.open = None;
                    expanded = false;
                    host.close(ctx);
                }
            }
        }
    }
    // Exit uses the previous drawing only. Even disabled widgets in an
    // independent foreground Ui can intercept the next tap on the owner.
    if !expanded
        && let (Some(child), Some((data, first, last))) = (&mut state.child, state.child_geometry)
    {
        let frame = data.morph(state.morph.values().0, first, last);
        child.rect = frame.rect;
        child.radius = [
            frame.top_radius,
            frame.top_radius,
            frame.bottom_radius,
            frame.bottom_radius,
        ];
    }
    if let Visibility::Bound(open) = popup.visibility {
        *open = expanded;
    }
    if was_visible != expanded
        && let Some(changed) = popup.expansion
    {
        changed(expanded);
    }
    if let Some(choice) = activated
        && let Some(click) = popup.item_click
    {
        click(choice);
    }
    if dismiss_requested && let Some(dismiss) = popup.dismiss {
        dismiss();
        if controlled {
            ctx.request_repaint();
        }
    }
    if !expanded && was_visible {
        host.release_focus(&response, Some(input), allowed);
    }
    if !expanded {
        if state.input_transform != TSTransform::IDENTITY {
            ctx.set_transform_layer(input, TSTransform::IDENTITY);
            state.input_transform = TSTransform::IDENTITY;
        }
        state.motion.update(now, false, entering_back, animate);
    }
    let submenu = state.open.filter(|_| expanded);
    #[cfg(feature = "accesskit")]
    {
        let child = id.with("children");
        if !expanded || submenu.is_some() {
            super::accessibility::hide(ctx, id);
        }
        if submenu.is_none() && state.child.is_some() {
            super::accessibility::hide(ctx, child);
        }
        super::accessibility::trigger(
            &response,
            controlled,
            expanded,
            submenu.map(|index| id.with(index)),
        );
    }
    if !state.motion.finished() {
        if host.window && screen.is_positive() {
            request_window(ctx);
        }
        let colors = Colors::of(ui);
        let (progress, alpha, dim) = state.motion.values();
        let (fraction, _) = state.morph.values();
        let painter = ctx.layer_painter(layer).with_clip_rect(screen);
        if popup.dim {
            painter.rect_filled(screen, 0., colors.window_dimming.gamma_multiply(dim));
        }
        let fit = if expanded {
            TSTransform::IDENTITY
        } else {
            state.prepare_exit(ctx, screen)
        };
        let motion = PanelMotion {
            progress,
            alpha,
            fit,
        };
        let surface = popup.surface.as_deref();
        if let Some(panel) = &state.primary {
            let mask = if submenu.is_some() {
                colors.window_dimming.gamma_multiply(0.5 * fraction)
            } else {
                Color32::TRANSPARENT
            };
            let scale = super::CascadingPopupDefaults::primary_scale(fraction);
            panel.paint(&painter, motion, scale, Some(mask), surface);
        }
        if let Some(panel) = &state.child {
            panel.paint(&painter, motion, 1., None, surface);
        }
        if state.motion.moving() || state.morph.moving() {
            ctx.request_repaint();
        }
        let scrolls = [state.primary_scroll, state.child_scroll];
        let transformed = (state.input_transform != TSTransform::IDENTITY).then_some(input);
        store_popup_with_input(ctx, state_key, Some(state), scrolls, transformed);
    } else {
        state.release_child(ctx);
        if let Some(id) = state.primary_scroll {
            ctx.data_mut(|d| d.remove::<egui::scroll_area::State>(id));
        }
        if state.primary.is_some()
            && let Some(finished) = popup.finished
        {
            finished();
        }
    }
    if activated.is_some() {
        response.mark_changed();
        ctx.request_repaint();
    }
    CascadingDropdownResponse {
        response,
        expanded,
        activated,
        submenu,
    }
}

#[cfg(test)]
mod tests;
