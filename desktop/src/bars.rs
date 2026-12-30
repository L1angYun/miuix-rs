// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
//! Rust counterpart of docs/demo/src/commonMain/kotlin/NavigationBarDemo.kt.
//! The 632×300 viewport is also usable as a standalone visual regression fixture.
use egui::{
    Align, Color32, Layout, Mesh, Rect, Sense, Ui, UiBuilder, emath::GuiRounding, pos2, vec2,
};
use miuix::{
    Badge, FloatingNavigationBar, NavigationBar, Palette, Symbol, geometry::fill_squircle,
    typography::TextStyles,
};

const LABELS: [&str; 3] = ["Home", "Profile", "Settings"];
const SYMBOLS: [Symbol; 3] = [Symbol::VerticalSplit, Symbol::Contacts, Symbol::Settings];

/// Two independently selectable examples, just as in the upstream docs.
#[derive(Default)]
pub struct Bars {
    pub docked: usize,
    pub floating: usize,
}

// NavigationBarDemo.kt lays out two equal weights inside a centered,
// padded, width-limited Row. Its first logical child absorbs rounding.
fn panels(viewport: Rect, density: f32, rtl: bool) -> [Rect; 2] {
    let size = (viewport.size() * density).round();
    let pad = (16. * density).round();
    let width = (size.x - 2. * pad).clamp(0., (600. * density).round());
    let left = ((size.x - width) * 0.5).round();
    let usable = (width - pad).max(0.);
    let second = (usable * 0.5).round();
    let origin = viewport.min.round_to_pixels(density);
    let card = |w, at_start| {
        let x = if at_start != rtl {
            left
        } else {
            left + width - w
        };
        Rect::from_min_size(
            origin + vec2(x, pad) / density,
            vec2(w, (size.y - 2. * pad).max(0.)) / density,
        )
    };
    [card(usable - second, true), card(second, false)]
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
        let rtl = ui.layout().prefer_right_to_left();
        let cards = panels(r, ui.pixels_per_point(), rtl);
        let align = if rtl { Align::Max } else { Align::Min };
        let title = TextStyles::of(ui).title1;
        for (i, index) in [&mut self.docked, &mut self.floating]
            .into_iter()
            .enumerate()
        {
            let panel = cards[i];
            if !panel.is_positive() {
                continue;
            }
            fill_squircle(ui.painter(), panel, 16., palette.page_surface);
            let mut bar = ui.new_child(
                UiBuilder::new()
                    .id_salt(("bars", i))
                    .layout(Layout::bottom_up(align))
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

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{CentralPanel, Context, Event, Frame, Modifiers, PointerButton, Pos2, RawInput};

    #[test]
    fn cards_share_physical_pixels_before_mirroring_their_order() {
        for (density, width, left, first, second) in [
            (1., 632., 16., 292., 292.),
            (1.25, 761., 20., 350., 351.),
            (2., 1299., 50., 584., 584.),
        ] {
            let screen = Rect::from_min_size(Pos2::ZERO, vec2(width / density, 300.));
            for rtl in [false, true] {
                let [docked, floating] = panels(screen, density, rtl);
                let px = |x: f32| (x * density).round();
                assert_eq!(px(docked.width()), first);
                assert_eq!(px(floating.width()), second);
                let (a, b) = if rtl {
                    (floating, docked)
                } else {
                    (docked, floating)
                };
                assert_eq!(px(a.left()), left);
                assert_eq!(px(b.left() - a.right()), px(16.));
            }
        }
    }

    #[test]
    fn both_panel_headings_follow_the_active_title_style() {
        let ctx = Context::default();
        let mut bars = Bars::default();
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(632., 300.))),
            ..Default::default()
        };
        let frame = ctx.run(input, |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                TextStyles {
                    title1: miuix::typography::TextStyle::new(22.),
                    ..TextStyles::of(ui)
                }
                .scope(ui, |ui| bars.show(ui));
            });
        });
        let sizes = frame
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == "Current: Home" => {
                    Some(t.galley.job.sections[0].format.font_id.size)
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(sizes, [22., 22.]);
    }

    #[test]
    fn each_card_keeps_its_own_selection_and_logical_reading_order() {
        for rtl in [false, true] {
            let ctx = Context::default();
            let mut bars = Bars {
                docked: 1,
                floating: 1,
            };
            let mut draw = |events| {
                let input = RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(632., 300.))),
                    events,
                    ..Default::default()
                };
                let _ = ctx.run(input, |ctx| {
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        let align = if rtl { Align::Max } else { Align::Min };
                        ui.with_layout(Layout::top_down(align), |ui| bars.show(ui));
                    });
                });
                (bars.docked, bars.floating)
            };
            draw(vec![]);
            let mut tap = |x| {
                let pos = pos2(x, 240.);
                let button = |pressed| Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                };
                draw(vec![Event::PointerMoved(pos), button(true)]);
                draw(vec![button(false)])
            };
            assert_eq!(tap(102.), if rtl { (1, 2) } else { (0, 1) });
            assert_eq!(tap(530.), (0, 2));
        }
    }
}
