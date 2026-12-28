// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::gpu::Gpu;
use egui::{Color32, Mesh, Pos2, pos2, vec2};

fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w, h))
}

#[test]
fn scratch_keeps_clamped_texels_and_their_bilinear_neighbors() {
    let layer = rect(32., 48., 192., 160.);
    let uv = |r: Rect| Rect::from_min_max(r.min / 256., r.max / 256.);
    let mut pass = LayerPass {
        index: 0,
        padding: 95,
        recorded: None,
        ink: None,
    };
    let crop = |pass: &LayerPass| pass.horizontal_scissor(uv(layer), [256, 256]);
    assert_eq!(crop(&pass), [31, 0, 194, 256]);
    pass.recorded = Some(uv(layer.shrink(0.5)));
    assert_eq!(crop(&pass), [31, 47, 194, 162]);
    pass.ink = Some(rect(60., 100., 120., 50.));
    assert_eq!(crop(&pass), [59, 47, 122, 162]);
    // A mask entirely to the right of the recorded image still reads its
    // last column, as does a single-texel recording.
    pass.recorded = Some(uv(rect(41.5, 75.5, 0., 0.)));
    assert_eq!(crop(&pass), [40, 74, 3, 3]);
}

fn strips(screen: Rect, shift: f32) -> Mesh {
    let mut mesh = Mesh::with_texture(BACKDROP);
    for (y, dy) in [(0., shift), (screen.height() - 32., 0.)] {
        let dest = rect(0., y, screen.width(), 32.);
        let source = dest.translate(vec2(0., dy));
        let uv = Rect::from_min_max(
            (source.min.to_vec2() / screen.size()).to_pos2(),
            (source.max.to_vec2() / screen.size()).to_pos2(),
        );
        mesh.add_rect_with_uv(dest, uv, Color32::WHITE);
    }
    mesh
}

#[test]
fn glass_splits_independent_quads_and_merges_overlapping_halos() {
    let clip_rect = rect(0., 0., 256., 512.);
    let id = TextureId::User(71);
    let mut jobs = [ClippedPrimitive {
        clip_rect,
        primitive: Primitive::Mesh(strips(clip_rect, 0.)),
    }];
    let bands = GlassBands::collect(&mut jobs, id, [128, 256], 0.5).unwrap();
    assert!(matches!(&jobs[0].primitive, Primitive::Mesh(mesh) if mesh.texture_id == id));
    assert_eq!(
        bands.scissors(0).collect::<Vec<_>>(),
        [[0, 0, 128, 18], [0, 238, 128, 18]]
    );
    assert_eq!(
        bands.scissors(13).collect::<Vec<_>>(),
        [[0, 0, 128, 31], [0, 225, 128, 31]]
    );
    assert_eq!(bands.scissors(115).collect::<Vec<_>>(), [[0, 0, 128, 256]]);

    jobs[0].primitive = Primitive::Mesh(strips(clip_rect, 128.));
    let bands = GlassBands::collect(&mut jobs, id, [128, 256], 0.5).unwrap();
    assert_eq!(bands.scissors(0).next(), Some([0, 62, 128, 20]));

    let mut joined = strips(clip_rect, 0.);
    joined.indices[2] = 5;
    jobs[0].primitive = Primitive::Mesh(joined);
    let bands = GlassBands::collect(&mut jobs, id, [128, 256], 0.5).unwrap();
    assert_eq!(bands.scissors(0).collect::<Vec<_>>(), [[0, 0, 128, 256]]);
}

fn unknown_callback(screen: Rect) -> egui::PaintCallback {
    egui::PaintCallback {
        rect: screen,
        callback: std::sync::Arc::new(()),
    }
}

#[test]
fn an_unknown_callback_disables_mask_culling_and_band_splitting() {
    let clip_rect = rect(0., 0., 256., 512.);
    let mut jobs = [
        ClippedPrimitive {
            clip_rect,
            primitive: Primitive::Callback(unknown_callback(clip_rect)),
        },
        ClippedPrimitive {
            clip_rect,
            primitive: Primitive::Mesh(strips(clip_rect, 0.)),
        },
    ];
    assert!(coverage_bounds(&jobs, 1, 1.75).is_none());
    assert!(coverage_bounds(&jobs, 0, 1.75).is_none());
    assert_eq!(
        coverage_bounds(&jobs[1..], 0, 1.75),
        Some(rect(-2., -2., 452., 900.))
    );
    let bands = GlassBands::collect(&mut jobs, TextureId::User(71), [128, 256], 0.5).unwrap();
    assert_eq!(bands.scissors(0).collect::<Vec<_>>(), [[0, 0, 128, 256]]);
}

#[test]
#[ignore = "requires a wgpu adapter"]
fn reduced_scissors_match_the_full_capture_byte_for_byte() -> crate::gpu::Result<()> {
    let mut gpu = pollster::block_on(Gpu::new(None))?;
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(257., 513.));
    let mut render = |masked: bool, fallback: bool| {
        let ctx = egui::Context::default();
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| {
                let p = ctx.layer_painter(egui::LayerId::background());
                let mut stripes = Mesh::default();
                for y in 0..513 {
                    let c = (y * 73) as u8;
                    stripes.add_colored_rect(
                        rect(0., y as f32, 257., 1.),
                        Color32::from_rgb(c, !c, c.rotate_left(3)),
                    );
                }
                p.add(stripes);
                if !masked {
                    p.add(strips(screen, 127.25));
                } else {
                    Preview {
                        config: Config {
                            radius: 100.,
                            noise: 0.0045,
                            ..Default::default()
                        },
                        blend: 10,
                        dark: false,
                        texture: FOREGROUND,
                    }
                    .begin(&p, screen.shrink(12.25));
                    for (x, alpha) in [(19.5, 1), (90.25, 137), (211., 255)] {
                        p.rect_filled(
                            rect(x, 171.25, 24.75, 87.5),
                            6.,
                            Color32::from_white_alpha(alpha),
                        );
                    }
                }
                // An unrecognized callback draws nothing in egui-wgpu. It
                // selects the uncropped path without changing the picture.
                if fallback {
                    p.add(egui::Shape::Callback(unknown_callback(screen)));
                }
                if masked {
                    p.image(
                        FOREGROUND,
                        screen.shrink(12.25),
                        rect(0., 0., 1., 1.),
                        Color32::WHITE,
                    );
                }
            },
        );
        gpu.readback([257, 513], &ctx, output)
    };
    for masked in [false, true] {
        let full = render(masked, true)?;
        let cropped = render(masked, false)?;
        let first = full.iter().zip(&cropped).position(|(a, b)| a != b);
        assert!(
            first.is_none(),
            "masked={masked}, first changed byte {first:?}"
        );
    }
    Ok(())
}
