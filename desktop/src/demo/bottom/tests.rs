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
                bar = self
                    .nav
                    .measure(ui, &self.s, self.page, self.wide, self.safe);
                bar.show(ui, &mut self.page, &self.s, crate::gpu::NAV_GLASS);
            });
        });
        bar
    }
    fn press(&mut self, down: bool) {
        let pos = pos2(210., 794.);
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
fn measured_height_includes_actual_safe_gap_and_wrapped_labels() {
    for density in [1., 1.25, 1.75, 2.] {
        for (floating, glass) in STYLES {
            let mut scene = Scene::new(floating, glass);
            scene.density = density;
            let base = scene.at(0.);
            scene.safe = 50. / density;
            let inset = scene.at(1.);
            assert!(inset.height >= base.height);
            if floating {
                assert!((inset.height - base.height - (scene.safe - 21.)).abs() < 0.02);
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
