// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use egui::{CentralPanel, Context, Frame, RawInput, Shape};
use std::sync::Arc;

#[test]
fn expansion_ordinals_and_remembered_keys_match_the_compose_saver() {
    use NavigationRailValue::{Collapsed, Expanded};
    let ctx = Context::default();
    for ordinal in [i32::MIN, -1, 0, 1, 2, i32::MAX] {
        let state = NavigationRailState::restore(ordinal);
        assert_eq!(state.is_expanded(), ordinal == 1);
        assert_eq!(state.save(), i32::from(ordinal == 1));
    }
    NavigationRailState::remember(&ctx, "first", Expanded, |state| {
        assert_eq!(state.current_value(), Expanded);
        state.collapse();
        assert_eq!(state.current_value(), Collapsed);
    });
    NavigationRailState::remember(&ctx, "first", Expanded, |state| {
        assert_eq!(state.current_value(), Collapsed);
        state.toggle();
    });
    NavigationRailState::remember(&ctx, "other", Collapsed, |state| {
        assert_eq!(state, &NavigationRailState::default());
        state.expand();
        assert_eq!(state.save(), 1);
    });
    NavigationRailState::remember(&ctx, "first", Collapsed, |state| {
        assert!(state.is_expanded());
    });
}

#[test]
fn a_remounted_rail_starts_at_the_bound_value_but_a_live_rail_animates() {
    let ctx = Context::default();
    let draw = |visible: bool, expanded: bool| {
        let mut state = NavigationRailState::restore(i32::from(expanded));
        let mut width = None;
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(900., 480.))),
                ..Default::default()
            },
            |ctx| {
                if visible {
                    let mut selected = 0;
                    let rail = NavigationRail::new(&mut selected, &["Home"])
                        .state(&mut state)
                        .show_divider(false)
                        .show_side_panel(ctx, "reused");
                    width = Some(rail.rect.width());
                }
            },
        );
        width
    };
    assert_eq!(draw(true, false), Some(80.));
    assert_eq!(draw(false, false), None);
    assert_eq!(draw(true, true), Some(240.));
    let during = draw(true, false).unwrap();
    assert!(during > 80. && during < 240.);
    assert_eq!(draw(false, false), None);
    assert_eq!(draw(true, false), Some(80.));
}

#[test]
fn moving_labels_reuse_the_expanded_run_and_scale_only_their_own_masks() {
    use crate::typography::{FontWeight, set_platform_metrics};
    let ctx = Context::default();
    let mut fonts = egui::FontDefinitions::default();
    let stack = fonts.families[&egui::FontFamily::Proportional].clone();
    for weight in [FontWeight::Normal, FontWeight::Medium] {
        fonts.families.insert(weight.family(), stack.clone());
    }
    ctx.set_fonts(fonts);
    set_platform_metrics(&ctx, true);
    let scales = [0.8125, 0.9375];
    let output = ctx.run(RawInput::default(), |ctx| {
        CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
            let style = TextStyle::new(16.).medium();
            let mut run = None;
            let clip = Rect::from_min_size(pos2(10., 20.), vec2(200., 80.));
            for (scale, width) in scales.into_iter().zip([83., 126.]) {
                let (caption, label_size, layer) = moving_label(ui, "Item", style, width, scale);
                assert!(!caption.galley.elided);
                let g = run.get_or_insert_with(|| caption.galley.clone());
                assert!(Arc::ptr_eq(g, &caption.galley));
                let row = RailRow {
                    caption,
                    label_size,
                    label_start_px: 0.,
                    layer: Some(layer),
                    height: 56.,
                };
                row.paint_label(
                    &ui.painter_at(clip),
                    pos2(60., 48.),
                    Some(20.),
                    Color32::BLACK,
                );
            }
            let (caption, size, _) = moving_label(
                ui,
                "A long destination that must be elided",
                style,
                37.,
                scales[0],
            );
            assert!(caption.galley.elided);
            assert!(size.x <= 37.);
        });
    });
    let masks: Vec<_> = output
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            Shape::Mesh(mesh) => Some((mesh.texture_id, mesh.calc_bounds().size(), s.clip_rect)),
            _ => None,
        })
        .collect();
    assert_eq!(masks.len(), 2);
    assert_eq!(masks[0].0, masks[1].0);
    assert!((masks[0].1 / scales[0] - masks[1].1 / scales[1]).length() < 0.001);
    assert!((masks[0].2.min - masks[1].2.min).length() < 0.001);
    assert!((masks[0].2.max - masks[1].2.max).length() < 0.001);
}
