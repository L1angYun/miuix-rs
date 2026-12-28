// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from MainPage.kt and TextStylePage.kt (Apache-2.0).

use egui::{
    Rect, Ui, Vec2,
    epaint::{TextureAtlas, mutex::Mutex},
};
use miuix::typography::{TextStyles, uses_platform_metrics};
use std::sync::{Arc, Weak};

#[derive(PartialEq)]
struct Layout {
    styles: TextStyles,
    colors: miuix::Colors,
    density: f32,
    platform: bool,
    rtl: bool,
    spacing: Vec2,
}

/// Only static catalog names are admitted. A resize replaces each row's
/// measurement in place. No text, galleys or atlas textures are retained.
#[derive(Default)]
pub(crate) struct Metrics {
    atlas: Weak<Mutex<TextureAtlas>>,
    layout: Option<Box<Layout>>,
    sizes: Vec<(&'static str, f32, Vec2)>,
    #[cfg(test)]
    pub(crate) measured: usize,
}

impl Metrics {
    pub(crate) fn begin(&mut self, ui: &Ui) -> TextStyles {
        #[cfg(test)]
        {
            self.measured = 0;
        }
        let styles = TextStyles::of(ui);
        let layout = Layout {
            styles,
            colors: miuix::Colors::of(ui),
            density: ui.pixels_per_point(),
            platform: uses_platform_metrics(ui),
            rtl: ui.layout().prefer_right_to_left(),
            spacing: ui.spacing().item_spacing,
        };
        let atlas = ui.fonts(|fonts| fonts.texture_atlas());
        if self.layout.as_deref() != Some(&layout)
            || !std::ptr::eq(self.atlas.as_ptr(), Arc::as_ptr(&atlas))
        {
            self.layout = Some(Box::new(layout));
            self.atlas = Arc::downgrade(&atlas);
            self.sizes.clear();
        }
        styles
    }

    pub(crate) fn clipped(&self, ui: &Ui, name: &'static str, width: f32) -> Option<Vec2> {
        let &(_, _, size) = self
            .sizes
            .iter()
            .find(|&&(label, w, _)| label == name && w == width)?;
        // Conservative at the clip boundary, before egui rounds the allocation.
        let bounds = Rect::from_min_size(ui.available_rect_before_wrap().min, size);
        (!ui.is_rect_visible(bounds.expand(1. / ui.pixels_per_point()))).then_some(size)
    }

    pub(crate) fn record(&mut self, name: &'static str, width: f32, size: Vec2) {
        #[cfg(test)]
        {
            self.measured += 1;
        }
        if let Some(entry) = self.sizes.iter_mut().find(|(label, _, _)| *label == name) {
            *entry = (name, width, size);
        } else {
            self.sizes.push((name, width, size));
        }
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.sizes.len()
    }
}
