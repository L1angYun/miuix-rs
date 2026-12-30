// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Public contracts from Symbol.kt and VariableSymbolTest.kt (Apache-2.0).

use miuix::{
    Symbol,
    egui::{Align, CentralPanel, Color32, Context, Frame, Layout, Sense, Shape, pos2, vec2},
    symbols::{SymbolError, SymbolMetrics, SymbolWeights, VariableSymbol, vector::PathNode::*},
};
use std::cell::Cell;

// One quadratic contour. (0,0) and (100,0) are controls, (50,100) is on-curve.
// Only the first control's x varies, by +20 at min and -40 at max.
const ARC: &str = "L+=~!!:.*!H4Q%i#!!!!Gx'!!!!!!";

fn metrics() -> SymbolMetrics {
    SymbolMetrics {
        advance_width: 120,
        advance_width_delta_min: -20,
        advance_width_delta_max: 40,
        ascent: 100,
        descent: 0,
        min_weight: -21.,
        default_weight: 0.,
        max_weight: 65.,
    }
}

#[test]
fn catalog_vectors_use_the_current_advance_and_native_fill() {
    let next = Symbol::Next.to_image_vector(SymbolWeights::REGULAR);
    assert_eq!(next.name, "Next@330");
    assert_eq!(next.viewport, vec2(475., 1330.));
    assert_eq!(next.default_size, vec2(24. * (475. / 1330.), 24.));
    assert_eq!(next.fill, Color32::BLACK);
    assert_eq!(
        Symbol::FavoritesFill
            .to_image_vector(SymbolWeights::REGULAR)
            .fill,
        Color32::from_rgb(250, 56, 46)
    );
    let wide = Symbol::SpeedPlayback0Point5x;
    for (weight, width) in [(0., 1900.), (515., 1945.), (800., 1990.)] {
        let image = wide.to_image_vector(weight).with_default_size(48.);
        assert_eq!(image.viewport, vec2(width, 1330.));
        assert_eq!(image.default_size, vec2(48. * (width / 1330.), 48.));
        assert_eq!(image.weight, weight.clamp(150., 700.));
    }
}

#[test]
fn signed_axis_moves_the_implied_midpoint_without_rounding_the_weight() {
    let mut arc = VariableSymbol::from_encoded_with_metrics("Arc", ARC, metrics()).unwrap();
    arc.default_color = Some(Color32::BLUE);
    assert_eq!(arc.width_ratio(), 1.2);
    for (weight, name, x, width) in [
        (-10.5, "Arc@-10", 10., 110.),
        (0., "Arc@0", 0., 120.),
        (32.5, "Arc@32", -20., 140.),
    ] {
        let image = arc.to_image_vector(weight);
        assert_eq!(image.name, name);
        assert_eq!(image.weight, weight);
        assert_eq!(image.fill, Color32::BLUE);
        assert_eq!(image.viewport, vec2(width, 100.));
        assert_eq!(arc.advance_width_at(weight), width);
        assert_eq!(
            image.nodes,
            [
                MoveTo(pos2(50., 0.)),
                QuadTo(pos2(x, 100.), pos2((x + 100.) / 2., 100.)),
                QuadTo(pos2(100., 100.), pos2(50., 0.)),
                Close,
            ]
        );
    }
    assert_eq!(arc.to_image_vector(-90.), arc.to_image_vector(-21.));
    assert_eq!(arc.to_image_vector(120.), arc.to_image_vector(65.));
}

#[test]
fn axis_intervals_must_be_finite_but_can_collapse_to_a_single_master() {
    let make = |min_weight, default_weight, max_weight| {
        VariableSymbol::from_encoded_with_metrics(
            "Arc",
            ARC,
            SymbolMetrics {
                min_weight,
                default_weight,
                max_weight,
                ..metrics()
            },
        )
    };
    let fixed = make(3e9, 3e9, 3e9).unwrap().to_image_vector(0.);
    assert_eq!(fixed.name, "Arc@2147483647"); // Kotlin Float.toInt()
    assert_eq!(fixed.weight, 3e9);
    assert_eq!(fixed.viewport, vec2(120., 100.));
    assert_eq!(
        make(-f32::MAX, f32::MAX, f32::MAX),
        Err(SymbolError::InvalidMetrics)
    );
    assert_eq!(
        make(-f32::MAX, -f32::MAX, f32::MAX),
        Err(SymbolError::InvalidMetrics)
    );
}

#[test]
fn standalone_symbols_sample_weight_before_tint_and_do_not_mirror_in_rtl() {
    let arc = VariableSymbol::from_encoded_with_metrics("Arc", ARC, metrics()).unwrap();
    for layout in [
        Layout::left_to_right(Align::Min),
        Layout::right_to_left(Align::Min),
    ] {
        let output = Context::default().run(Default::default(), |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                ui.with_layout(layout, |ui| {
                    let next = ui.add(Symbol::Next.widget().content_description("下一项"));
                    let sampled = Cell::new(false);
                    let decorative = ui.add(
                        arc.widget()
                            .weight_with(|| {
                                sampled.set(true);
                                32.5
                            })
                            .tint_with(|| {
                                assert!(sampled.get());
                                Color32::GREEN
                            }),
                    );
                    for response in [next, decorative] {
                        assert_eq!(response.rect.size(), vec2(24., 24.));
                        assert_eq!(response.sense, Sense::hover());
                    }
                });
            });
        });
        let mut meshes = output.shapes.iter().filter_map(|s| match &s.shape {
            Shape::Mesh(mesh) => Some(mesh),
            _ => None,
        });
        for color in [Color32::BLACK, Color32::GREEN] {
            let mesh = meshes.next().unwrap();
            assert_eq!(mesh.vertices[0].color, color);
            let left = mesh.calc_bounds().left();
            assert!(
                mesh.vertices
                    .iter()
                    .any(|v| v.pos.x == left && v.uv.x == 0.)
            );
        }
    }
}
