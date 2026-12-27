// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
//! Rust counterpart of docs/demo/src/commonMain/kotlin/NavigationBarDemo.kt.
//! The 632×300 viewport is also usable as a standalone visual regression fixture.
use egui::{Align, Color32, Layout, Mesh, Rect, Sense, Ui, UiBuilder, pos2, vec2};
use miuix::{
    Badge, FloatingNavigationBar, NavigationBar, Palette, Symbol, geometry::fill_squircle,
    typography::TextStyle,
};

const LABELS: [&str; 3] = ["Home", "Profile", "Settings"];
const SYMBOLS: [Symbol; 3] = [Symbol::VerticalSplit, Symbol::Contacts, Symbol::Settings];

/// Two independently selectable examples, just as in the upstream docs.
#[derive(Default)]
pub struct Bars {
    pub docked: usize,
    pub floating: usize,
}

impl Bars {
    pub fn show(&mut self, ui: &mut Ui) {
        let width = ui.available_width();
        let (r, _) = ui.allocate_exact_size(vec2(width, 300.), Sense::hover());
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
        let w = ((width - 48.) * 0.5).clamp(1., 292.);
        let left = r.center().x - w - 8.;
        for (i, index) in [&mut self.docked, &mut self.floating]
            .into_iter()
            .enumerate()
        {
            let origin = pos2(left + (w + 16.) * i as f32, r.top() + 16.);
            let panel = Rect::from_min_size(origin, vec2(w, r.height() - 32.));
            fill_squircle(ui.painter(), panel, 16., palette.page_surface);
            let mut bar = ui.new_child(
                UiBuilder::new()
                    .id_salt(("bars", i))
                    .layout(Layout::bottom_up(Align::Center))
                    .max_rect(panel),
            );
            bar.shrink_clip_rect(panel);
            let response = if i == 0 {
                // The scaffold already supplies the surface behind the bar,
                // including the card's continuous lower corners.
                bar.add(
                    NavigationBar::new(index, &LABELS)
                        .symbols(&SYMBOLS)
                        .color(Color32::TRANSPARENT)
                        .badge(1, Badge::new("8"))
                        .badge(2, Badge::dot()),
                )
            } else {
                bar.add(
                    FloatingNavigationBar::new(index, &LABELS)
                        .symbols(&SYMBOLS)
                        .badge(1, Badge::new("8"))
                        .badge(2, Badge::dot()),
                )
            };
            let center = pos2(panel.center().x, (panel.top() + response.rect.top()) * 0.5);
            let title = TextStyle::new(32.);
            let mut job = title.layout_job(
                ui,
                &format!("Current: {}", LABELS[*index]),
                palette.on_background,
                panel.width(),
            );
            job.halign = Align::Center;
            let painter = ui.painter_at(panel);
            let caption = painter.layout_job(job);
            let at = center - caption.rect.center().to_vec2() + title.galley_offset(ui, &caption);
            painter.galley(at, caption, palette.on_background);
        }
    }
}
