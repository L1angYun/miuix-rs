// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
//! Rust counterpart of docs/demo/src/commonMain/kotlin/NavigationBarDemo.kt.
//! The 632×300 viewport is also usable as a standalone visual regression fixture.
use egui::{
    Align2, Color32, FontId, Layout, Mesh, Painter, Rect, Sense, Ui, UiBuilder, pos2, vec2,
};
use miuix::{FloatingNavigationBar, NavigationBar, Palette, Symbol, geometry::fill_squircle};

const LABELS: [&str; 3] = ["Home", "Profile", "Settings"];
const SYMBOLS: [Symbol; 3] = [Symbol::VerticalSplit, Symbol::Contacts, Symbol::Settings];

fn paint_item(p: &Painter, index: usize, rect: Rect, tint: Color32, _: bool) {
    SYMBOLS[index].paint(p, rect, tint);
    let badge = if p.ctx().style().visuals.dark_mode {
        Color32::from_rgb(241, 37, 34)
    } else {
        Color32::from_rgb(233, 70, 52)
    };
    let center = rect.right_top();
    match index {
        1 => {
            let at = center + vec2(-4., 6.);
            p.circle_filled(at, 8., badge);
            p.text(
                at,
                Align2::CENTER_CENTER,
                "8",
                FontId::proportional(11.),
                Color32::WHITE,
            );
        }
        2 => {
            p.circle_filled(center + vec2(-3., 3.), 3., badge);
        }
        _ => {}
    }
}

/// Two independently selectable examples, just as in the upstream docs.
#[derive(Default)]
pub struct Bars {
    pub docked: usize,
    pub floating: usize,
}

impl Bars {
    pub fn show(&mut self, ui: &mut Ui) {
        let width = ui.available_width();
        let stacked = width < 560.;
        let h = if stacked { 192. } else { 268. };
        let (r, _) = ui.allocate_exact_size(
            vec2(width, if stacked { h * 2. + 48. } else { h + 32. }),
            Sense::hover(),
        );
        let palette = Palette::of(ui);
        let (a, b) = if palette.dark {
            (Color32::from_rgb(46, 33, 24), Color32::from_rgb(42, 30, 30))
        } else {
            (
                Color32::from_rgb(255, 237, 213),
                Color32::from_rgb(254, 226, 226),
            )
        };
        let mut mesh = Mesh::default();
        let t = width * width / (width * width + r.height() * r.height());
        for (at, color) in [
            (r.left_top(), a),
            (r.right_top(), a.lerp_to_gamma(b, t)),
            (r.right_bottom(), b),
            (r.left_bottom(), b.lerp_to_gamma(a, t)),
        ] {
            mesh.colored_vertex(at, color);
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        ui.painter().add(mesh);
        let w = if stacked {
            (width - 32.).max(1.)
        } else {
            ((width - 48.) * 0.5).min(292.)
        };
        let left = r.center().x - if stacked { w / 2. } else { w + 8. };
        for (i, index) in [&mut self.docked, &mut self.floating]
            .into_iter()
            .enumerate()
        {
            let offset = if stacked {
                vec2(0., h + 16.)
            } else {
                vec2(w + 16., 0.)
            };
            let panel =
                Rect::from_min_size(pos2(left, r.top() + 16.) + offset * i as f32, vec2(w, h));
            fill_squircle(ui.painter(), panel, 16., palette.page_surface);
            // The documentation viewport reserves 24 points below both bars.
            let bottom = panel.bottom() - 24.;
            let top = bottom - if i == 0 { 57. } else { 52. };
            let bounds = Rect::from_min_max(pos2(panel.left(), top), pos2(panel.right(), bottom));
            let mut bar = ui.new_child(
                UiBuilder::new()
                    .id_salt(("bars", i))
                    .layout(Layout::top_down(egui::Align::Min))
                    .max_rect(bounds),
            );
            if i == 0 {
                bar.add(
                    NavigationBar::new(index, &LABELS)
                        .icon_painter(paint_item)
                        .default_window_insets_padding(false),
                );
            } else {
                bar.add(
                    FloatingNavigationBar::new(index, &LABELS)
                        .icon_painter(paint_item)
                        .default_window_insets_padding(false),
                );
            }
            let center = pos2(panel.center().x, (panel.top() + top) * 0.5);
            ui.painter_at(panel).text(
                center,
                Align2::CENTER_CENTER,
                format!("Current: {}", LABELS[*index]),
                FontId::proportional(32.0_f32.min(w / 8.3)),
                palette.on_background,
            );
        }
    }
}
