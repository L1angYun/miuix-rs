// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use egui::pos2;

fn host() -> Rect {
    Rect::from_min_size(pos2(100., 200.), vec2(400., 800.))
}

fn frame(source: Rect, visible: Rect, progress: f32) -> NavExpandFrame {
    NavExpandFrame::resolve(host(), source, visible, progress, 16., 0.).unwrap()
}

// NavigationExpansionSection.kt uses alternating 0.5 and 0.25 radii.
fn star() -> Vec<Pos2> {
    (0..10)
        .map(|i| {
            let angle = -TAU / 4. + i as f64 * TAU / 10.;
            let r = if i % 2 == 0 { 0.5 } else { 0.25 };
            pos2(0.5 + r * angle.cos() as f32, 0.5 + r * angle.sin() as f32)
        })
        .collect()
}

/// Include the boundary when asserting coverage of a sharp tip.
fn contains(points: &[Pos2], p: Pos2) -> bool {
    let mut inside = false;
    for (a, b) in points
        .iter()
        .copied()
        .zip(points.iter().copied().cycle().skip(1))
    {
        let d = b - a;
        if d.length_sq() > 0. {
            let t = ((p - a).dot(d) / d.length_sq()).clamp(0., 1.);
            if (a + d * t).distance(p) < 0.001 {
                return true;
            }
        }
        if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) * d.x / d.y {
            inside = !inside;
        }
    }
    inside
}

#[test]
fn physical_corners_and_circle_are_preserved_at_the_source_endpoint() {
    let rect = Rect::from_min_size(pos2(180., 640.), Vec2::splat(120.));
    let mixed = NavSourceShape::Corners([0., 16., 0., 24.]);
    for squircle in [false, true] {
        let contour = mixed.outline(rect, squircle);
        assert!(contour.contains(&rect.left_top()));
        assert!(!contour.contains(&rect.right_top()));
        assert!(contour.contains(&rect.right_bottom()));
        assert!(!contour.contains(&rect.left_bottom()));
        assert_eq!(
            mixed.morph(&frame(rect, rect, 0.005), squircle, 2.),
            contour
        );
        let circle = NavSourceShape::Circle.outline(rect, squircle);
        assert!(circle.len() > 32);
        assert!(
            circle
                .iter()
                .all(|p| (p.distance(rect.center()) - 60.).abs() < 0.001)
        );
        assert_eq!(
            NavSourceShape::Circle.morph(&frame(rect, rect, 1.), squircle, 1.),
            rectangle(host())
        );
    }
}

#[test]
fn analytic_support_encloses_the_drawn_squircle_even_for_a_capsule() {
    for size in [vec2(100., 100.), vec2(96., 26.), vec2(20., 200.)] {
        let rect = Rect::from_min_size(Pos2::ZERO, size);
        for r in [0., 8., 18., 50.] {
            let path = NavSourceShape::Corners([r; 4]).outline(rect, true);
            for &n in NORMALS.iter() {
                let exact = box_support(size, n) - corner_gap(size, n, r, true);
                let sampled = support(&path, n);
                assert!(exact + 0.0001 >= sampled, "{size:?}, r={r}, {n:?}");
                assert!(exact - sampled < 0.06);
            }
        }
    }
}

#[test]
fn notches_fill_outward_in_both_windings_until_the_convex_handoff() {
    let source = Rect::from_center_size(host().center(), Vec2::splat(112.));
    let mut vertices = star();
    for _ in 0..2 {
        let shape = NavSourceShape::Polygon(vertices.clone());
        let initial = shape.outline(source, true);
        assert_eq!(shape.morph(&frame(source, source, 0.), true, 1.), initial);
        let mut area = concave::area(&initial).abs();
        for progress in [0.02, 0.05, 0.09, 0.13, 0.17, 0.18, 0.25] {
            let f = frame(source, source, progress);
            let path = shape.morph(&f, true, 2.);
            assert!(path.iter().all(|&p| f.bounds.expand(0.001).contains(p)));
            assert!(
                initial.iter().all(|&p| contains(&path, p)),
                "lost a tip at {progress}"
            );
            let expanded = concave::area(&path).abs();
            assert!(expanded > area);
            area = expanded;
            if progress < 0.1 {
                assert!(path.len() >= 128);
                assert!(!concave::convex(&path));
            }
            if progress >= 0.18 {
                assert!(path.len() <= PLANES + 4);
                assert!(contains(
                    &path,
                    initial[0] + (initial[2] - initial[0]) * 0.5
                ));
            }
        }
        vertices.reverse();
    }
}

#[test]
fn partially_clipped_source_keeps_its_visible_square_corners() {
    let full = Rect::from_min_size(pos2(40., 295.), vec2(264., 120.));
    let visible = full.with_min_y(340.);
    let shape = NavSourceShape::Corners([24., 24., 0., 0.]);
    for progress in [0.02, 0.12, 0.24, 0.46, 0.5, 0.75] {
        let f = frame(full, visible, progress);
        let path = shape.morph(&f, true, 1.5);
        assert!(path.iter().all(|&p| f.bounds.expand(0.001).contains(p)));
        for p in rectangle(f.origin) {
            assert!(contains(&path, p), "uncovered {p:?} at {progress}");
        }
        assert!(!contains(&path, full.left_top()));
    }
}

#[test]
fn one_physical_pixel_of_clearance_limits_the_whole_corner_radius() {
    let source = Rect::from_min_size(host().min + Vec2::splat(1.), Vec2::splat(64.));
    let f = NavExpandFrame::resolve(host(), source, source, 1., 0., 28.).unwrap();
    let shape = NavSourceShape::Corners([0.; 4]);
    let inset = |density| {
        let contour = shape.morph(&f, false, density);
        assert!(contains(&contour, source.min));
        contour
            .iter()
            .map(|&p| (p - host().min).length())
            .fold(f32::INFINITY, f32::min)
    };
    let single = inset(1.);
    let double = inset(2.);
    assert!(single > 0. && double > single);
    assert!((single - inset(f32::NAN)).abs() < 0.001);
}

#[test]
fn unsupported_or_missing_geometry_falls_back_to_a_rounded_page() {
    let rect = Rect::from_min_size(pos2(150., 355.), vec2(200., 120.));
    let f = frame(rect, rect, 0.1);
    let invalid = NavSourceShape::Polygon(vec![Pos2::ZERO, pos2(f32::NAN, 0.), pos2(1., 1.)]);
    assert!(invalid.outline(rect, true).is_empty());
    assert_eq!(
        invalid.morph(&f, false, 1.),
        squircle_points_with_extension(f.bounds, f.moving_radius, 1.)
    );
    let missing = frame(Rect::NOTHING, Rect::NOTHING, 0.8);
    assert_eq!(
        NavSourceShape::Circle.morph(&missing, true, 1.),
        crate::geometry::squircle_points(missing.bounds, missing.corner_radius)
    );
}
