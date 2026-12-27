// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from AboutPage.kt. The original launcher PNG is Apache-2.0.
// See desktop/assets/logo.NOTICE for provenance and licensing.

use egui::{
    Color32, ColorImage, Context, Id, Mesh, Painter, Pos2, Rect, TextureHandle, TextureOptions,
    Vec2, pos2,
};
use miuix::geometry::squircle_points;

fn decode() -> ColorImage {
    let mut reader = png::Decoder::new(&include_bytes!("../../assets/logo.png")[..])
        .read_info()
        .expect("embedded Miuix launcher");
    let mut pixels = vec![0; reader.output_buffer_size()];
    let frame = reader
        .next_frame(&mut pixels)
        .expect("complete launcher PNG");
    ColorImage::from_rgba_unmultiplied(
        [frame.width as usize, frame.height as usize],
        &pixels[..frame.buffer_size()],
    )
}

fn texture(ctx: &Context) -> TextureHandle {
    let id = Id::new("about.launcher");
    if let Some(handle) = ctx.data(|d| d.get_temp::<TextureHandle>(id)) {
        return handle;
    }
    let handle = ctx.load_texture("about.launcher", decode(), TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, handle.clone()));
    handle
}

pub(super) fn paint(painter: &Painter, center: Pos2, scale: f32) {
    // Compose sizes the tile and the image in physical pixels before the
    // scroll animation scales their common graphics layer.
    let ppp = painter.pixels_per_point();
    let side = |dp: f32| (dp * ppp).round() * scale / ppp;
    let tile = Rect::from_center_size(center, Vec2::splat(side(88.)));
    if !painter.is_visible() || painter.opacity() <= 0. || !painter.clip_rect().intersects(tile) {
        return;
    }
    let contour = squircle_points(tile, 24. * scale);
    if contour.len() < 3 {
        return;
    }
    // All four edges of the original PNG are opaque white. ClampToEdge
    // extends them across the 7dp surround, so the artwork and its tile
    // fade together exactly once, like the single graphicsLayer in Kotlin.
    let handle = texture(painter.ctx());
    let mut path = egui::epaint::tessellator::Path::default();
    path.add_line_loop(&contour);
    let mut mesh = Mesh::with_texture(handle.id());
    path.fill_with_uv(
        painter.pixels_per_point().recip(),
        Color32::WHITE,
        handle.id(),
        |p| pos2(0.5, 0.5) + (p - center) / side(74.),
        &mut mesh,
    );
    painter.add(mesh);
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{LayerId, Shape};

    #[test]
    fn launcher_has_the_original_facets_and_white_surround() {
        let image = decode();
        assert_eq!(image.size, [720, 720]);
        for i in 0..720 {
            for p in [(i, 0), (i, 719), (0, i), (719, i)] {
                assert_eq!(image[p], Color32::WHITE);
            }
        }
        assert_eq!(image[(360, 120)], Color32::from_rgb(54, 163, 254));
        assert_eq!(image[(240, 360)], Color32::from_rgb(47, 83, 155));
        assert_eq!(image[(360, 360)], Color32::from_rgb(233, 243, 255));
        assert_eq!(image[(360, 590)], Color32::from_rgb(37, 97, 203));
    }

    #[test]
    fn scroll_scales_one_mesh_without_reuploading_the_texture() {
        let ctx = Context::default();
        let center = pos2(136., 239.2);
        let mut previous = None;
        for (scale, opacity) in [(1., 1.), (0.975, 0.5), (0.95, 0.)] {
            let frame = ctx.run(Default::default(), |ctx| {
                let mut painter = ctx.layer_painter(LayerId::background());
                painter.multiply_opacity(opacity);
                paint(&painter, center, scale);
            });
            if opacity == 0. {
                assert!(frame.shapes.is_empty());
                continue;
            }
            assert_eq!(frame.shapes.len(), 1);
            let Shape::Mesh(mesh) = &frame.shapes[0].shape else {
                panic!("expected launcher mesh")
            };
            if let Some(id) = previous {
                assert_eq!(mesh.texture_id, id);
                assert!(!frame.textures_delta.set.iter().any(|(key, _)| *key == id));
            } else {
                previous = Some(mesh.texture_id);
            }
            let bounds = mesh.calc_bounds();
            assert!((bounds.center() - center).length() < 0.001);
            let aa = frame.pixels_per_point.recip();
            assert!((bounds.width() - 88. * scale - aa).abs() < 0.001);
            for v in &mesh.vertices {
                let pos = center + (v.uv - pos2(0.5, 0.5)) * (74. * scale);
                assert!((pos - v.pos).length() < 0.001);
                assert!(v.color.a() == 0 || v.color == Color32::WHITE.gamma_multiply(opacity));
            }
        }
    }
}
