// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use egui::{CentralPanel, Context, Frame, RawInput, epaint::ClippedShape};

fn frame<W>(ctx: &Context, time: f64, widget: impl Fn() -> W) -> (Rect, Vec<ClippedShape>)
where
    W: Widget,
{
    let mut rect = Rect::NOTHING;
    let out = ctx.run(
        RawInput {
            time: Some(time),
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400., 160.))),
            ..Default::default()
        },
        |ctx| {
            CentralPanel::default()
                .frame(Frame::NONE)
                .show(ctx, |ui| rect = ui.add(widget()).rect);
        },
    );
    (rect, out.shapes)
}

#[test]
fn orbit_starts_on_mount_then_rotates_in_eight_hundred_ms() {
    let ctx = Context::default();
    for (i, dir) in [Vec2::X, Vec2::Y, -Vec2::X, -Vec2::Y, Vec2::X]
        .into_iter()
        .enumerate()
    {
        let (rect, shapes) = frame(&ctx, 5. + i as f64 * 0.2, InfiniteProgressIndicator::new);
        assert_eq!(rect.size(), Vec2::splat(20.));
        let dot = shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Circle(c) if c.radius == 2. => Some(c),
                _ => None,
            })
            .unwrap();
        assert!(dot.center.distance(rect.center() + dir * 5.) < 0.001);
        assert_eq!(dot.fill, Color32::from_gray(0x88));
    }
    let (_, shapes) = frame(&ctx, 6., || {
        InfiniteProgressIndicator::new()
            .size(40.)
            .orbiting_dot_size(4.)
            .stroke_width(3.)
            .color(Color32::GREEN)
    });
    assert!(shapes.iter().any(|s|matches!(&s.shape, Shape::Circle(c) if c.stroke.width==3. && c.stroke.color==Color32::GREEN)));
}

#[test]
fn halfway_arc_includes_half_the_minimum_sweep_and_custom_stroke() {
    let ctx = Context::default();
    let (r, shapes) = frame(&ctx, 0., || {
        ProgressIndicator::new(0.5)
            .circular()
            .stroke_width(6.)
            .width(60.)
    });
    let arc = shapes
        .iter()
        .find_map(|s| match &s.shape {
            Shape::Path(p) => Some(p),
            _ => None,
        })
        .unwrap();
    assert_eq!(arc.stroke.width, 6.);
    let expected = r.center() + Vec2::angled(90.05_f32.to_radians()) * 27.;
    assert!(arc.points.last().unwrap().distance(expected) < 0.001);
}

#[test]
fn translucent_ring_covers_the_minimum_arc_and_meeting_caps_only_once() {
    let ctx = Context::default();
    let fg = Color32::from_white_alpha(112);
    for fraction in [0., 0.5, 0.999] {
        let (rect, output) = frame(&ctx, 0., || {
            ProgressIndicator::new(fraction)
                .circular()
                .foreground_color(fg)
        });
        let mesh = output
            .iter()
            .find_map(|entry| match &entry.shape {
                Shape::Mesh(m) => Some(m),
                _ => None,
            })
            .unwrap();
        assert!(mesh.is_valid());
        assert!(
            mesh.vertices
                .iter()
                .all(|v| v.pos.is_finite() && v.color.a() <= fg.a())
        );
        assert!(
            !output
                .iter()
                .any(|entry| matches!(&entry.shape, Shape::Circle(c) if c.fill == fg))
        );
        // Probe the inside of the short arc, then the cap near its start.
        // At nearly 360 degrees both original cap discs would cover this gap.
        let start = -std::f32::consts::FRAC_PI_2;
        let sweep = (0.1 + 359.9 * fraction).to_radians();
        let gap = std::f32::consts::TAU - sweep;
        for angle in [start + 0.37 * sweep, start - 0.31 * gap.min(0.1)] {
            let sample = rect.center() + Vec2::angled(angle) * 13.1;
            let mut layers = 0;
            for tri in mesh.triangles() {
                let vertices = tri.map(|i| mesh.vertices[i as usize]);
                let [a, b, c] = vertices.map(|v| v.pos);
                let side = |a: Pos2, b: Pos2| (sample - a).dot((b - a).rot90());
                let signs = [side(a, b), side(b, c), side(c, a)];
                if signs.iter().all(|s| *s < 0.) || signs.iter().all(|s| *s > 0.) {
                    layers += 1;
                    assert!(vertices.iter().all(|v| v.color == fg));
                }
            }
            assert_eq!(layers, 1, "fraction {fraction}, angle {angle}");
        }
    }
}

#[test]
fn a_second_indicator_starts_at_zero_while_its_neighbor_keeps_rotating() {
    let ctx = Context::default();
    for (time, n) in [(8., 1), (8.2, 2), (8.4, 2)] {
        let mut centers = Vec::new();
        let out = ctx.run(
            RawInput {
                time: Some(time),
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    centers.clear();
                    for _ in 0..n {
                        centers.push(ui.add(InfiniteProgressIndicator::new()).rect.center());
                    }
                });
            },
        );
        let dots = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                Shape::Circle(c) if c.radius == 2. => Some(c.center),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(dots.len(), n);
        for (i, at) in dots.into_iter().enumerate() {
            let turn = ((time - 8.) / 0.8) as f32 - i as f32 * 0.25;
            let expected = centers[i] + Vec2::angled(std::f32::consts::TAU * turn) * 5.;
            assert!(at.distance(expected) < 0.001);
        }
    }
}

#[test]
fn indeterminate_ring_rotation_and_sweep_have_separate_periods() {
    let ctx = Context::default();
    for (elapsed, sweep) in [(0., 30_f32), (0.8, 120.), (1., 97.5), (1.6, 30.)] {
        let (rect, shapes) = frame(&ctx, 2.25 + elapsed, || {
            ProgressIndicator::indeterminate().circular()
        });
        let arc = shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Path(p) => Some(p),
                _ => None,
            })
            .unwrap();
        let start = elapsed as f32 * std::f32::consts::TAU;
        let at = |angle| rect.center() + Vec2::angled(angle) * 13.;
        assert!(arc.points[0].distance(at(start)) < 0.001);
        assert!(
            arc.points
                .last()
                .unwrap()
                .distance(at(start + sweep.to_radians()))
                < 0.001
        );
    }
}

#[test]
fn faded_indeterminate_ring_matches_a_single_translucent_stroke() {
    let inherited = Context::default();
    let explicit = Context::default();
    let arc = |ctx: &Context, time, opacity, color| {
        let (_, shapes) = frame(ctx, time, || {
            move |ui: &mut Ui| {
                ui.multiply_opacity(opacity);
                ui.add(
                    ProgressIndicator::indeterminate()
                        .circular()
                        .background_color(Color32::TRANSPARENT)
                        .foreground_color(color),
                )
            }
        });
        assert!(!shapes.iter().any(|s| matches!(&s.shape,
            Shape::Circle(c) if c.fill != Color32::TRANSPARENT)));
        shapes
            .into_iter()
            .find_map(|s| match s.shape {
                Shape::Mesh(mesh) => Some(mesh),
                _ => None,
            })
            .expect("the arc and its caps must share a mesh")
    };
    // Follow both sweep extremes and a rotation wrap while the parent fades.
    for (time, opacity) in [(0., 0.25), (0.8, 0.5), (1., 0.75), (1.6, 0.5)] {
        let color = Color32::RED.gamma_multiply(opacity);
        let a = arc(&inherited, time, opacity, Color32::RED);
        let b = arc(&explicit, time, 1., color);
        assert_eq!(a.indices, b.indices);
        assert_eq!(a.vertices.len(), b.vertices.len());
        assert!(a.vertices.iter().any(|v| v.color == color));
        for (a, b) in a.vertices.iter().zip(&b.vertices) {
            assert_eq!(a.pos, b.pos);
            // Opacity and feather coverage can round in opposite orders.
            assert!(a.color.a().abs_diff(b.color.a()) <= 1);
        }
    }
}

#[test]
fn transparent_motion_keeps_its_phase_without_scheduling_invisible_frames() {
    let ctx = Context::default();
    let bar = |color| {
        ProgressIndicator::indeterminate()
            .width(200.)
            .squircle_enabled(false)
            .background_color(Color32::BLUE)
            .foreground_color(color)
    };
    let requested = || {
        ctx.repaint_causes()
            .iter()
            .any(|c| c.file.ends_with("progress.rs"))
    };
    frame(&ctx, 0., || bar(Color32::TRANSPARENT));
    let (_, hidden) = frame(&ctx, 0.2, || bar(Color32::TRANSPARENT));
    assert!(!requested());
    let fills = hidden
        .iter()
        .filter_map(|entry| match &entry.shape {
            Shape::Path(path) => Some(path.fill),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(fills, [Color32::BLUE]);
    let (_, visible) = frame(&ctx, 0.625, || bar(Color32::RED));
    assert!(visible.iter().any(|entry| matches!(&entry.shape,
        Shape::Path(path) if path.fill == Color32::RED && Rect::from_points(&path.points).left() == 100.)));
    frame(&ctx, 0.65, || bar(Color32::RED));
    assert!(requested());
    // A centered dot has zero orbit and no animated pixels.
    for time in [0.7, 0.8] {
        frame(&ctx, time, || InfiniteProgressIndicator::new().size(10.));
    }
    assert!(!requested());
    // A stroke filling the entire diameter is also a stationary disc.
    for time in [0.9, 1.] {
        frame(&ctx, time, || {
            ProgressIndicator::indeterminate()
                .circular()
                .stroke_width(30.)
        });
    }
    assert!(!requested());
}

#[test]
fn wrapped_smooth_segments_share_one_clipped_mesh_per_end_for_three_passes() {
    let ctx = Context::default();
    let fg = Color32::from_white_alpha(92);
    let bar = || {
        ProgressIndicator::indeterminate()
            .width(200.)
            .foreground_color(fg)
    };
    for (time, count) in [(0., 1), (1., 2)] {
        let (_, shapes) = frame(&ctx, time, bar);
        let mut segments = 0;
        for entry in shapes {
            let Shape::Vec(parts) = entry.shape else {
                continue;
            };
            let [Shape::Mesh(a), Shape::Mesh(b), Shape::Mesh(c)] = &parts[..] else {
                panic!("expected three draws of the clipped segment");
            };
            assert!(std::sync::Arc::ptr_eq(a, b) && std::sync::Arc::ptr_eq(a, c));
            assert!(a.is_valid() && a.vertices.iter().any(|v| v.color == fg));
            segments += 1;
        }
        assert_eq!(segments, count);
    }
    // The midpoint is clear of the cap clip and keeps its three normal paths.
    let (_, shapes) = frame(&ctx, 1.875, bar);
    assert_eq!(
        shapes
            .iter()
            .filter(|e| matches!(&e.shape, Shape::Path(p) if p.fill == fg))
            .count(),
        3
    );
}

#[test]
fn linear_clock_resets_and_both_wrapped_segments_keep_three_passes() {
    let ctx = Context::default();
    let fg = Color32::from_white_alpha(92);
    let bar = || {
        ProgressIndicator::indeterminate()
            .width(200.)
            .height(9.)
            .foreground_color(fg)
            .squircle_enabled(false)
    };
    let spans = |shapes: Vec<ClippedShape>| {
        shapes
            .into_iter()
            .filter_map(|s| match s.shape {
                Shape::Path(p) if p.fill == fg => {
                    let r = Rect::from_points(&p.points);
                    Some((r.left().round() as i32, r.right().round() as i32))
                }
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let (r, initial) = frame(&ctx, 1., bar);
    assert_eq!(r.size(), vec2(200., 9.));
    assert_eq!(spans(initial), vec![(0, 90); 3]);
    assert_eq!(
        spans(frame(&ctx, 2., bar).1),
        [
            (160, 200),
            (160, 200),
            (160, 200),
            (0, 50),
            (0, 50),
            (0, 50)
        ]
    );
    frame(&ctx, 2.1, || ProgressIndicator::new(1.));
    assert_eq!(spans(frame(&ctx, 2.3, bar).1), vec![(0, 90); 3]);
    let _ = ctx.run(Default::default(), |_| {});
    assert_eq!(spans(frame(&ctx, 3., bar).1), vec![(0, 90); 3]);
}

#[test]
fn linear_track_uses_the_scheme_container_and_clips_near_the_caps() {
    let ctx = Context::default();
    let mut theme = Colors::fixed(false);
    theme.secondary_container = Color32::RED;
    theme.secondary_variant = Color32::BLUE;
    theme.apply(&ctx);
    let (_, shape) = frame(&ctx, 0., || {
        ProgressIndicator::new(1.)
            .width(200.)
            .foreground_color(Color32::GREEN)
    });
    let paths = shape
        .iter()
        .filter_map(|s| match &s.shape {
            Shape::Path(p) => Some(p),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(
        [paths[0].fill, paths[1].fill],
        [Color32::RED, Color32::GREEN]
    );
    assert_eq!(paths[0].points, paths[1].points);
    let (_, shape) = frame(&ctx, 0.1, || ProgressIndicator::new(0.).width(200.));
    let mesh = shape
        .iter()
        .find_map(|s| match &s.shape {
            Shape::Vec(parts) => parts.iter().find_map(|p| match p {
                Shape::Mesh(m) => Some(m),
                _ => None,
            }),
            _ => None,
        })
        .unwrap();
    assert!(mesh.is_valid() && !mesh.vertices.is_empty());
    let track = &paths[0].points;
    for v in &mesh.vertices {
        for (&a, &b) in track.iter().zip(track.iter().cycle().skip(1)) {
            assert!((v.pos - a).dot((b - a).rot90()) < 0.001);
        }
    }
}
