// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use egui::{
    CentralPanel, Context, Event, Frame, Key, Modifiers, PointerButton, Pos2, RawInput, TextureId,
    epaint::Primitive, pos2, vec2,
};

mod tab_rows;

fn frame(ctx: &Context, events: Vec<Event>, mut add: impl FnMut(&mut Ui)) -> egui::FullOutput {
    ctx.run(
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(360., 360.))),
            events,
            ..Default::default()
        },
        |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                ui.style_mut().animation_time = 0.;
                add(ui);
            });
        },
    )
}

fn button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

#[test]
fn drag_previews_until_release_and_escape_cancels() {
    for segmented in [false, true] {
        let ctx = Context::default();
        let mut selected = 0;
        let mut run = |events| {
            let mut changed = false;
            frame(&ctx, events, |ui| {
                let r = ui.add(
                    GlassTabRow::new(&mut selected, &["A", "B", "C"])
                        .segmented(segmented)
                        .drag_to_select(!segmented),
                );
                changed |= r.changed();
            });
            (selected, changed)
        };
        let first = pos2(56., 20.);
        let last = pos2(304., 20.);
        run(vec![]);
        run(vec![Event::PointerMoved(first), button(first, true)]);
        assert_eq!(run(vec![Event::PointerMoved(last)]), (0, false));
        assert_eq!(run(vec![button(last, false)]), (2, true));
        run(vec![Event::PointerMoved(first), button(first, true)]);
        run(vec![Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }]);
        assert_eq!(run(vec![button(first, false)]), (2, false));
        run(vec![button(first, true)]);
        assert_eq!(run(vec![button(first, false)]), (0, true));
    }
}

#[test]
fn fallback_handles_empty_and_overflowing_tabs() {
    let ctx = Context::default();
    let mut selected = 4;
    let output = frame(&ctx, vec![], |ui| {
        let mut invalid = 4;
        ui.add(GlassTabRow::new(&mut invalid, &[]));
        assert_eq!(invalid, 4);
        let labels = ["Open", "Shared", "Recently edited", "Collections"];
        let r = ui.add(GlassTabRow::new(&mut selected, &labels).neutral(true));
        assert_eq!(r.rect.height(), 35.);
        assert!(!r.changed());
        assert_eq!(selected, 4);
        let r = ui.add(
            GlassTabRow::new(&mut selected, &labels)
                .scrollable(true)
                .width(180.),
        );
        assert_eq!(r.rect.size(), vec2(180., 40.));
        assert!(!r.changed());
        ui.add_enabled(false, GlassTabRow::new(&mut selected, &["A", "B"]));
        assert_eq!(selected, 4);
    });
    let jobs = ctx.tessellate(output.shapes, output.pixels_per_point);
    assert!(!jobs.iter().any(|job| matches!(&job.primitive,
        Primitive::Mesh(m) if matches!(m.texture_id, TextureId::User(_)))));
}

#[test]
fn glass_uses_screen_uvs_for_tabs_and_field() {
    let ctx = Context::default();
    let mut selection = 0;
    let mut name = String::new();
    let texture = TextureId::User(77);
    let output = frame(&ctx, vec![], |ui| {
        ui.add(GlassTabRow::new(&mut selection, &["A", "B"]).backdrop_texture(texture));
        ui.add(
            GlassTextField::new(&mut name)
                .hint("Name")
                .backdrop_texture(texture),
        );
    });
    let jobs = ctx.tessellate(output.shapes, output.pixels_per_point);
    let mut first = false;
    let mut second = false;
    let mut field = false;
    for job in &jobs {
        if let Primitive::Mesh(m) = &job.primitive
            && m.texture_id == texture
        {
            for v in &m.vertices {
                assert!(v.pos.distance(v.uv * 360.) < 0.001);
                first |= v.pos.y < 40. && v.pos.x < 170.;
                second |= v.pos.y < 40. && v.pos.x > 190.;
                field |= v.pos.y > 60.;
            }
        }
    }
    assert!(first && second && field);
}

#[test]
fn text_edits_keep_focus_and_read_only_rejects_input() {
    let ctx = Context::default();
    let mut value = String::new();
    let mut run = |events, read_only, focus: bool| {
        let mut changed = false;
        frame(&ctx, events, |ui| {
            let response = ui.add(
                GlassTextField::new(&mut value)
                    .label("Name")
                    .read_only(read_only)
                    .char_limit(4)
                    .single_line(true),
            );
            if focus {
                response.request_focus();
            }
            changed |= response.changed();
        });
        (value.clone(), changed)
    };
    run(vec![], false, true);
    assert_eq!(
        run(vec![Event::Text("Miuix".into())], false, false),
        ("Miui".to_owned(), true)
    );
    assert_eq!(
        run(vec![Event::Text("X".into())], true, false),
        ("Miui".to_owned(), false)
    );
}

#[test]
fn multiline_grows_and_password_stays_one_line() {
    let ctx = Context::default();
    let mut value = "Line one\nLine two".to_owned();
    frame(&ctx, vec![], |ui| {
        let multi = ui.add(GlassTextField::new(&mut value).label("Notes"));
        let single = ui.add(
            GlassTextField::new(&mut value)
                .password(true)
                .hint("Password"),
        );
        assert!(multi.rect.height() > single.rect.height());
    });
}
