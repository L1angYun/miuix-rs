// Copyright 2025, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from the Apache-2.0 controller and color overloads in MiuixTheme.kt.

use super::{ColorSchemeMode, Colors, Palette, ThemeController};
use egui::{Color32, Context, Id, InnerResponse, Ui, UiBuilder};

const COLORS: &str = "miuix.colors";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Scheme {
    pub(super) colors: Colors,
    mode: Option<ColorSchemeMode>,
}

impl Scheme {
    pub(super) fn new(colors: Colors, mode: Option<ColorSchemeMode>) -> Self {
        Self { colors, mode }
    }

    pub(super) fn id() -> Id {
        Id::new(COLORS)
    }

    pub(super) fn local(ui: &Ui) -> Option<&Self> {
        ui.stack()
            .iter()
            .find_map(|node| node.tags().get_downcast::<Self>(COLORS))
            .filter(|scheme| scheme.colors.dark == ui.visuals().dark_mode)
    }

    pub(super) fn of(ui: &Ui) -> Option<Self> {
        Self::local(ui).copied().or_else(|| {
            ui.data(|data| data.get_temp::<Self>(Self::id()))
                .filter(|scheme| scheme.colors.dark == ui.visuals().dark_mode)
        })
    }

    pub(super) fn apply(self, ctx: &Context) -> Palette {
        let palette = Palette::from(self.colors);
        palette.install(ctx, Some(self));
        palette
    }

    fn scope<R>(
        self,
        ui: &mut Ui,
        ink: Color32,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> InnerResponse<R> {
        let info = crate::text::content_scope().with_tag_value(COLORS, self);
        ui.scope_builder(UiBuilder::new().ui_stack_info(info), |ui| {
            let mut visuals = Palette::from(self.colors).visuals();
            visuals.override_text_color = Some(ink);
            *ui.visuals_mut() = visuals;
            content(ui)
        })
    }
}

impl ColorSchemeMode {
    /// Nearest controller mode. A standalone color scheme has no controller.
    pub fn of(ui: &Ui) -> Option<Self> {
        Scheme::of(ui).and_then(|scheme| scheme.mode)
    }

    pub fn is_dynamic(self) -> bool {
        matches!(self, Self::MonetSystem | Self::MonetLight | Self::MonetDark)
    }
}

impl ThemeController {
    /// Supply the selected colors, mode and on-background content color to
    /// this UI subtree. Nested scopes inherit the surrounding text styles.
    pub fn scope<R>(&self, ui: &mut Ui, content: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        let colors = self.resolve(ui.ctx());
        Scheme::new(colors, Some(self.mode)).scope(ui, colors.on_background, content)
    }
}

impl Colors {
    /// Override just the color roles for child widgets. As in the color-only
    /// MiuixTheme overload, keep the parent controller mode and content ink.
    /// This scope paints no background. In a bare egui host the inherited
    /// color follows the host's appearance until a surface provides its own.
    pub fn scope<R>(self, ui: &mut Ui, content: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        let ink = crate::text::content_color(ui);
        let mode = ColorSchemeMode::of(ui);
        let colors = mode.map_or(self, |mode| self.with_mode(mode));
        Scheme::new(colors, mode).scope(ui, ink, content)
    }
}

#[cfg(test)]
mod tests;
