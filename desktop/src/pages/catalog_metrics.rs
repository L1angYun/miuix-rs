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

/// Keep sizes for the static catalog, but galleys only for its visible rows.
/// The weak atlas key invalidates their UVs without owning any texture.
#[derive(Default)]
pub(crate) struct Metrics {
    atlas: Weak<Mutex<TextureAtlas>>,
    layout: Option<Box<Layout>>,
    sizes: Vec<(&'static str, f32, Vec2)>,
    pub(super) visible: Vec<Option<super::type_samples::Sample>>,
    #[cfg(test)]
    pub(crate) measured: usize,
    headings: std::collections::HashMap<&'static str, Vec2>,
    #[cfg(test)]
    pub(super) skipped_headings: usize,
}

impl Metrics {
    pub(crate) fn begin(&mut self, ui: &Ui) -> TextStyles {
        #[cfg(test)]
        {
            self.measured = 0;
            self.skipped_headings = 0;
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
            self.headings.clear();
            self.layout = Some(Box::new(layout));
            self.atlas = Arc::downgrade(&atlas);
            self.sizes.clear();
            self.visible.clear();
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

    // Desktop SmallTitle lays out the paragraph before testing visibility.
    // Reserve the same hover response when its whole line box is off screen.
    pub(super) fn heading(&mut self, ui: &mut Ui, title: &'static str) {
        if let Some(&size) = self.headings.get(title)
            && size.x == ui.available_width()
            && ui.layout().main_dir == egui::Direction::TopDown
            && !ui.layout().main_wrap
            && !ui.layout().main_justify
            && !ui.is_rect_visible(
                Rect::from_min_size(ui.available_rect_before_wrap().min, size)
                    .expand(1. / ui.pixels_per_point()),
            )
        {
            ui.allocate_exact_size(size, egui::Sense::hover());
            #[cfg(test)]
            {
                self.skipped_headings += 1;
            }
            return;
        }
        if let Some(size) = super::catalog_title(ui, title) {
            self.headings.insert(title, size);
        }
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
