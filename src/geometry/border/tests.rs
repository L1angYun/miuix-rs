// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::geometry::squircle_points_with_extension;
use egui::{Context, LayerId, RawInput, Stroke, ViewportId, vec2};

fn frame(ctx: &Context, density: f32, draw: impl Fn(&Painter)) -> Vec<Arc<Mesh>> {
    let mut input = RawInput::default();
    input
        .viewports
        .get_mut(&ViewportId::ROOT)
        .unwrap()
        .native_pixels_per_point = Some(density);
    ctx.run(input, |ctx| draw(&ctx.layer_painter(LayerId::background())))
        .shapes
        .into_iter()
        .filter_map(|entry| match entry.shape {
            Shape::Mesh(mesh) => Some(mesh),
            _ => None,
        })
        .collect()
}

fn rect() -> Rect {
    Rect::from_min_size(pos2(24., 16.), vec2(144., 64.))
}

#[test]
fn no_hairline_for_hidden_or_degenerate_borders() {
    let out = frame(&Context::default(), 1.75, |p| {
        for width in [-1., 0., f32::NAN, f32::INFINITY, 64., 65.] {
            squircle_border(p, rect(), 8., (width, Color32::RED));
        }
        for bounds in [Rect::ZERO, Rect::NOTHING, Rect::EVERYTHING] {
            squircle_border(p, bounds, 8., (1., Color32::RED));
        }
        squircle_border(p, rect(), 8., Stroke::new(1_f32, Color32::TRANSPARENT));
        let hidden = p.with_clip_rect(Rect::from_min_size(Pos2::ZERO, vec2(8., 8.)));
        squircle_border(
            &hidden,
            rect(),
            8.,
            PathStroke::new_uv(1_f32, |_, _| panic!("hidden")),
        );
    });
    assert!(out.is_empty());
}

#[test]
fn clips_over_the_flat_interior_skip_the_mesh_but_keep_corner_tiles() {
    let meshes = frame(&Context::default(), 1., |p| {
        let center = rect().center();
        for size in [vec2(12., 48.), vec2(120., 10.)] {
            let interior = p.with_clip_rect(Rect::from_center_size(center, size));
            squircle_border(
                &interior,
                rect(),
                16.,
                PathStroke::new_uv(2_f32, |_, _| panic!("inside the hole")),
            );
        }
        let tile = Rect::from_min_size(rect().min + vec2(4., 4.), vec2(2., 2.));
        squircle_border(&p.with_clip_rect(tile), rect(), 16., (2., Color32::WHITE));
    });
    assert_eq!(meshes.len(), 1);
}

#[test]
fn corner_limits_and_extension_are_applied_to_the_outer_edge() {
    let ctx = Context::default();
    ctx.tessellation_options_mut(|o| o.feathering = false);
    let out = frame(&ctx, 1., |p| {
        for (radius, extension) in [
            (12., 1.5),
            (12., -1.),
            (12., 12.),
            (12., f32::NAN),
            (f32::NAN, 1.5),
            (f32::INFINITY, 1.5),
        ] {
            squircle_border_with_extension(p, rect(), radius, extension, (1., Color32::BLUE));
        }
    });
    for (mesh, span) in out.iter().zip([18., 12., 24., 13.2, 0., 48.]) {
        let p = mesh.vertices[0].pos;
        assert!((p.x - rect().left() - span).abs() < 0.001, "{p:?} {span}");
        assert!((p.y - rect().top()).abs() < 0.001);
    }
    assert_eq!(out.len(), 6);
}

#[test]
fn circle_border_keeps_the_same_hole_and_outer_edge_across_extensions() {
    let bounds = Rect::from_min_size(pos2(24., 16.), vec2(42., 42.));
    for width in [2., 19., 22.] {
        let out = frame(&Context::default(), 1.5, |p| {
            for extension in [1., 1.1, 2.] {
                squircle_border_with_extension(p, bounds, 21., extension, (width, Color32::WHITE));
            }
        });
        assert_eq!(out.len(), 3);
        for mesh in &out[1..] {
            assert_eq!(mesh.vertices, out[0].vertices);
            assert_eq!(mesh.indices, out[0].indices);
        }
    }
}

#[test]
fn border_cache_shares_invariant_outlines_and_rebuilds_after_resize() {
    let ctx = Context::default();
    ctx.tessellation_options_mut(|o| o.feathering = false);
    let draw = |width, radius, extension| {
        let bounds = Rect::from_min_size(pos2(24., 16.), vec2(width, 80.));
        let key = Key {
            rect: bounds,
            radius,
            extension,
            width: 2.,
            feather: 0.,
            ink: Color32::BLUE,
        };
        let mesh = frame(&ctx, 1., |p| {
            squircle_border_with_extension(p, bounds, radius, extension, (key.width, key.ink));
        })
        .pop()
        .unwrap();
        // The cold builder still sees the unmodified extension.
        let fresh = Builder::default().compute(key);
        assert_eq!(mesh.vertices, fresh.vertices);
        assert_eq!(mesh.indices, fresh.indices);
        mesh
    };
    for radius in [16., 20., 24., 12.] {
        draw(80., radius, 1.1);
    }
    let circle = draw(80., 40., 1.1);
    assert!(Arc::ptr_eq(&circle, &draw(80., 40., 1.)));
    assert!(Arc::ptr_eq(&circle, &draw(80., 40., 2.)));
    let capsule = draw(144., 40., 1.);
    let extended = draw(144., 40., 1.1);
    assert_ne!(capsule.vertices, extended.vertices);
    let square = draw(144., 0., 1.);
    assert!(Arc::ptr_eq(&square, &draw(144., 0., 2.)));
    assert!(!Arc::ptr_eq(&circle, &draw(80., 40., 1.1)));
    draw(80., 20., 1.1);
}

#[test]
fn wide_borders_cover_each_point_once_and_preserve_the_hole() {
    let ctx = Context::default();
    ctx.tessellation_options_mut(|o| o.feathering = false);
    for radius in [0., 3., 16., 32.] {
        let path = squircle_points_with_extension(rect(), radius, 1.5);
        for width in [1.25, 9., 28., 32., 63.] {
            let meshes = frame(&ctx, 1., |p| {
                squircle_border_with_extension(p, rect(), radius, 1.5, (width, Color32::WHITE));
            });
            let mesh = &meshes[0];
            assert!(mesh.is_valid());
            assert!(mesh.vertices.len() <= 2 * path.len());
            for y in (0..64).step_by(3) {
                for x in (0..144).step_by(4) {
                    let point = rect().min + vec2(x as f32 + 0.413, y as f32 + 0.719);
                    let depth = path
                        .iter()
                        .zip(path.iter().cycle().skip(1))
                        .map(|(&a, &b)| (b - a).normalized().rot90().dot(a - point))
                        .fold(f32::INFINITY, f32::min);
                    let count = mesh
                        .indices
                        .as_chunks::<3>()
                        .0
                        .iter()
                        .filter(|indices| {
                            let vertex = |i: usize| mesh.vertices[indices[i] as usize].pos;
                            (0..3).all(|i| {
                                let a = vertex(i);
                                let b = vertex((i + 1) % 3);
                                (b - a).rot90().dot(a - point) > 0.
                            })
                        })
                        .count();
                    assert_eq!(
                        count,
                        usize::from(depth > 0. && depth < width),
                        "r={radius} w={width} at {point:?}, depth={depth}"
                    );
                }
            }
        }
    }
}

#[test]
fn shrinking_a_subpixel_hole_combines_both_edges_in_one_pass() {
    // Across the straight section of a 65 px capsule, the middle pixel
    // spans [32, 33]. A 32.25 px inside stroke covers 1/4 from each side.
    let mut builder = Builder::default();
    for density in [1_f32, 1.5, 2., 3.] {
        for vertical in [false, true] {
            let local = |x, y| (if vertical { vec2(y, x) } else { vec2(x, y) }) / density;
            let rect = Rect::from_min_size(Pos2::ZERO, local(143., 65.));
            let pixel = rect.min + local(69.5, 32.5);
            for (radius, extension) in [(32.5, 1.1), (32.5, 2.), (18., 1.5)] {
                for width in [32.125_f32, 32.25, 32.375, 32.5, 32.75, 32.25] {
                    let ink = Color32::from_white_alpha(128);
                    let key = Key {
                        rect,
                        radius: radius / density,
                        extension,
                        width: width / density,
                        feather: 1. / density,
                        ink,
                    };
                    let mesh = builder.compute(key);
                    let expected = ink.gamma_multiply((2. * (width - 32.)).min(1.));
                    let mut hits = 0;
                    for tri in mesh.indices.as_chunks::<3>().0 {
                        let vertices = tri.map(|i| &mesh.vertices[i as usize]);
                        if (0..3).all(|i| {
                            let a = vertices[i].pos;
                            let edge = vertices[(i + 1) % 3].pos - a;
                            let side = edge.rot90().dot(a - pixel);
                            // Top-left rasterization rule for a fan seam
                            // through the centre of the vertical capsule.
                            side > 0.
                                || (side == 0. && (edge.y < 0. || (edge.y == 0. && edge.x > 0.)))
                        }) {
                            hits += 1;
                            assert_eq!(vertices.map(|v| v.color), [expected; 3]);
                        }
                    }
                    assert_eq!(hits, 1, "{density} {vertical} {radius} {extension} {width}");
                }
            }
        }
    }
}

#[test]
fn very_large_and_subpixel_capsules_have_bounded_tessellation() {
    for size in [vec2(0.75, 100.), vec2(120., 16.), vec2(80_000., 80_000.)] {
        let mesh = Builder::default().compute(Key {
            rect: Rect::from_min_size(Pos2::ZERO, size),
            radius: size.min_elem() * 0.5,
            extension: 2.,
            width: size.min_elem() * 0.2,
            feather: 1. / 1.75,
            ink: Color32::WHITE,
        });
        assert!(mesh.is_valid() && !mesh.indices.is_empty());
        assert!(mesh.vertices.iter().all(|v| v.pos.is_finite()));
        // At most four rings around four corners, each containing the
        // contour sampler's capped 192 chords and one endpoint.
        assert!(mesh.vertices.len() <= 4 * 4 * 193);
        assert!(mesh.indices.len() <= 6 * mesh.vertices.len());
    }
}

#[test]
fn subpixel_strokes_scale_with_density_and_static_frames_reuse_the_mesh() {
    let ctx = Context::default();
    let draw = |p: &Painter| squircle_border(p, rect(), 14., (0.25, Color32::WHITE));
    for scale in [1., 1.75, 3.] {
        let a = frame(&ctx, scale, draw);
        let b = frame(&ctx, scale, draw);
        assert!(Arc::ptr_eq(&a[0], &b[0]));
        let peak = a[0].vertices.iter().map(|v| v.color.a()).max().unwrap();
        assert_eq!(peak, Color32::WHITE.gamma_multiply(0.25 * scale).a());
        frame(&ctx, scale, |_| {});
        let next = frame(&ctx, scale, draw);
        assert!(!Arc::ptr_eq(&next[0], &a[0]));
    }
}

#[test]
fn moving_and_recoloring_never_reuses_an_already_translated_vertex() {
    let mut builder = Builder::default();
    let original = Key {
        rect: rect(),
        radius: 16.,
        extension: 1.5,
        width: 2.25,
        feather: 1. / 1.75,
        ink: Color32::from_rgba_unmultiplied(31, 70, 144, 184),
    };
    let first = builder.compute(original);
    let positions = builder.offsets.clone();
    for y in [0.125, 68_000.5, -120., 0.125] {
        let key = Key {
            rect: rect().translate(vec2(0.25, y)),
            ink: Color32::from_white_alpha(64),
            ..original
        };
        let actual = builder.compute(key);
        let cold = Builder::default().compute(key);
        assert_eq!(actual.vertices, cold.vertices);
        assert_eq!(actual.indices, cold.indices);
        assert_eq!(builder.offsets, positions);
    }
    let returned = builder.compute(original);
    assert_eq!(returned.vertices, first.vertices);
    for width in [0.125, 1., 12., 31.999, 32., 44., 2.25] {
        let key = Key { width, ..original };
        let actual = builder.compute(key);
        let cold = Builder::default().compute(key);
        assert!(actual.is_valid() && !actual.indices.is_empty());
        assert_eq!(actual.vertices, cold.vertices);
        assert_eq!(actual.indices, cold.indices);
    }
}

#[test]
fn animated_radius_rebuilds_faces_in_the_existing_ring_buffer() {
    let mut builder = Builder::default();
    let mut key = Key {
        rect: rect(),
        radius: 16.,
        extension: 1.5,
        width: 2.,
        feather: 1.,
        ink: Color32::WHITE,
    };
    let _ = builder.compute(key);
    let storage = builder.offsets.as_ptr();
    for radius in [12., 2., 8., 16.] {
        key.radius = radius;
        let actual = builder.compute(key);
        let cold = Builder::default().compute(key);
        assert_eq!(actual.indices, cold.indices);
        assert_eq!(actual.vertices, cold.vertices);
        assert!(!actual.vertices.is_empty());
        assert_eq!(builder.offsets.as_ptr(), storage);
    }
}

#[test]
fn width_animation_reuses_only_compatible_outer_rings() {
    let mut builder = Builder::default();
    for (radius, feather) in [(15., 0.), (15., 1.), (32., 1.), (32., 0.5)] {
        for width in [1., 2., 16., 32., 48., 0.25, 0.5, 1.] {
            let key = Key {
                rect: rect(),
                radius,
                extension: 1.5,
                width,
                feather,
                ink: Color32::RED,
            };
            let warm = builder.compute(key);
            let fresh = Builder::default().compute(key);
            assert!(!warm.indices.is_empty());
            assert_eq!(warm.vertices, fresh.vertices);
            assert_eq!(warm.indices, fresh.indices);
        }
    }
}

#[test]
fn collapsed_corners_skip_zero_area_triangles() {
    let mut builder = Builder::default();
    let mesh = builder.compute(Key {
        rect: rect(),
        radius: 3.,
        extension: 1.5,
        width: 12.,
        feather: 0.,
        ink: Color32::BLUE,
    });
    let n = builder.faces.len();
    assert_eq!(mesh.indices.len() / 3, n + 4);
    for tri in mesh.indices.as_chunks::<3>().0 {
        let v = |i: usize| mesh.vertices[tri[i] as usize].pos;
        assert_ne!(v(0), v(1));
        assert_ne!(v(1), v(2));
        assert_ne!(v(2), v(0));
    }
}

#[test]
fn a_brush_uses_current_colors_without_contaminating_the_cached_mask() {
    let ctx = Context::default();
    for tint in [Color32::RED, Color32::GREEN] {
        let painted = frame(&ctx, 1., |p| {
            let stroke = PathStroke::new_uv(2_f32, move |bounds, at| {
                assert_eq!(bounds, rect());
                assert!(bounds.contains(at));
                if at.x < bounds.center().x {
                    tint
                } else {
                    Color32::BLUE
                }
            });
            squircle_border(p, rect(), 14., stroke.outside());
            squircle_border(p, rect(), 14., (2., Color32::WHITE));
        });
        assert!(painted[0].vertices.iter().any(|v| v.color == tint));
        assert!(painted[0].vertices.iter().any(|v| v.color == Color32::BLUE));
        assert!(
            painted[1]
                .vertices
                .iter()
                .all(|v| matches!(v.color, Color32::WHITE | Color32::TRANSPARENT))
        );
    }
}
