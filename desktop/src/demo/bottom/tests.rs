// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use egui::{
    CentralPanel, Context, Event, Frame, FullOutput, Modifiers, PointerButton, Pos2, RawInput,
};

struct Scene {
    ctx: Context,
    nav: State,
    s: Settings,
    page: usize,
    wide: bool,
    rtl: bool,
    width: f32,
    density: f32,
    safe: f32,
    events: Vec<Event>,
    shapes: FullOutput,
}
impl Scene {
    fn new(floating: bool, glass: bool) -> Self {
        let mut s = Settings::new(false);
        s.floating = floating;
        s.glass = glass;
        Self {
            ctx: Context::default(),
            nav: State::default(),
            s,
            page: 0,
            wide: false,
            rtl: false,
            width: 420.,
            density: 1.,
            safe: 0.,
            events: vec![],
            shapes: FullOutput::default(),
        }
    }
    fn at(&mut self, t: f64) -> Bottom {
        let mut input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(self.width, 840.))),
            time: Some(t),
            events: std::mem::take(&mut self.events),
            ..Default::default()
        };
        input
            .viewports
            .get_mut(&input.viewport_id)
            .unwrap()
            .native_pixels_per_point = Some(self.density);
        let mut bar = Bottom::default();
        self.shapes = self.ctx.run(input, |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                let mut rtl = self
                    .rtl
                    .then(|| ui.new_child(UiBuilder::new().layout(Layout::top_down(Align::Max))));
                let ui = rtl.as_mut().unwrap_or(ui);
                bar = self
                    .nav
                    .measure(ui, &self.s, self.page, self.wide, self.safe);
                bar.show(ui, &mut self.page, &self.s, crate::gpu::NAV_GLASS);
            });
        });
        bar
    }
    fn press(&mut self, down: bool) {
        self.press_at(pos2(210., 794.), down);
    }
    fn press_at(&mut self, pos: Pos2, down: bool) {
        self.events = vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                pressed: down,
                button: PointerButton::Primary,
                modifiers: Modifiers::NONE,
            },
        ];
    }
}
const STYLES: [(bool, bool); 3] = [(true, true), (true, false), (false, false)];

#[test]
fn rtl_bottom_bars_activate_the_mirrored_destination() {
    for floating in [false, true] {
        for rtl in [false, true] {
            let mut scene = Scene::new(floating, false);
            scene.rtl = rtl;
            scene.at(0.);
            // Second visible destination from the left in both layouts.
            let pos = pos2(150., 794.);
            scene.press_at(pos, true);
            scene.at(0.05);
            scene.press_at(pos, false);
            scene.at(0.1);
            assert_eq!(scene.page, if rtl { 3 } else { 1 });
        }
    }
}

#[test]
fn first_frame_and_long_idle_do_not_skip_halfway_states() {
    for (floating, glass) in STYLES {
        let mut scene = Scene::new(floating, glass);
        let home = scene.at(0.);
        assert_eq!(home.opacity, 1.);
        scene.s.nav = false;
        assert_eq!(scene.at(300.).height, home.height);
        let hiding = scene.at(300.05);
        assert!((hiding.opacity - 2. / std::f32::consts::E).abs() < 1e-5);
        assert!((hiding.height - home.height * hiding.opacity).abs() <= 0.501);
        assert_eq!(scene.at(301.).height, 0.);
        scene.s.nav = true;
        assert_eq!(scene.at(601.).height, 0.);
        let incoming = scene.at(601.05);
        assert!((incoming.opacity + hiding.opacity - 1.).abs() < 1e-5);
        assert_eq!(scene.at(602.).height, home.height);
    }
}

#[test]
fn changing_settings_after_measure_starts_on_the_next_frame_even_with_a_layout_retry() {
    for hide in [true, false] {
        for retry in [false, true] {
            let mut scene = Scene::new(true, true);
            scene.density = 1.75;
            scene.width = 720. / scene.density;
            miuix::typography::set_platform_metrics(&scene.ctx, true);
            let full = scene.at(0.).height;
            let release = 9;
            let mut passes = 0;
            let _ = scene.ctx.run(
                RawInput {
                    time: Some(release as f64 / 60.),
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        scene
                            .nav
                            .measure(ui, &scene.s, scene.page, false, scene.safe);
                        // Like Demo::shell, handle the settings row after reserving
                        // the bar. Some preference placements need another pass.
                        if passes == 0 {
                            if hide {
                                scene.s.nav = false;
                            } else {
                                scene.s.floating = false;
                            }
                            if retry {
                                ctx.request_discard("remeasure settings after switch release");
                            }
                        }
                        passes += 1;
                    });
                },
            );
            assert_eq!(passes, if retry { 2 } else { 1 });
            for frame in release + 1..=release + 9 {
                let bar = scene.at(frame as f64 / 60.);
                let ms = (frame - release - 1) * 1000 / 60;
                let t = 0.02 * ms as f32;
                let remaining = (1. + t) * (-t).exp();
                let (fraction, total, expected) = if hide {
                    (bar.opacity, full, remaining)
                } else {
                    (bar.dock_opacity, bar.dock_height, 1. - remaining)
                };
                assert!(
                    (fraction - expected).abs() < 1e-6,
                    "{hide} {retry} {frame}: {bar:?}"
                );
                let height = if ms == 0 {
                    total * expected
                } else {
                    (total * expected).round_to_pixels(scene.density).min(total)
                };
                assert_eq!(bar.height, height);
            }
        }
    }
}

#[test]
fn reversing_keeps_velocity_and_ignores_duplicate_passes() {
    let mut scene = Scene::new(true, true);
    scene.at(0.);
    scene.s.nav = false;
    scene.at(1.);
    let a = scene.at(1.05);
    scene.s.nav = true;
    let b = scene.at(1.05);
    assert_eq!(a.opacity, b.opacity);
    assert_eq!(b.opacity, scene.at(1.05).opacity);
    assert!(scene.at(1.06).opacity < b.opacity);
    assert!(scene.at(1.25).opacity > b.opacity);
    assert_eq!(scene.at(2.).opacity, 1.);
}

#[test]
fn dock_uses_its_own_top_reveal_without_stretching_the_floating_bar() {
    let mut scene = Scene::new(false, false);
    let base = scene.at(0.);
    scene.s.floating = true;
    scene.at(1.);
    let mixed = scene.at(1.05);
    assert!(mixed.dock_reveal > 0. && mixed.dock_reveal < base.height);
    assert_eq!(mixed.height, mixed.float_height);
    assert_eq!(mixed.opacity, 1.);
    assert_eq!(mixed.dock_height, base.height);
    let jobs = scene.ctx.tessellate(
        std::mem::take(&mut scene.shapes.shapes),
        scene.shapes.pixels_per_point,
    );
    let dock_clip = jobs
        .iter()
        .find_map(|s| match &s.primitive {
            egui::epaint::Primitive::Mesh(m)
                if m.texture_id == crate::gpu::NAV_DOCKED && m.calc_bounds().width() > 400. =>
            {
                Some(s.clip_rect)
            }
            _ => None,
        })
        .expect("docked background");
    assert_eq!(dock_clip.top(), 840. - mixed.parent_height);
    assert_eq!(dock_clip.height(), mixed.dock_reveal);
    assert_eq!(scene.at(2.).dock_reveal, 0.);
    scene.s.floating = false;
    scene.at(3.);
    let entering = scene.at(3.05);
    assert_eq!(entering.height, entering.dock_reveal);
    assert_eq!(scene.at(4.).height, base.height);
}

#[test]
fn reduced_motion_resize_and_secondary_pages_reset_both_transitions() {
    let mut scene = Scene::new(true, false);
    let full = scene.at(0.).height;
    scene.s.nav = false;
    scene.at(1.);
    assert!(scene.at(1.025).height < full);
    scene.ctx.style_mut(|s| s.animation_time = 0.);
    assert_eq!(scene.at(1.025).height, 0.);
    scene.s.nav = true;
    assert_eq!(scene.at(1.025).height, full);
    scene.ctx.style_mut(|s| s.animation_time = 0.2);
    scene.s.floating = false;
    scene.at(2.);
    scene.wide = true;
    assert_eq!(scene.at(2.01).height, 0.);
    scene.wide = false;
    assert_eq!(scene.at(2.02).dock_opacity, 1.);
    scene.s.sub = 2;
    assert_eq!(scene.at(2.03).height, 0.);
}

#[test]
fn floating_press_survives_the_exit_of_the_dock_behind_it() {
    for glass in [false, true] {
        let mut scene = Scene::new(false, glass);
        scene.at(0.);
        scene.s.floating = true;
        scene.at(1.);
        scene.at(1.15);
        scene.press(true);
        let down = scene.at(1.2);
        assert!(down.dock_reveal > 0.);
        assert_eq!(scene.page, 0);
        scene.press(false);
        let up = scene.at(1.4);
        assert_eq!(up.dock_reveal, 0.);
        assert_eq!(up.float_height, down.float_height);
        assert_eq!(scene.page, 2, "glass={glass}");
    }
}

#[test]
fn visibility_changes_preserve_the_docks_selected_label_tween() {
    let home_alpha = |scene: &Scene| {
        scene
            .shapes
            .shapes
            .iter()
            .find_map(|entry| match &entry.shape {
                Shape::Text(t) if t.galley.text() == LABELS[0] => {
                    Some(t.override_text_color.unwrap_or(t.fallback_color).a())
                }
                _ => None,
            })
    };
    for switch_to_floating in [false, true] {
        let mut scene = Scene::new(false, false);
        scene.s.nav_mode = 2;
        scene.at(0.);
        scene.page = 1;
        scene.at(1.);
        let outgoing = home_alpha(&scene).expect("outgoing Home caption on selection");
        // The 300 ms label tween starts at the next frame-clock sample.
        scene.at(1.01);
        assert_eq!(home_alpha(&scene), Some(outgoing));
        scene.at(1.1);
        let before = home_alpha(&scene).expect("outgoing Home caption");
        assert!((1..255).contains(&before));
        // Sample at one instant to isolate identity changes from elapsed time.
        scene.s.floating = switch_to_floating;
        scene.s.nav = switch_to_floating;
        scene.at(1.1);
        assert_eq!(home_alpha(&scene), Some(before));
        scene.s.floating = false;
        scene.s.nav = true;
        scene.at(1.1);
        assert_eq!(home_alpha(&scene), Some(before));
        scene.at(1.2);
        assert!(home_alpha(&scene).is_some_and(|a| a < before));
        scene.at(1.31);
        assert_eq!(home_alpha(&scene), None);
    }
}

#[test]
fn release_after_hide_or_material_change_cannot_select_a_new_tab() {
    for (floating, glass) in STYLES {
        for change_style in [true, false] {
            let mut scene = Scene::new(floating, glass);
            scene.at(0.);
            scene.press(true);
            scene.at(0.05);
            if change_style {
                scene.s.floating = !floating;
            } else {
                scene.s.nav = false;
            }
            scene.at(0.06);
            scene.s.nav = true;
            scene.at(0.07);
            scene.press(false);
            scene.at(0.085);
            assert_eq!(scene.page, 0);
            scene.at(2.);
            scene.press(true);
            scene.at(2.02);
            scene.press(false);
            scene.at(2.04);
            assert_eq!(scene.page, 2);
        }
    }
}

#[test]
fn original_bar_and_cached_shadow_follow_the_theme_corner_switch() {
    for blur in [false, true] {
        let mut scene = Scene::new(true, false);
        scene.s.blur = blur;
        scene.s.badges = true;
        let mut draw = |smooth| {
            scene.s.squircle = smooth;
            let bar = scene.at(0.);
            let height = bar.float_height - bar.gap;
            let shapes = &scene.shapes.shapes;
            let face = shapes
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::Path(p) if !blur && Rect::from_points(&p.points).height() == height => {
                        Some(p.points.clone())
                    }
                    Shape::Vec(parts) if blur => match parts.first() {
                        Some(Shape::Mesh(m)) if m.texture_id == crate::gpu::NAV_FLOATING => {
                            Some(m.vertices.iter().map(|v| v.pos).collect())
                        }
                        _ => None,
                    },
                    _ => None,
                })
                .expect("floating bar face");
            let shadow = shapes
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::Mesh(m) if m.calc_bounds().height() > height => Some(m.clone()),
                    _ => None,
                })
                .expect("floating bar shadow");
            (bar.height, face, shadow)
        };
        let smooth = draw(true);
        let round = draw(false);
        assert_eq!(smooth.0, round.0);
        assert_ne!(smooth.1, round.1);
        assert_ne!(smooth.2.vertices, round.2.vertices);
        assert_eq!(draw(true).1, smooth.1);
    }
}

#[test]
fn desktop_glass_gap_survives_ime_redraw_and_return_from_a_wide_window() {
    use miuix::typography::{FontWeight, set_platform_metrics};
    let mut scene = Scene::new(true, true);
    let mut fonts = egui::FontDefinitions::default();
    let stack = fonts.families[&egui::FontFamily::Proportional].clone();
    fonts.families.insert(FontWeight::Normal.family(), stack);
    scene.ctx.set_fonts(fonts);
    set_platform_metrics(&scene.ctx, true);
    scene.density = 1.5;
    let base = scene.at(0.);
    assert!((base.gap * scene.density - 32.).abs() < 0.001);
    for (time, ime) in [
        (0.1, egui::ImeEvent::Enabled),
        (0.2, egui::ImeEvent::Disabled),
    ] {
        scene.events = vec![Event::Ime(ime)];
        assert_eq!(scene.at(time).height, base.height);
    }
    scene.width = 960.;
    scene.wide = true;
    assert_eq!(scene.at(0.3).height, 0.);
    scene.width = 420.;
    scene.wide = false;
    let restored = scene.at(0.4);
    assert_eq!(restored.opacity, 1.);
    assert_eq!(restored.height, base.height);
    assert_eq!(scene.at(300.).gap, base.gap);
}

#[test]
fn measured_height_includes_actual_safe_gap_and_wrapped_labels() {
    for density in [1., 1.25, 1.5, 1.75, 2.] {
        for (floating, glass) in STYLES {
            let mut scene = Scene::new(floating, glass);
            scene.density = density;
            let base = scene.at(0.);
            scene.safe = 50. / density;
            let inset = scene.at(1.);
            assert!(inset.height >= base.height);
            if floating {
                let minimum = if glass {
                    21.
                } else {
                    let gap_px = (21. * density).round();
                    let row_px = (52. * density).round();
                    assert!((base.height * density - (row_px + gap_px)).abs() < 0.001);
                    gap_px / density
                };
                assert_eq!(base.gap, minimum);
                assert!((inset.gap * density - 50.).abs() < 0.001);
                assert!((inset.height - base.height - (scene.safe - minimum)).abs() < 0.02);
            }
            scene.width = 212.;
            let narrow = scene.at(2.);
            assert!(narrow.height >= inset.height);
            if !floating || glass {
                assert!(narrow.height > inset.height);
            }
        }
    }
}
