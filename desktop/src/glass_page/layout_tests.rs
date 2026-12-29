// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use egui::{
    CentralPanel, Context, Event, FullOutput, MouseWheelUnit, Pos2, RawInput, Shape,
    epaint::Primitive,
};

fn frame(
    ctx: &Context,
    size: Vec2,
    time: f64,
    events: Vec<Event>,
    mut draw: impl FnMut(&mut Ui),
) -> FullOutput {
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
        time: Some(time),
        events,
        ..Default::default()
    };
    ctx.run(input, |ctx| {
        CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            draw(ui);
        });
    })
}

fn label(out: &FullOutput, text: &str) -> Option<Pos2> {
    out.shapes.iter().find_map(|item| match &item.shape {
        Shape::Text(t) if t.galley.text() == text => Some(t.visual_bounding_rect().center()),
        _ => None,
    })
}

#[test]
fn title_uses_the_full_window_ratio_and_obeys_the_collapsed_rail() {
    let ctx = Context::default();
    ctx.style_mut(|style| style.animation_time = 0.);
    let draw = |height, width, obstruction| {
        let mut page = GlassPage {
            title_obstruction: obstruction,
            ..Default::default()
        };
        let mut measured = 0.;
        let out = frame(&ctx, vec2(660., height), 0., vec![], |ui| {
            ui.set_width(width);
            let layout = HeaderLayout::measure(ui, 0);
            let screen = ui.max_rect();
            let (_, bar) = page.top_bar(ui, screen, layout, 0.);
            assert!((bar.height() - layout.height(0.)).abs() < 0.1);
            measured = bar.height();
        });
        (measured, label(&out, TITLE).is_some())
    };
    let expanded = draw(900., 660., None);
    assert_eq!(expanded, draw(792., 660., None));
    let compact = draw(720., 660., None);
    assert!(expanded.0 > compact.0 && expanded.1 && compact.1);
    assert_eq!(draw(720., 420., None), compact);
    assert_eq!(draw(720., 660., Some(0.)), (compact.0, false));
    assert_eq!(draw(720., 660., None), compact);
}

#[test]
fn pinned_controls_only_float_after_title_travel_and_partial_wheels_settle() {
    let ctx = Context::default();
    ctx.style_mut(|style| style.animation_time = 0.);
    let size = vec2(420., 840.);
    let mut page = GlassPage {
        placement: 0,
        ..Default::default()
    };
    let mut draw = |time, wheel: f32| {
        let mut events = vec![Event::PointerMoved((size * 0.5).to_pos2())];
        if wheel != 0. {
            // Precise input bypasses the separate line-wheel interpolator.
            let ticks = (wheel.abs() / 6.).ceil() as usize;
            events.extend(std::iter::repeat_n(
                Event::MouseWheel {
                    unit: MouseWheelUnit::Point,
                    delta: vec2(0., -wheel / ticks as f32),
                    modifiers: Default::default(),
                },
                ticks,
            ));
        }
        let mut travel = 0.;
        let out = frame(&ctx, size, time, events, |ui| {
            travel = HeaderLayout::measure(ui, page.count + 1).travel;
            page.show(ui, &mut Effects::default());
        });
        let y = label(&out, "Popup").unwrap().y;
        let floating = ctx
            .tessellate(out.shapes, out.pixels_per_point)
            .iter()
            .any(|shape| {
                matches!(&shape.primitive, Primitive::Mesh(mesh)
                if mesh.texture_id == GLASS && mesh.calc_bounds().bottom() < size.y / 2.)
            });
        (y, travel, floating)
    };
    let (start, travel, floating) = draw(0., 0.);
    assert!(!floating && travel > 0.);
    draw(0.1, travel * 0.25);
    let (partial, _, floating) = draw(0.25, 0.);
    assert!(!floating && (start - partial - travel * 0.25).abs() <= 1.);
    assert_eq!(draw(0.29, 0.).0, start);
    draw(0.4, travel * 0.75);
    let (collapsed, _, floating) = draw(0.59, 0.);
    assert!(!floating && (start - collapsed - travel).abs() <= 1.);
    draw(0.6, 6.);
    let (scrolled, _, floating) = draw(0.61, 0.);
    assert!(floating && scrolled < collapsed);
}

#[test]
fn squircle_switch_replaces_the_extension_without_losing_the_setting() {
    let ctx = Context::default();
    ctx.style_mut(|style| style.animation_time = 0.);
    let mut page = GlassPage {
        search_button: false,
        radius: 12.,
        extension: 1.75,
        ..Default::default()
    };
    let draw = |page: &mut GlassPage, expected| {
        let out = frame(&ctx, vec2(420., 840.), 0., vec![], |ui| {
            let screen = ui.max_rect();
            page.material_sliders(ui);
            page.bottom_bar(ui, screen);
        });
        let setting = label(&out, "Navigation Bar Corner Extension").unwrap();
        assert!(out.shapes.iter().any(|s| matches!(&s.shape, Shape::Text(t)
            if t.galley.text() == expected && (t.visual_bounding_rect().center().y - setting.y).abs() < 4.)));
        out.shapes
            .into_iter()
            .find_map(|s| match s.shape {
                Shape::Mesh(mesh) if mesh.texture_id == GLASS => Some(mesh),
                _ => None,
            })
            .unwrap()
    };
    let custom = draw(&mut page, "1.75");
    page.squircle = false;
    let circular = draw(&mut page, "1.0");
    assert_ne!(custom, circular);
    page.squircle = true;
    assert_eq!(draw(&mut page, "1.75"), custom);
    page.extension = 1.;
    assert_eq!(draw(&mut page, "1.0"), circular);
}
