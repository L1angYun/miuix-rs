// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from AboutPage.kt. The original launcher PNG is Apache-2.0.
// See desktop/assets/logo.NOTICE for provenance and licensing.

use egui::{
    Color32, ColorImage, Context, Id, Mesh, Painter, Pos2, Rect, TextureHandle, TextureOptions,
    Vec2,
};
use miuix::Squircle;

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

pub(super) fn paint(painter: &Painter, center: Pos2, scale: f32, corners: Squircle) {
    // Compose sizes the tile and the image in physical pixels before the
    // scroll animation scales their common graphics layer.
    let ppp = painter.pixels_per_point();
    let tile_px = (88. * ppp).round();
    let image_px = (74. * ppp).round();
    let tile = Rect::from_center_size(center, Vec2::splat(tile_px * scale / ppp));
    if !painter.is_visible() || painter.opacity() <= 0. || !painter.clip_rect().intersects(tile) {
        return;
    }
    let contour = corners.points(tile, 24. * scale);
    if contour.len() < 3 {
        return;
    }
    // Alignment.Center rounds the child's placement, too. For an odd
    // remainder the extra pixel is on the left and top, before scaling.
    let inset_px = ((tile_px - image_px) * 0.5).round();
    let image_min = tile.min + Vec2::splat(inset_px * scale / ppp);
    let image_side = image_px * scale / ppp;
    // All four edges of the original PNG are opaque white. ClampToEdge
    // extends them across the 7dp surround, so the artwork and its tile
    // fade together exactly once, like the single graphicsLayer in Kotlin.
    let handle = texture(painter.ctx());
    let mut path = egui::epaint::tessellator::Path::default();
    path.add_line_loop(&contour);
    let mut mesh = Mesh::with_texture(handle.id());
    path.fill_with_uv(
        ppp.recip(),
        Color32::WHITE,
        handle.id(),
        |p| ((p - image_min) / image_side).to_pos2(),
        &mut mesh,
    );
    painter.add(mesh);
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{LayerId, Shape, pos2};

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
    fn image_placement_rounds_in_pixels_before_scroll_scaling() {
        let ctx = Context::default();
        let center = pos2(136., 239.2);
        for (density, tile_px, image_px, inset_px) in [
            (1., 88., 74., 7.),
            (1.25, 110., 93., 9.),
            (1.5, 132., 111., 11.),
            (1.75, 154., 130., 12.),
        ] {
            for scale in [1., 0.975, 0.95] {
                let mut input = egui::RawInput::default();
                input
                    .viewports
                    .entry(input.viewport_id)
                    .or_default()
                    .native_pixels_per_point = Some(density);
                let frame = ctx.run(input, |ctx| {
                    paint(
                        &ctx.layer_painter(LayerId::background()),
                        center,
                        scale,
                        Squircle::default(),
                    );
                });
                assert_eq!(frame.pixels_per_point, density);
                let Shape::Mesh(mesh) = &frame.shapes[0].shape else {
                    panic!("expected launcher mesh")
                };
                // Reconstruct the image origin from the texture mapping in
                // unscaled tile pixels, independently of the contour's AA.
                for v in &mesh.vertices {
                    let pixel = (v.pos - center) * (density / scale) + Vec2::splat(tile_px * 0.5);
                    let origin = pixel - v.uv.to_vec2() * image_px;
                    assert!(
                        (origin - Vec2::splat(inset_px)).length() < 0.001,
                        "density={density} scale={scale} origin={origin:?}"
                    );
                }
            }
        }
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
                paint(&painter, center, scale, Squircle::default());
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
