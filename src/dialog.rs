// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from DialogContentLayout.kt, OverlayDialog.kt and WindowDialog.kt (Apache-2.0).

//! Bottom-aligned phone dialogs and centered desktop dialogs.

#[cfg(feature = "accesskit")]
mod accessibility;
#[cfg(feature = "accesskit")]
pub(crate) use accessibility::{retire_modal, with_modal_parent};
pub(crate) mod host;
mod motion;
use crate::{
    Colors,
    geometry::squircle_shape,
    glass_dialog::{GlassDialogSurface, align_backdrop},
    nav::NavSourceShape,
    typography::{TextStyles, paint_centered_galley},
};
use egui::{
    Align, Align2, Color32, Context, Frame, Id, InnerResponse, Key, LayerId, Modal, ModalResponse,
    Order, Popup, Rect, ScrollArea, Shape, Ui, Vec2,
    emath::{GuiRounding, TSTransform},
    epaint::ClippedShape,
    layers::ShapeIdx,
    vec2,
};
use host::OverlayArea;
pub(crate) use host::has_local_dialog;
use motion::Motion;
use std::sync::Arc;

#[cfg(not(feature = "accesskit"))]
#[inline]
pub(crate) fn with_modal_parent<R>(
    _: &Context,
    _: LayerId,
    _: bool,
    content: impl FnOnce() -> R,
) -> R {
    content()
}

/// Select a dialog's animation independently of its surface or window host.
/// Both presets scale and fade centered panels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DialogMotion {
    /// Standard bottom slide and a decelerating scrim.
    #[default]
    Default,
    /// Launcher spring on entry and exit with a short linear scrim fade.
    Glass,
}

/// Adaptive modal. Use [Self::show_open] every frame for animated entry,
/// predictive back, exit and a one-shot completion signal.
pub struct Dialog<'a> {
    title: &'a str,
    summary: Option<&'a str>,
    id: Id,
    centered: Option<bool>,
    motion: DialogMotion,
    rtl: bool,
    window: bool,
    host: host::Host,
    inside: Vec2,
    outside: Vec2,
    vertical_insets: Vec2,
    horizontal_insets: Vec2,
    inset_padding: bool,
    min_body_height: f32,
    max_width: f32,
    radius: f32,
    dim: bool,
    dim_color: Option<Color32>,
    glass: Option<GlassDialogSurface>,
    before_scrim: Option<fn(&Ui)>,
    dismissible: bool,
    back: f32,
    scroll: bool,
    fill: Option<Color32>,
    surface: Option<DialogSurface>,
    title_color: Option<Color32>,
    summary_color: Option<Color32>,
}

/// The panel geometry and window tint in the current paint pass.
/// Returned shapes use screen coordinates. The host applies the panel fade.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct DialogSurfaceScope {
    /// Panel bounds after slide and scale, before clipping to the viewport.
    pub rect: Rect,
    /// Resolved radius in layout points. Multiply by `scale` when painting.
    pub corner_radius: f32,
    /// Actual window tint, transparent when dimming is disabled.
    pub scrim_color: Color32,
    /// Current scale including entry, predictive back and any fit on exit.
    pub scale: f32,
}

type DialogSurface = Arc<dyn Fn(DialogSurfaceScope) -> Shape + Send + Sync>;

#[derive(Debug)]
pub struct DialogResponse<R> {
    /// No live widgets are created during exit.
    pub inner: Option<R>,
    /// Drawn bounds including the slide and scale.
    pub rect: Option<Rect>,
    pub dismiss_requested: bool,
    /// True only on the transition to completely hidden.
    pub finished: bool,
}

#[derive(Clone, Default)]
struct State {
    motion: Motion,
    launch_frame: Option<u64>,
    picture: Option<Picture>,
    scroll: Option<Id>,
    opener: Option<Opener>,
    ime: Option<DialogIme>,
}

impl State {
    fn store(self, ctx: &Context, key: Id) {
        // Keep the frozen commands and texture leases while the owner still
        // participates, including the last visible exit and hidden-pane passes.
        // The owner or its whole viewport may disappear without a final call.
        let scroll = self.scroll;
        crate::list_popup::store_popup_state(ctx, key, self, [scroll, None]);
    }
}

// After the nested modal's first sizing pass, egui rejects focus on lower
// layers in create_widget. Keep the outer editor's IME session alive across
// that layout without opening the modal input barrier to the covered panel.
#[derive(Clone, Copy)]
struct DialogIme {
    editor: Id,
    origin: egui::Pos2,
    output: egui::output::IMEOutput,
}

impl DialogIme {
    fn covered(self, ctx: &Context, layer: LayerId) -> bool {
        let top = ctx.memory(|m| {
            m.top_modal_layer()
                .filter(|_| m.has_focus(self.editor) && !m.is_above_modal_layer(layer))
        });
        top.is_some_and(|top| BackLayer::live(ctx, top))
    }

    fn after_layout(ctx: &Context, layer: LayerId, held: Option<Self>) -> Option<Self> {
        let focus = ctx.memory(|m| m.focused());
        let output = ctx.output(|o| o.ime);
        let editor = if output.is_some() {
            focus?
        } else {
            held?.editor
        };
        if focus.is_some_and(|id| id != editor) {
            return None;
        }
        let hit = ctx.read_response(editor)?;
        if hit.layer_id != layer || !hit.enabled() || !hit.sense.is_focusable() {
            return None;
        }
        let origin = ctx.layer_transform_to_global(layer).unwrap_or_default() * hit.rect.min;
        let output = if let Some(output) = output {
            output
        } else {
            let mut ime = held?;
            if !ctx.input(|i| i.focused && !i.pointer.any_pressed() && !i.key_pressed(Key::Tab)) {
                return None;
            }
            // The covered editor can move with its panel. Save viewport
            // coordinates before Picture::paint applies this frame's motion.
            let shift = origin - ime.origin;
            ime.output.rect = ime.output.rect.translate(shift);
            ime.output.cursor_rect = ime.output.cursor_rect.translate(shift);
            if focus.is_none() {
                hit.request_focus();
            }
            ctx.output_mut(|o| o.ime = Some(ime.output));
            ime.output
        };
        Some(Self {
            editor,
            origin,
            output,
        })
    }
}

#[derive(Clone, Copy)]
struct Opener {
    id: Id,
    dialog: Option<LayerId>,
}

impl Opener {
    fn restore(self, ctx: &Context) {
        if ctx.memory(|m| m.focused().is_none())
            && !ctx.input(|i| i.pointer.any_pressed())
            && !Popup::is_any_open(ctx)
            // read_response can still find a button from a just-closed
            // parent. A second Back must not focus that hidden button.
            && self.dialog.is_none_or(|parent| BackLayer::live(ctx, parent))
            && let Some(response) = ctx.read_response(self.id)
            && response.enabled()
            && response.sense.is_focusable()
        {
            response.request_focus();
            ctx.request_repaint();
        }
    }
}

// After a synchronous close the caller may immediately unmount the dialog.
// egui still rejects focus below the previous modal during the next layout.
// Restore after that layout, using one hook shared by all dialogs in a context.
type PendingFocus = egui::mutex::Mutex<Vec<(egui::ViewportId, u64, Opener)>>;

#[derive(Default)]
struct FocusReturns(Option<Arc<PendingFocus>>);

// Hooks live on the Context and must not follow a cloned Memory.
impl Clone for FocusReturns {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl FocusReturns {
    fn schedule(ctx: &Context, opener: Opener) {
        let viewport = ctx.viewport_id();
        let pass = ctx.cumulative_pass_nr();
        let (pending, install) = ctx.data_mut(|data| {
            let slot = &mut data.get_temp_mut_or_default::<Self>(Id::NULL).0;
            let first = slot.is_none();
            (slot.get_or_insert_default().clone(), first)
        });
        {
            let mut queue = pending.lock();
            queue.retain(|&(id, _, _)| id != viewport);
            queue.push((viewport, pass, opener));
        }
        if install {
            ctx.on_end_pass(
                "miuix::dialog::focus",
                Arc::new(move |ctx| Self::finish(ctx, &pending)),
            );
        }
    }

    fn finish(ctx: &Context, pending: &PendingFocus) {
        if pending.lock().is_empty() {
            return;
        }
        let viewport = ctx.viewport_id();
        let pass = ctx.cumulative_pass_nr();
        let next = ctx.input(|input| {
            let mut queue = pending.lock();
            queue.retain(|&(id, _, _)| id == viewport || input.raw.viewports.contains_key(&id));
            let index = queue
                .iter()
                .position(|&(id, at, _)| id == viewport && at != pass)?;
            Some(queue.swap_remove(index))
        });
        if let Some((_, at, opener)) = next
            && at.wrapping_add(1) == pass
            && BackLayer::top(ctx, Some(pass)) == opener.dialog
        {
            opener.restore(ctx);
        }
    }
}

// egui chooses its top modal before the content callback runs. A modal
// closed by that callback can still be the reported top on the next pass.
// Keep only this viewport's current and previous registrations, so Back
// goes to the highest dialog whose NavigationBackHandler is still enabled.
#[derive(Clone, Copy)]
struct BackLayer {
    layer: LayerId,
    pass: u64,
    open: bool,
    local: bool,
}

// egui clones temporary values on read. Share the registry so an active
// sheet, dialog and navigation host can all check Back without copying it.
type BackLayers = Arc<Vec<BackLayer>>;

impl BackLayer {
    fn registry(ctx: &Context) -> Id {
        Id::new(("miuix.dialog.layers", ctx.viewport_id()))
    }

    fn register(self, ctx: &Context) {
        let key = Self::registry(ctx);
        ctx.data_mut(|data| {
            if !self.open && data.get_temp::<BackLayers>(key).is_none() {
                return;
            }
            let layers = Arc::make_mut(data.get_temp_mut_or_default::<BackLayers>(key));
            layers.retain(|other| other.layer != self.layer && other.pass + 1 >= self.pass);
            if self.open || layers.iter().any(|other| other.open) {
                layers.push(self);
            } else {
                data.remove::<BackLayers>(key);
            }
        });
        if self.open {
            // A route or an entire viewport may disappear without registering
            // a final close. Track the shared Back list once per viewport so
            // stale layers cannot outlive the last mounted modal in it.
            crate::list_popup::store_popup_with_input::<BackLayers>(
                ctx, key, None, [None; 2], None,
            );
        }
    }

    fn live(ctx: &Context, layer: LayerId) -> bool {
        let key = Self::registry(ctx);
        ctx.data(|data| {
            data.get_temp::<BackLayers>(key).is_some_and(|layers| {
                layers
                    .iter()
                    .any(|entry| entry.open && entry.layer == layer)
            })
        })
    }

    fn top(ctx: &Context, pass: Option<u64>) -> Option<LayerId> {
        let key = Self::registry(ctx);
        ctx.memory(|memory| {
            let layers = memory.data.get_temp::<BackLayers>(key)?;
            if pass.is_none()
                && let Some(top) = memory.top_modal_layer()
                && !layers.iter().any(|entry| entry.layer == top)
            {
                return None; // A different kind of modal has priority.
            }
            memory
                .layer_ids()
                .filter(|layer| {
                    layers.iter().any(|entry| {
                        entry.open && entry.layer == *layer && pass.is_none_or(|p| entry.pass == p)
                    })
                })
                .last()
        })
    }

    fn owns_back(self, ctx: &Context) -> bool {
        Self::top(ctx, None) == Some(self.layer)
    }
}

#[derive(Clone)]
struct Picture {
    rect: Rect,
    radius: f32,
    screen: Rect,
    client: Option<Rect>,
    content: Arc<[ClippedShape]>,
    textures: crate::icon::RecordedTextures,
    text: crate::recorded_text::RecordedText,
    before_scrim: usize,
    surface: Option<DialogSurface>,
    glass: Option<GlassDialogSurface>,
    theme_dim: Color32,
}

#[derive(Clone, Copy)]
struct Bounds {
    client: Option<Rect>,
    centered: bool,
    width: f32,
    height: f32,
    top: f32,
    bottom: f32,
    offset_x: f32,
    margin: Vec2,
}
impl Bounds {
    fn padded<R>(self, ui: &mut Ui, content: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        let frame = Frame::NONE.inner_margin(self.margin);
        if frame.inner_margin.left_top() == self.margin {
            return frame.show(ui, content);
        }
        // Frame stores logical margins as i8. Preserve the actual constraint
        // for high-density fractional padding and wide custom dialogs.
        let mut rect = ui.available_rect_before_wrap().shrink2(self.margin);
        rect.max = rect.max.max(rect.min);
        let mut body = ui.new_child(
            egui::UiBuilder::new()
                .ui_stack_info(egui::UiStackInfo::new(egui::UiKind::Frame).with_frame(frame))
                .max_rect(rect),
        );
        let inner = content(&mut body);
        let response = ui.allocate_rect(body.min_rect().expand2(self.margin), egui::Sense::hover());
        InnerResponse::new(inner, response)
    }

    fn anchor(self, slide: f32) -> (Align2, Vec2) {
        if self.centered {
            (
                Align2::CENTER_CENTER,
                vec2(self.offset_x, (self.top - self.bottom) * 0.5),
            )
        } else {
            (
                Align2::CENTER_BOTTOM,
                vec2(self.offset_x, slide - self.bottom),
            )
        }
    }

    fn new(d: &Dialog<'_>, window: Vec2) -> Self {
        // DialogContentLayout chooses the presentation and height limit from
        // LocalWindowInfo, then measures against the actual host constraints.
        let centered = d.centered.unwrap_or(window.x >= 840. && window.y >= 480.);
        let client = d.host.client();
        let screen = client.map_or(window, |rect| rect.size());
        let sides = if d.inset_padding {
            d.horizontal_insets
        } else {
            Vec2::ZERO
        };
        let left = sides.x.min((screen.x - 1.).max(0.));
        let right = sides.y.min((screen.x - left - 1.).max(0.));
        let width = (screen.x - left - right - 2. * d.outside.x).clamp(1., d.max_width);
        // The status/caption/cutout top inset is applied outside optional
        // system-bar padding in DialogContentLayout.
        let top = d.vertical_insets.x.min((screen.y - 1.).max(0.));
        let lower = if d.inset_padding {
            d.vertical_insets.y
        } else {
            0.
        };
        let bottom = (d.outside.y + lower).min((screen.y - top - 1.).max(0.));
        let available = (screen.y - top - bottom).max(1.);
        let height = if centered {
            available.min((window.y * 2. / 3.).max(1.))
        } else {
            available
        };
        let inside = d.inside.min((vec2(width, height) - Vec2::splat(1.)) * 0.5);
        Self {
            client,
            centered,
            width,
            height,
            top,
            bottom,
            offset_x: (left - right) * 0.5,
            margin: inside,
        }
    }
}
impl<'a> Dialog<'a> {
    /// The default identity includes the title. When the title can change
    /// while opening or visible, set a stable [Self::id] from the first frame
    /// so changing the text preserves the animation and the body's state.
    pub fn new(title: &'a str) -> Self {
        Self {
            title,
            summary: None,
            id: Id::new(("miuix_dialog", title)),
            centered: None,
            motion: DialogMotion::Default,
            rtl: false,
            window: false,
            host: host::Host::Root,
            inside: Vec2::splat(24.),
            outside: Vec2::splat(12.),
            vertical_insets: Vec2::ZERO,
            horizontal_insets: Vec2::ZERO,
            inset_padding: true,
            min_body_height: 0.,
            max_width: 420.,
            radius: 32.,
            dim: true,
            dim_color: None,
            glass: None,
            before_scrim: None,
            dismissible: true,
            back: 0.,
            scroll: true,
            fill: None,
            surface: None,
            title_color: None,
            summary_color: None,
        }
    }
    /// Set a stable logical id, independent of the title. Reuse it during
    /// dismissal and reopening. A child viewport or local scaffold scopes
    /// the actual layer id. Read it from the content UI with [Ui::layer_id].
    pub fn id(mut self, id: Id) -> Self {
        self.id = id;
        self
    }
    pub fn summary(mut self, text: &'a str) -> Self {
        self.summary = Some(text);
        self
    }
    pub fn large_screen(mut self, value: bool) -> Self {
        self.centered = Some(value);
        self
    }
    /// Choose the panel and scrim animation for [Self::show_open]. Each
    /// visibility change samples the preset once, including a reversed exit.
    /// The surface, dim color and choice of host stay unchanged.
    pub fn motion(mut self, motion: DialogMotion) -> Self {
        self.motion = motion;
        self
    }
    /// The host should call [crate::take_window_popup] after Context::run.
    pub fn window(mut self, value: bool) -> Self {
        self.window = value;
        self
    }
    pub fn max_width(mut self, width: f32) -> Self {
        if width.is_finite() && width >= 1. {
            self.max_width = width;
        }
        self
    }
    pub fn corner_radius(mut self, points: f32) -> Self {
        self.radius = points.clamp(0., 256.);
        self
    }
    pub fn inside_margin(mut self, margin: Vec2) -> Self {
        self.inside = margin.max(Vec2::ZERO);
        self
    }
    pub fn outside_margin(mut self, margin: Vec2) -> Self {
        self.outside = margin.max(Vec2::ZERO);
        self
    }
    /// Logical points unavailable within the viewport. Supply the largest
    /// status/caption/cutout top inset and the bottom space occupied by
    /// navigation bars or the keyboard, counting overlapping areas only once.
    pub fn window_insets(mut self, top: f32, bottom: f32) -> Self {
        self.vertical_insets = vec2(top, bottom).max(Vec2::ZERO);
        self
    }
    /// Physical left and right system-bar insets in logical points.
    pub fn horizontal_insets(mut self, left: f32, right: f32) -> Self {
        self.horizontal_insets = vec2(left, right).max(Vec2::ZERO);
        self
    }
    /// Control automatic system-bar and keyboard padding. The safe top
    /// margin is independent of this switch, as in DialogContentLayout.
    pub fn default_window_insets_padding(mut self, enabled: bool) -> Self {
        self.inset_padding = enabled;
        self
    }
    pub fn enable_window_dim(mut self, value: bool) -> Self {
        self.dim = value;
        self
    }
    /// Override the scrim color before the animation and back gesture are applied.
    pub fn dim_color(mut self, color: Color32) -> Self {
        self.dim_color = Some(color);
        self
    }
    fn scrim_color(&self, theme_dim: Color32) -> Color32 {
        if self.dim {
            self.dim_color.unwrap_or(theme_dim)
        } else {
            Color32::TRANSPARENT
        }
    }
    pub(crate) fn glass_surface(
        mut self,
        surface: GlassDialogSurface,
        before_scrim: Option<fn(&Ui)>,
    ) -> Self {
        self.motion = DialogMotion::Glass;
        self.glass = Some(surface);
        self.before_scrim = before_scrim;
        self
    }
    /// A non-dismissible dialog still owns Back while it is on top.
    /// Its content can always close it explicitly with `ui.close()`.
    pub fn allow_dismiss(mut self, value: bool) -> Self {
        self.dismissible = value;
        self
    }
    pub fn back_progress(mut self, value: f32) -> Self {
        if value.is_finite() {
            self.back = value.clamp(0., 1.);
        }
        self
    }
    /// Replace the panel background with a shape drawn behind the content.
    /// Build it in screen coordinates using `scope.rect`. The
    /// last live callback stays with the recorded panel during animated exit,
    /// so it receives fresh scale and scrim values without rerunning the body.
    /// Capture any texture handles it needs to keep them alive until dismissal.
    ///
    /// # Examples
    /// ```
    /// use miuix::{Dialog, egui::Color32, geometry::squircle_shape};
    /// let dialog = Dialog::new("Location").surface(|s| {
    ///     squircle_shape(s.rect, s.corner_radius * s.scale, Color32::DARK_GRAY)
    /// });
    /// ```
    pub fn surface(
        mut self,
        paint: impl Fn(DialogSurfaceScope) -> Shape + Send + Sync + 'static,
    ) -> Self {
        self.surface = Some(Arc::new(paint));
        self
    }

    pub fn background_color(mut self, value: Color32) -> Self {
        self.fill = Some(value);
        self
    }
    pub fn title_color(mut self, value: Color32) -> Self {
        self.title_color = Some(value);
        self
    }
    pub fn summary_color(mut self, value: Color32) -> Self {
        self.summary_color = Some(value);
        self
    }
    /// Set to false when the body supplies its own scrollable region and pinned actions.
    pub fn scrollable(mut self, value: bool) -> Self {
        self.scroll = value;
        self
    }

    /// For a body with its own scroller, allow the whole dialog to scroll
    /// if the measured header leaves less than this much room for the body.
    pub fn min_body_height(mut self, points: f32) -> Self {
        self.min_body_height = points.max(0.);
        self
    }

    /// Synchronous modal. Call only while visible and inspect ModalResponse::should_close.
    pub fn show<R>(
        mut self,
        ctx: &Context,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> ModalResponse<R> {
        self.id = crate::list_popup::viewport_key(ctx, self.id);
        let bounds = Bounds::new(&self, ctx.screen_rect().size());
        if self.window {
            crate::menus::request_window(ctx);
        }
        let mut modal = self.layout(ctx, bounds, 0., None, content);
        if modal.is_top_modal && !modal.any_popup_open && !Popup::is_any_open(ctx) {
            let back = ctx.input_mut(|input| {
                let back = crate::nav::take_discrete_back(input);
                if !self.dismissible {
                    // ModalResponse::should_close checks Escape again and
                    // matches Shift/Alt too. A locked modal owns that press.
                    input.consume_key(egui::Modifiers::NONE, Key::Escape);
                }
                back
            });
            if back && self.dismissible {
                modal.response.set_close();
            }
        }
        // ModalResponse::should_close also checks the backdrop directly.
        // Keep its hit target blocking the page even when dismissal is locked.
        if !self.dismissible {
            use egui::response::Flags;
            modal
                .backdrop_response
                .flags
                .remove(Flags::CLICKED | Flags::FAKE_PRIMARY_CLICKED);
        }
        modal
    }

    fn layout<R>(
        &self,
        ctx: &Context,
        b: Bounds,
        slide: f32,
        record: Option<&mut State>,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> ModalResponse<R> {
        let layer = LayerId::new(Order::Foreground, self.id);
        with_modal_parent(ctx, layer, self.host.pane().is_none(), || {
            let modal = self.layout_panel(ctx, b, slide, record, content);
            #[cfg(feature = "accesskit")]
            let modal = self.describe_panel(ctx, modal);
            modal
        })
    }

    fn layout_panel<R>(
        &self,
        ctx: &Context,
        b: Bounds,
        slide: f32,
        record: Option<&mut State>,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> ModalResponse<R> {
        let (anchor, offset) = b.anchor(slide);
        // Native modals anchor their Area against the viewport to keep its
        // full backdrop. Move the live panel into the same client as replay.
        let area_offset = if let host::Host::Window(client) = self.host {
            offset + (anchor.pos_in_rect(&client) - anchor.pos_in_rect(&ctx.screen_rect()))
        } else {
            offset
        };
        let mut realign = false;
        let modal = Modal::default_area(self.id)
            .layout(egui::Layout::top_down(if self.rtl {
                Align::Max
            } else {
                Align::Min
            }))
            .anchor(anchor, area_offset)
            .default_size(vec2(b.width, b.height))
            .constrain(false)
            .fade_in(false)
            .show_overlay(ctx, self.host.pane(), Color32::TRANSPARENT, |ui| {
                let c = Colors::of(ui);
                let dim = self.scrim_color(c.window_dimming);
                let window = ctx.screen_rect();
                let screen = b.client.unwrap_or(window);
                let layer = ui.layer_id();
                ui.set_clip_rect(screen);
                // widthIn(max) leaves a titleless, intrinsic body free to shrink.
                // The Area must anchor the same width as the painted panel.
                ui.set_max_width(b.width);
                ui.set_max_height(b.height);
                if record.is_none() {
                    ui.painter().rect_filled(screen, 0., dim);
                }
                // Capture commands stay in screen space and precede the scrim,
                // including while replaying the last panel during dismissal.
                let first = ctx.graphics_mut(|g| g.entry(layer).next_idx());
                if let Some(capture) = self.before_scrim
                    && self
                        .glass
                        .and_then(GlassDialogSurface::active_backdrop)
                        .is_some()
                    && !ui.is_sizing_pass()
                    && (!b.centered || record.as_ref().is_some_and(|s| s.motion.position > 0.))
                {
                    capture(ui);
                }
                let start = ui.painter().add(Shape::Noop);
                let mut scroll = None;
                let draw = |ui: &mut Ui| {
                    b.padded(ui, |ui| {
                        let max_h = (b.height - 2. * b.margin.y).max(1.);
                        ui.set_max_height(max_h);
                        let width = ui.available_width().max(1.);
                        let styles = TextStyles::of(ui);
                        let headers = [
                            (
                                self.title,
                                styles.title4.medium(),
                                self.title_color.unwrap_or(c.on_background),
                            ),
                            (
                                self.summary.unwrap_or(""),
                                styles.body1,
                                self.summary_color.unwrap_or(c.on_surface_secondary),
                            ),
                        ]
                        .map(|(label, style, ink)| {
                            if label.is_empty() {
                                return None;
                            }
                            let mut job = style.layout_job(ui, label, ink, width);
                            job.halign = Align::Center;
                            let galley = ui.painter().layout_job(job);
                            let offset = style.galley_offset(ui, &galley);
                            Some((label, galley, ink, offset))
                        });
                        let header_h: f32 = headers
                            .iter()
                            .flatten()
                            .map(|(_, g, _, _)| g.size().y + 12.)
                            .sum();
                        let draw = |ui: &mut Ui| {
                            let old = ui.spacing().item_spacing.y;
                            ui.spacing_mut().item_spacing.y = 0.;
                            for (label, galley, ink, offset) in headers.into_iter().flatten() {
                                let (rect, hit) = ui.allocate_exact_size(
                                    vec2(width, galley.size().y),
                                    egui::Sense::hover(),
                                );
                                hit.widget_info(|| {
                                    egui::WidgetInfo::labeled(egui::WidgetType::Label, true, label)
                                });
                                paint_centered_galley(
                                    ui.painter(),
                                    rect.center() + offset,
                                    galley,
                                    ink,
                                );
                                ui.add_space(12.);
                            }
                            ui.spacing_mut().item_spacing.y = old;
                            content(ui)
                        };
                        if self.scroll || header_h + self.min_body_height > max_h {
                            // A child with a fixed minimum width must not enlarge the
                            // panel on a narrow viewport. Let it scroll if it cannot wrap.
                            let area = ScrollArea::both()
                                .min_scrolled_width(0.)
                                .id_salt(self.id.with("body"))
                                .max_height(max_h)
                                .min_scrolled_height(0.)
                                .auto_shrink([false, true])
                                .show(ui, |ui| {
                                    let result = draw(ui);
                                    reveal_new_focus(ui, 0.);
                                    result
                                });
                            scroll = Some(area.id);
                            area.inner
                        } else {
                            draw(ui)
                        }
                    })
                };
                let body = if let Some(surface) = self.glass {
                    surface.show(ui, |ui| draw(ui).inner)
                } else {
                    draw(ui)
                };
                let rect = body.response.rect;
                // Area places its children using the last measured size.
                // Refresh hit targets after a content or viewport reflow.
                let origin = anchor.align_size_within_rect(rect.size(), screen).min + offset;
                if !ui.is_sizing_pass()
                    && rect.min != origin.round_ui()
                    && record.as_ref().is_none_or(|state| {
                        state
                            .picture
                            .as_ref()
                            .is_none_or(|p| p.rect.size() != rect.size())
                    })
                {
                    realign = true;
                }
                let radius = self.radius.min(rect.size().min_elem() * 0.5);
                if let Some(paint) = &self.surface {
                    // An animated panel is painted later at its final transform.
                    if record.is_none() && ui.is_rect_visible(rect) {
                        ui.painter_at(rect).set(
                            start,
                            paint(DialogSurfaceScope {
                                rect,
                                corner_radius: radius,
                                scrim_color: dim,
                                scale: 1.,
                            }),
                        );
                    }
                } else if self.glass.is_none() {
                    ui.painter().set(
                        start,
                        squircle_shape(rect, radius, self.fill.unwrap_or(c.background)),
                    );
                }
                if let Some(state) = record {
                    let (previous, mut textures) = state
                        .picture
                        .take()
                        .map(|p| (Some(p.content), p.textures))
                        .unwrap_or_default();
                    let content = ctx.graphics_mut(|g| {
                        let list = g.entry(layer);
                        let range = first.0..list.next_idx().0;
                        // Keep the original slots, including no-op placeholders,
                        // to reuse the recording across stable layout passes.
                        let mut commands = previous
                            .filter(|old| old.len() == range.len())
                            .unwrap_or_else(|| {
                                vec![
                                    ClippedShape {
                                        clip_rect: Rect::NOTHING,
                                        shape: Shape::Noop
                                    };
                                    range.len()
                                ]
                                .into()
                            });
                        for (index, slot) in range.zip(Arc::make_mut(&mut commands)) {
                            list.mutate_shape(ShapeIdx(index), |entry| {
                                slot.clip_rect = entry.clip_rect;
                                slot.shape = std::mem::replace(&mut entry.shape, Shape::Noop);
                            });
                        }
                        commands
                    });
                    textures.recapture(ctx, &content);
                    state.scroll = scroll.or(state.scroll);
                    state.picture = Some(Picture {
                        rect,
                        radius,
                        screen: window,
                        client: b.client,
                        textures,
                        text: crate::recorded_text::RecordedText::capture(ctx),
                        content,
                        before_scrim: start.0 - first.0,
                        surface: self.surface.clone(),
                        glass: self.glass,
                        theme_dim: c.window_dimming,
                    });
                }
                body.inner
            });
        if realign {
            // The picture already uses the new size. Move the live hit targets
            // with it before the next pointer event, preserving close signals.
            if !modal.response.should_close()
                && !modal.backdrop_response.clicked()
                && ctx.input(crate::nav::pending_discrete_back).is_none()
                && !ctx.will_discard()
            {
                ctx.request_discard("Align dialog input with measured content");
            }
            if !ctx.will_discard() {
                ctx.request_repaint();
            }
        }
        modal
    }

    /// Drive the modal with caller-owned visibility. No content callback
    /// runs while the captured panel is exiting. Reopen to reverse the exit.
    /// Once `response.finished` is true you may stop calling this method.
    /// A synchronous dismissal returns keyboard focus after the next layout.
    pub fn show_open<R>(
        mut self,
        ctx: &Context,
        open: &mut bool,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> DialogResponse<R> {
        let mut out = DialogResponse {
            inner: None,
            rect: None,
            dismiss_requested: false,
            finished: false,
        };
        // Widget storage is shared across viewports. Local panes already
        // include their viewport in the id resolved by Host::resolve.
        if self.host.pane().is_none() {
            self.id = crate::list_popup::viewport_key(ctx, self.id);
        }
        let key = self.id.with("miuix.dialog");
        let layer = LayerId::new(Order::Foreground, self.id);
        let stored = ctx.data_mut(|data| data.remove_temp::<State>(key));
        if !*open && stored.is_none() {
            return out;
        }
        let mut state = stored.unwrap_or_default();
        let previous_editor = state.ime.take();
        if !*open {
            if state.motion.is_open() {
                release_focus(ctx, layer);
            }
            if let Some(opener) = state.opener.take() {
                opener.restore(ctx);
            }
        } else if !state.motion.is_open()
            && let Some(id) = ctx.memory(|m| m.focused())
            && let Some(response) = ctx.read_response(id)
            && response.layer_id != layer
            && self.host.includes(ctx, &response)
        {
            state.opener = Some(Opener {
                id,
                dialog: BackLayer::live(ctx, response.layer_id).then_some(response.layer_id),
            });
        }
        let b = Bounds::new(&self, ctx.screen_rect().size());
        let distance = state.picture.as_ref().map_or(b.height, |p| p.rect.height()) + b.bottom;
        let handler = BackLayer {
            layer,
            pass: ctx.cumulative_pass_nr(),
            open: *open,
            local: self.host.pane().is_some(),
        };
        if *open || state.motion.is_open() {
            handler.register(ctx);
        }
        let back = if *open
            && self.dismissible
            && self.back > 0.
            && !Popup::is_any_open(ctx)
            && handler.owns_back(ctx)
        {
            crate::menus::host::claim_preview(ctx, layer, self.back)
        } else {
            0.
        };
        let changed = state.motion.is_open() != *open;
        let (now, activated) = ctx.input(|i| {
            (
                i.time,
                changed
                    && (i.pointer.any_click()
                        || i.key_pressed(Key::Enter)
                        || i.key_pressed(Key::Space)),
            )
        });
        let animate = ctx.style().animation_time > 0.;
        // DialogContentLayout launches animateTo after processing the action.
        // Its first frame has zero play time. A visibility flag already set
        // by the caller before input dispatch uses the current frame instead.
        if changed {
            // DialogContentLayout captures currentMotion in LaunchedEffect(show).
            state.motion.set_preset(self.motion, self.dim);
            state.launch_frame = (animate && activated).then(|| ctx.cumulative_frame_nr());
        } else if let Some(frame) = state.launch_frame
            && frame != ctx.cumulative_frame_nr()
        {
            state.launch_frame = None;
            state.motion.start_clock(now);
        }
        state
            .motion
            .update(now, *open, b.centered, back, distance, animate);
        if *open {
            let slide = if b.centered {
                0.
            } else {
                state.motion.slide(distance, ctx.pixels_per_point())
            };
            // egui may still release on this scrim after another local layer
            // opened over the press. A nested handler can disappear during
            // layout when Back and the pointer release arrive together.
            let covered_click = self.host.pane().is_some()
                && ctx.input(|input| input.pointer.any_click())
                && self.host.sheet_covered(ctx, layer);
            let previous_ime = ctx.output(|o| o.ime);
            let held = previous_editor.filter(|ime| ime.covered(ctx, layer));
            let modal = self.layout(ctx, b, slide, Some(&mut state), content);
            // Give an inner popup first refusal even if it closed during layout.
            let back_pressed = !modal.any_popup_open
                && ctx.input(crate::nav::pending_discrete_back).is_some()
                && !Popup::is_any_open(ctx)
                && handler.owns_back(ctx)
                && ctx.input_mut(crate::nav::take_discrete_back);
            let outside = !covered_click
                && self.host.scrim_clicked(&modal.backdrop_response)
                && !self.host.sheet_covered(ctx, layer);
            let close =
                modal.response.should_close() || (self.dismissible && (outside || back_pressed));
            out.inner = Some(modal.inner);
            if close {
                out.dismiss_requested = true;
                *open = false;
                #[cfg(feature = "accesskit")]
                retire_modal(ctx, self.id);
                BackLayer {
                    open: false,
                    ..handler
                }
                .register(ctx);
                release_focus(ctx, layer);
                // A live editor may already have published its caret before
                // ui.close() or Back. PlatformOutput::append keeps that caret
                // even across retries, so unwind only this dialog's output.
                if ctx.memory(|m| m.focused().is_none()) {
                    ctx.output_mut(|o| o.ime = previous_ime);
                }
                state.motion.set_preset(self.motion, self.dim);
                state.launch_frame = animate.then(|| ctx.cumulative_frame_nr());
                state
                    .motion
                    .update(now, false, b.centered, back, distance, animate);
                ctx.request_repaint();
            } else if held.is_some() || ctx.output(|o| o.ime != previous_ime) {
                state.ime = DialogIme::after_layout(ctx, layer, held);
            }
        }
        if state.motion.finished() {
            if let Some(opener) = state.opener {
                FocusReturns::schedule(ctx, opener);
            }
            if let Some(id) = state.scroll {
                ctx.data_mut(|d| d.remove::<egui::scroll_area::State>(id));
            }
            out.finished = true;
            return out;
        }
        if self.window {
            crate::menus::request_window(ctx);
        }
        if let Some(pic) = &mut state.picture {
            if !*open && !out.dismiss_requested {
                #[cfg(feature = "accesskit")]
                with_modal_parent(ctx, layer, self.host.pane().is_none(), || {
                    self.describe_dialog(ctx, pic.rect);
                    retire_modal(ctx, self.id);
                });
                self.host.block_exit_input(ctx, layer);
                pic.text.refresh(ctx, &mut pic.content);
            }
            out.rect = Some(pic.paint(ctx, &self, state.motion, b));
        }
        if state.motion.moving() {
            ctx.request_repaint();
        }
        state.store(ctx, key);
        out
    }
}

// Clipping affects hit testing but not Tab order. Reveal a newly
// focused action before the panel scroll area consumes its scroll target.
// A floating sheet header occupies the top of that scroll area.
// Leaving focus in place must still let the user scroll away manually.
pub(crate) fn reveal_new_focus(ui: &Ui, covered_top: f32) {
    let gained = ui.memory(|m| m.focused().filter(|&id| !m.had_focus_last_frame(id)));
    if let Some(id) = gained
        && let Some(mut hit) = ui.ctx().read_response(id)
        && hit.layer_id == ui.layer_id()
        && ui.min_rect().contains_rect(hit.rect)
    {
        hit.rect.min.y -= covered_top;
        if !ui.clip_rect().contains_rect(hit.rect) {
            hit.scroll_to_me(None);
        }
    }
}

fn release_focus(ctx: &Context, layer: LayerId) {
    if let Some(id) = ctx.memory(|m| m.focused())
        && ctx.read_response(id).is_some_and(|r| r.layer_id == layer)
    {
        ctx.memory_mut(|m| m.surrender_focus(id));
    }
}

impl Picture {
    fn paint(&self, ctx: &Context, dialog: &Dialog<'_>, m: Motion, b: Bounds) -> Rect {
        let window = ctx.screen_rect();
        let screen = b.client.unwrap_or(window);
        let layer = LayerId::new(Order::Foreground, dialog.id);
        let mut painter = ctx.layer_painter(layer).with_clip_rect(screen);
        let (capture, panel) = self.content.split_at(self.before_scrim);
        for entry in capture {
            if matches!(entry.shape, Shape::Noop) {
                continue;
            }
            // A screen-space capture may outlive the pane's old location.
            let clip = if self.client == Some(entry.clip_rect) {
                screen
            } else {
                entry.clip_rect
            };
            painter.with_clip_rect(clip).add(entry.shape.clone());
        }
        // The recorded panel survives dismissal. The scrim and the glass
        // backdrop still read this pass's enableWindowDim and dimColor.
        let scrim = dialog
            .scrim_color(self.theme_dim)
            .gamma_multiply(m.dim * (1. - m.back_dim));
        let ppp = ctx.pixels_per_point();
        // Anchor the measured panel to the current client area. During exit
        // there is no live layout to reflow, so shrink the frozen drawing only
        // if it no longer fits (e.g. a resize or a change to the IME inset).
        let fit = if m.is_open() {
            1.
        } else {
            (b.width / self.rect.width().max(1.))
                .min(b.height / self.rect.height().max(1.))
                .min(1.)
        };
        let size = self.rect.size() * fit;
        let (slide, zoom, alpha) = if b.centered {
            (0., m.scale(size.max_elem() * ppp), m.centered_alpha())
        } else {
            (m.slide(size.y + b.bottom, ppp), 1., 1.)
        };
        let (anchor, offset) = b.anchor(slide);
        let origin = (anchor.align_size_within_rect(size, screen).min + offset).round_ui();
        let scale = zoom * fit;
        let trans = TSTransform::new(
            origin.to_vec2() - self.rect.min.to_vec2() * scale + size * ((1. - zoom) * 0.5),
            scale,
        );
        let visible = trans * self.rect;
        #[cfg(feature = "accesskit")]
        accessibility::painted_bounds(ctx, dialog.id, visible);
        let show = alpha > 0.
            && visible.intersects(screen)
            && (self.surface.is_some()
                || panel
                    .iter()
                    .any(|entry| !matches!(entry.shape, Shape::Noop)));
        if show
            && let Some(surface) = self.glass
            && surface.active_backdrop().is_some()
            && let Some(mark) = surface.capture
        {
            mark(&painter, scrim);
        }
        painter.rect_filled(screen, 0., scrim);
        if !show {
            return visible;
        }
        if m.is_open() && trans != TSTransform::IDENTITY {
            let global = ctx.layer_transform_to_global(layer).unwrap_or_default();
            crate::input::transform::replay_ime(ctx, layer, global, global * trans);
        }
        // GlassSurface already clips child meshes to its own outline.
        let filter = if self.glass.is_some() {
            None
        } else {
            crate::menus::popup_filter(ctx)
        };
        let filter = filter.map(|apply| (apply, painter.add(Shape::Noop)));
        let clip_bounds = if self.glass.is_some() {
            screen
        } else {
            screen.intersect(visible)
        };
        let draws = panel.iter().enumerate().filter_map(|(index, entry)| {
            if matches!(entry.shape, Shape::Noop) {
                return None;
            }
            // The panel's first slot holds the default background. With a
            // group clip, drawing an antialiased squircle here would multiply
            // its coverage by the same mask again. SquircleSurface draws a
            // solid rectangle under its clip. Bleed by one physical pixel so
            // fractional edges of the host mask see a fully covered source.
            if index == 0
                && filter.is_some()
                && self.surface.is_none()
                && let Shape::Path(path) = &entry.shape
            {
                return Some((
                    screen,
                    Shape::rect_filled(visible.expand(ppp.recip()), 0., path.fill),
                ));
            }
            let clip = clip_bounds.intersect(trans * entry.clip_rect);
            if !clip.is_positive() {
                return None;
            }
            let mut shape = entry.shape.clone();
            if trans != TSTransform::IDENTITY {
                if trans.scaling == 1.
                    && let Shape::Text(label) = &mut shape
                {
                    // A slide moves the text origin. TextShape::transform
                    // would also deep-copy every row of the shared galley.
                    label.pos += trans.translation;
                } else {
                    shape.transform(trans);
                }
            }
            if (trans != TSTransform::IDENTITY || self.screen != window)
                && let Some(texture) = self.glass.and_then(GlassDialogSurface::active_backdrop)
                && window.is_positive()
            {
                align_backdrop(&mut shape, texture, window);
            }
            Some((clip, shape))
        });
        // Build the background outside the graphics lock. The scope already
        // contains the transformed bounds, unlike the recorded content above.
        let surface = self.surface.as_ref().map(|paint| {
            let shape = paint(DialogSurfaceScope {
                rect: visible,
                corner_radius: self.radius,
                scrim_color: scrim,
                scale,
            });
            (clip_bounds, shape)
        });
        let draws = surface.into_iter().chain(draws);
        if alpha < 1. && filter.is_none() {
            let paint = |painter: &egui::Painter| {
                for (clip, shape) in draws {
                    painter.with_clip_rect(clip).add(shape);
                }
            };
            if self.glass.is_some() {
                // DialogContentLayout fades the composed layer. In particular
                // the opaque backdrop must not show through fading glyphs.
                crate::glass_popup::paint_layer(&painter, None, visible, alpha, 0., paint);
            } else {
                painter.set_opacity(alpha);
                paint(&painter);
            }
        } else {
            // The layer painter has no tint. Submit the settled panel and
            // compact slides with one graphics lock, keeping per-item clips.
            ctx.graphics_mut(|graphics| {
                let target = graphics.entry(layer);
                for (clip, shape) in draws {
                    target.add(clip, shape);
                }
            });
        }
        if let Some((filter, start)) = filter {
            let path =
                NavSourceShape::Corners([self.radius * trans.scaling; 4]).outline(visible, true);
            if path.len() >= 3 {
                filter(&painter, start, &path, alpha);
            }
        }
        visible
    }
}

#[cfg(test)]
mod tests;
