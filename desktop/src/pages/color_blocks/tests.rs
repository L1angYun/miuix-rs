// SPDX-License-Identifier: GPL-3.0-only

use super::super::colors;
use super::*;
use egui::{Align, CentralPanel, Context, Frame, StrokeKind, pos2};
use miuix::typography::{TextStyle, TextStyles};

#[test]
fn visible_rows_cover_fractional_scroll_clips_and_clamp_the_last_item() {
    for density in [1., 1.25, 1.75] {
        let grid = SwatchGrid::new(density);
        let card = Rect::from_min_size(pos2(20., -123.5), vec2(400., grid.height(51)));
        for i in [0, 13, 50] {
            let cell = grid.cell(card, i);
            let clip = Rect::from_center_size(cell.center(), vec2(500., 1. / density));
            let row = i / 2 * 2;
            assert_eq!(visible(grid, card, clip, 51), row..(row + 2).min(51));
            let trailing = clip.translate(vec2(0., cell.height() * 0.5));
            assert!(visible(grid, card, trailing, 51).contains(&i));
        }
        assert!(visible(grid, card, card.translate(vec2(0., card.height())), 51).is_empty());
    }
}

#[test]
fn odd_spare_pixels_round_the_box_before_centering_its_text() {
    for density in [1., 1.25, 1.75] {
        let bounds = Rect::from_min_size(Pos2::ZERO, vec2(350., 100.) / density);
        let anchor = text_origin(bounds, density, 121. / density, 27.) * density;
        assert!(anchor.distance(pos2(175.5, 37.)) < 0.001);
        let clipped = text_origin(bounds, density, 400. / density, 130.) * density;
        assert!(clipped.distance(pos2(175., 0.)) < 0.001);
    }
}

#[test]
fn swatches_use_the_local_main_style_and_overlay_an_inside_border() {
    let ctx = Context::default();
    let mut scheme = miuix::Colors::fixed(false);
    scheme.on_primary = C::from_white_alpha(120);
    let raw = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(460., 170.))),
        ..Default::default()
    };
    let out = ctx.run(raw, |ctx| {
        CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
            let mut styles = TextStyles::of(ui);
            styles.main = TextStyle::new(19.);
            let content = styles.scope(ui, |ui| colors(ui, scheme));
            assert!(content.response.rect.height() >= 5. * SwatchGrid::measure(ui).height(52));
        });
    });
    let mut paths = out.shapes.iter().filter_map(|s| match &s.shape {
        Shape::Path(path) => Some(path),
        _ => None,
    });
    let block = paths.find(|p| p.fill == scheme.primary).unwrap();
    let edge = paths.next().unwrap();
    assert_eq!(block.stroke.width, 0.);
    assert_eq!(edge.points, block.points);
    assert_eq!(edge.stroke.kind, StrokeKind::Inside);
    assert_eq!(edge.stroke.width, 1.);
    assert!(matches!(
        edge.stroke.color,
        egui::epaint::ColorMode::Solid(color) if color == scheme.on_primary
    ));
    let label = out
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            Shape::Text(text) if text.galley.text() == "Primary" => Some(&text.galley.job),
            _ => None,
        })
        .unwrap();
    assert_eq!(label.halign, Align::Center);
    assert_eq!(label.sections[0].format.font_id.size, 19.);
    assert_eq!(label.sections[0].format.color, scheme.on_primary);
}
