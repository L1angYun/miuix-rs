// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from OverlayDialog.kt and GlassDialog.kt (Apache-2.0).

use super::{
    BackLayer, BackLayers, Dialog, DialogResponse, FocusReturns, Opener, State, release_focus,
};
use egui::{
    Area, Color32, Context, Frame, Id, LayerId, Modal, ModalResponse, Popup, Rect, Response, Sense,
    Ui, UiBuilder, UiStackInfo, Vec2, vec2,
};

#[cfg(test)]
mod tests;

#[derive(Clone, Copy)]
pub(crate) enum Host {
    Root,
    Nearest,
    Pane(Rect),
}

impl Host {
    pub(crate) fn resolve(self, ui: &Ui, id: &mut Id) -> Option<Rect> {
        if !matches!(self, Self::Nearest) {
            return None;
        }
        let pane = crate::menus::scaffold_bounds(ui)?;
        *id = ui.id().with((ui.ctx().viewport_id(), *id));
        Some(pane)
    }

    pub(crate) fn pane(self) -> Option<Rect> {
        match self {
            Self::Pane(rect) => Some(rect),
            _ => None,
        }
    }

    pub(super) fn scrim_clicked(self, response: &Response) -> bool {
        // egui may choose a nearby widget within its interaction radius.
        response.clicked()
            && self.pane().is_none_or(|pane| {
                response
                    .interact_pointer_pos()
                    .is_none_or(|pos| pane.contains(pos))
            })
    }

    pub(crate) fn sheet_opener(self, ctx: &Context, layer: LayerId) -> Option<Id> {
        let id = ctx.memory(|memory| memory.focused())?;
        if self.pane().is_some() {
            let response = ctx.read_response(id)?;
            if response.layer_id == layer || !self.includes(ctx, &response) {
                return None;
            }
            ctx.memory_mut(|memory| memory.surrender_focus(id));
        }
        Some(id)
    }

    pub(crate) fn release_sheet(self, ctx: &Context, layer: LayerId, target: Option<Id>) {
        Self::register_sheet(ctx, layer, false);
        release_focus(ctx, layer);
        // Unlike a viewport modal, the pane never locks egui focus on
        // the following pass. The caller may unmount it immediately.
        if let Some(id) = target
            && let Some(response) = ctx.read_response(id)
            && self.includes(ctx, &response)
        {
            let opener = Opener {
                id,
                dialog: BackLayer::live(ctx, response.layer_id).then_some(response.layer_id),
            };
            if ctx.input(|i| i.pointer.any_pressed()) {
                // An extra mouse button can deliver Back on pointer-down.
                FocusReturns::schedule(ctx, opener);
                ctx.request_repaint();
            } else {
                opener.restore(ctx);
            }
        }
    }

    pub(crate) fn register_sheet(ctx: &Context, layer: LayerId, open: bool) {
        BackLayer {
            layer,
            pass: ctx.cumulative_pass_nr(),
            open,
            local: true,
        }
        .register(ctx);
    }

    pub(crate) fn owns_back(ctx: &Context, layer: LayerId) -> bool {
        BackLayer::top(ctx, None) == Some(layer)
    }

    // A local overlay does not install a viewport modal barrier. While a
    // pointer is down, egui retains the previous hit even if a new overlay
    // has since covered it. Only higher scrims over this pane take priority.
    pub(crate) fn sheet_covered(self, ctx: &Context, layer: LayerId) -> bool {
        let Some(pane) = self.pane() else {
            return false;
        };
        let key = BackLayer::registry(ctx);
        let Some(layers) = ctx.data(|d| d.get_temp::<BackLayers>(key)) else {
            return false;
        };
        layers.iter().any(|entry| {
            entry.open
                && entry.local
                && entry.layer != layer
                && ctx
                    .read_response(entry.layer.id.with("scrim"))
                    .is_some_and(|scrim| {
                        scrim.interact_rect.contains_rect(pane)
                            || ctx
                                .input(|i| i.pointer.press_origin().or(i.pointer.interact_pos()))
                                .is_some_and(|p| {
                                    pane.contains(p) && scrim.interact_rect.contains(p)
                                })
                    })
                && ctx.memory(|memory| {
                    memory
                        .layer_ids()
                        .skip_while(|id| *id != layer)
                        .any(|id| id == entry.layer)
                })
        })
    }

    // Opening a pane must not clear focus in the adjacent pane.
    pub(super) fn includes(self, ctx: &Context, response: &Response) -> bool {
        self.pane().is_none_or(|pane| {
            let pos = response.interact_rect.center();
            pane.contains(
                ctx.layer_transform_to_global(response.layer_id)
                    .map_or(pos, |t| t * pos),
            )
        })
    }
}

impl Dialog<'_> {
    /// Select the root viewport (default) or the nearest scaffold for [Self::show_in_ui].
    /// Context-only calls and separate windows always use the viewport.
    pub fn render_in_root_scaffold(mut self, root: bool) -> Self {
        self.host = if root { Host::Root } else { Host::Nearest };
        self
    }

    /// Like [Self::show_open], with access to the caller's scaffold. With
    /// [Self::render_in_root_scaffold] set to false the scrim covers that
    /// scaffold's bars and body, leaving its siblings interactive. Without
    /// a scaffold this falls back to the viewport. Keep the owner UI stable
    /// while open and during exit, including across pane resizes.
    pub fn show_in_ui<R>(
        mut self,
        ui: &Ui,
        open: &mut bool,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> DialogResponse<R> {
        let ctx = ui.ctx();
        // Detached modal UIs cannot see the owner's layout or direction tag.
        self.rtl = crate::controls::reading_rtl(ui);
        if !self.window
            && let Some(pane) = self.host.resolve(ui, &mut self.id)
        {
            if !pane.is_positive() {
                return self.hidden_pane(ctx, *open);
            }
            self.host = Host::Pane(pane);
            // Insets describe obstruction at the window edges. A caption
            // or keyboard outside the pane has already been accounted for.
            let window = ctx.screen_rect();
            let start = pane.min - window.min;
            let end = window.max - pane.max;
            self.horizontal_insets =
                (self.horizontal_insets - vec2(start.x, end.x)).max(Vec2::ZERO);
            self.vertical_insets = (self.vertical_insets - vec2(start.y, end.y)).max(Vec2::ZERO);
        }
        self.show_open(ctx, open, content)
    }

    fn hidden_pane<R>(self, ctx: &Context, open: bool) -> DialogResponse<R> {
        let key = self.id.with("miuix.dialog");
        let state = ctx.data_mut(|data| data.remove_temp::<State>(key));
        let finished = !open && state.is_some();
        if let Some(state) = state {
            let layer = Modal::default_area(self.id).layer();
            release_focus(ctx, layer);
            BackLayer {
                layer,
                pass: ctx.cumulative_pass_nr(),
                open: false,
                local: true,
            }
            .register(ctx);
            if open {
                ctx.data_mut(|data| data.insert_temp(key, state));
            } else if let Some(id) = state.scroll {
                ctx.data_mut(|data| data.remove::<egui::scroll_area::State>(id));
            }
        }
        DialogResponse {
            inner: None,
            rect: None,
            dismiss_requested: false,
            finished,
        }
    }
}

// A pane must not call Memory::set_modal_layer: it would block sibling
// panes too. Keep Back above the page even when NavDisplay runs first.
pub(crate) fn has_local_dialog(ctx: &Context) -> bool {
    let key = BackLayer::registry(ctx);
    let pass = ctx.cumulative_pass_nr();
    ctx.data(|data| {
        data.get_temp::<BackLayers>(key).is_some_and(|layers| {
            layers
                .iter()
                .any(|entry| entry.open && entry.local && pass.wrapping_sub(entry.pass) <= 1)
        })
    })
}

pub(crate) trait OverlayArea {
    fn show_overlay<R>(
        self,
        ctx: &Context,
        pane: Option<Rect>,
        backdrop: Color32,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> ModalResponse<R>;
}

impl OverlayArea for Area {
    fn show_overlay<R>(
        self,
        ctx: &Context,
        pane: Option<Rect>,
        backdrop: Color32,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> ModalResponse<R> {
        let layer = self.layer();
        let Some(pane) = pane else {
            return Modal::new(layer.id)
                .area(self)
                .frame(Frame::NONE)
                .backdrop_color(backdrop)
                .show(ctx, content);
        };

        let any_popup_open = Popup::is_any_open(ctx);
        // Keep the pane as the anchor and input clip but permit an animated
        // panel to slide below the pane without being clamped back inside.
        let output = self.constrain_to(pane).constrain(false).show(ctx, |ui| {
            if backdrop.a() > 0 {
                ui.painter().rect_filled(pane, 0., backdrop);
            }
            let sense = Sense::CLICK | Sense::DRAG;
            let backdrop = ui.interact(pane, layer.id.with("scrim"), sense);
            let info = UiStackInfo::default().with_tag_value("miuix.scaffold.bounds", pane);
            let panel =
                ui.scope_builder(UiBuilder::new().sense(sense).ui_stack_info(info), content);
            (panel.inner, backdrop)
        });
        ModalResponse {
            response: output.response,
            backdrop_response: output.inner.1,
            inner: output.inner.0,
            is_top_modal: Host::owns_back(ctx, layer),
            any_popup_open,
        }
    }
}
