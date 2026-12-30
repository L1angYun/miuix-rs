// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from the Apache-2.0 GlassPopup.kt and GlassPopupColumn.kt.

use super::dropdown::{MenuRows, PROBE_COUNT};
use crate::{Colors, DropdownItem, Symbol};
use egui::{Color32, Response, Ui, UiBuilder, UiStackInfo, Vec2, Widget, vec2};
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

/// A selectable glass menu row. The caller owns selection and dismissal.
///
/// ```
/// fn menu(ui: &mut egui::Ui, enabled: &mut bool) {
///     let anchor = ui.button("Options");
///     miuix::GlassPopup::new(&anchor).show(|ui| {
///         let row = miuix::glass_popup::GlassPopupItem::new("Show details").selected(*enabled);
///         if ui.add(row).clicked() {
///             *enabled = !*enabled;
///             ui.close();
///         }
///     });
/// }
/// ```
#[must_use = "Add the row to a Ui"]
pub struct GlassPopupItem<'a> {
    item: DropdownItem<'a>,
    custom: Option<crate::DropdownIconPainter<'a>>,
    arrow: bool,
    rotation: f32,
    rtl: Option<bool>,
    content: Option<Color32>,
    summary: Option<Color32>,
    selected: Option<Color32>,
    pressed: Option<Color32>,
}

impl<'a> GlassPopupItem<'a> {
    pub fn new(text: &'a str) -> Self {
        Self::from_item(DropdownItem::new(text))
    }

    /// Use the supplied label, icon, summary, selection and enabled state.
    /// Children do not open automatically from a custom row.
    pub fn from_item(item: DropdownItem<'a>) -> Self {
        Self {
            custom: None,
            item,
            arrow: false,
            rotation: 0.,
            rtl: None,
            content: None,
            summary: None,
            selected: None,
            pressed: None,
        }
    }

    pub fn icon(mut self, icon: Symbol) -> Self {
        self.item = self.item.icon(icon);
        self
    }

    pub fn summary(mut self, summary: &'a str) -> Self {
        self.item = self.item.summary(summary);
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.item.enabled = enabled;
        self
    }

    /// Draw the leading icon in the existing row, preserving its input and semantics.
    pub fn icon_content(mut self, paint: crate::DropdownIconPainter<'a>) -> Self {
        self.custom = Some(paint);
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.item.selected = selected;
        self
    }

    pub fn show_arrow(mut self, show: bool) -> Self {
        self.arrow = show;
        self
    }

    /// Clockwise rotation of a visible chevron, in degrees.
    pub fn arrow_rotation(mut self, degrees: f32) -> Self {
        if degrees.is_finite() {
            self.rotation = degrees;
        }
        self
    }

    pub fn right_to_left(mut self, rtl: bool) -> Self {
        self.rtl = Some(rtl);
        self
    }

    pub fn content_color(mut self, color: Color32) -> Self {
        self.content = Some(color);
        self
    }

    pub fn summary_color(mut self, color: Color32) -> Self {
        self.summary = Some(color);
        self
    }

    pub fn selected_content_color(mut self, color: Color32) -> Self {
        self.selected = Some(color);
        self
    }

    pub fn pressed_color(mut self, color: Color32) -> Self {
        self.pressed = Some(color);
        self
    }
}

impl Widget for GlassPopupItem<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let mut palette = Colors::of(ui);
        if let Some(color) = self.content {
            palette.on_surface_container = color;
        }
        if let Some(color) = self.summary {
            palette.on_surface_container_variant = color;
        }
        if let Some(color) = self.selected {
            palette.primary = color;
        }
        let rtl = self.rtl.unwrap_or_else(|| {
            RowProbe::get(ui).map_or_else(|| crate::controls::reading_rtl(ui), |probe| probe.rtl)
        });
        let arrow = self
            .arrow
            .then_some(self.rotation / if rtl { 90. } else { -90. });
        let rows = MenuRows::new(ui, &palette, rtl);
        ui.add_enabled(self.item.enabled, |ui: &mut Ui| {
            let item = crate::menus::RowContent {
                data: self.item,
                custom: self.custom,
            };
            rows.draw(ui, None, item, arrow, self.pressed)
        })
    }
}

// A custom closure cannot be called twice for measurement. Record the first
// eight rows during egui's normal sizing pass, relative to the scrolled origin.
// UiStack tags require Sync, although a single layout thread owns this probe.
const PROBE: &str = "miuix.glass.popup.rows";

pub(super) struct RowProbe {
    rtl: bool,
    pub(super) label_layer: std::sync::OnceLock<egui::emath::TSTransform>,
    measure_width: bool,
    top: f32,
    count: AtomicUsize,
    width: AtomicU32,
    height: AtomicU32,
}

impl RowProbe {
    pub(super) fn scope<R>(
        ui: &mut Ui,
        rtl: bool,
        measure_width: bool,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> (R, Vec2) {
        let probe = Self {
            rtl,
            label_layer: Default::default(),
            measure_width,
            top: ui.cursor().top(),
            count: AtomicUsize::new(0),
            width: AtomicU32::new(0),
            height: AtomicU32::new(0),
        };
        let info = UiStackInfo::default().with_tag_value(PROBE, probe);
        ui.scope_builder(UiBuilder::new().ui_stack_info(info), |ui| {
            let inner = content(ui);
            let probe = Self::get(ui).expect("custom glass popup probe");
            let size = vec2(
                f32::from_bits(probe.width.load(Ordering::Relaxed)),
                f32::from_bits(probe.height.load(Ordering::Relaxed)),
            );
            (inner, size)
        })
        .inner
    }

    pub(super) fn get(ui: &Ui) -> Option<&Self> {
        ui.stack().iter().find_map(|s| s.tags().get_downcast(PROBE))
    }

    pub(super) fn observe(&self, bottom: f32, width: impl FnOnce() -> f32) {
        let count = self.count.load(Ordering::Relaxed);
        if count >= PROBE_COUNT {
            return;
        }
        self.count.store(count + 1, Ordering::Relaxed);
        if self.measure_width {
            let width = width();
            if width.is_finite() && width > 0. {
                self.width.fetch_max(width.to_bits(), Ordering::Relaxed);
            }
        }
        // Short menus shrink to fit all content, including any custom footer.
        if count + 1 == PROBE_COUNT {
            self.height
                .store((bottom - self.top).max(0.).to_bits(), Ordering::Relaxed);
        }
    }
}
