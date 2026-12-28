// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use crate::TextField;
use egui::{
    CentralPanel, Context, Event, Frame, FullOutput, Modifiers, PointerButton, Pos2, RawInput,
    Sense,
};

struct Config {
    glass: bool,
    rtl: bool,
    logical: Option<bool>,
    width: f32,
}

struct LayoutResult {
    editor: Response,
    leading: Response,
    trailing: Option<Response>,
    output: FullOutput,
}

impl LayoutResult {
    fn text(&self, value: &str) -> Rect {
        self.output
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Text(t) if t.galley.text() == value => {
                    Some(Rect::from_min_size(t.pos, t.galley.size()))
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("Missing {value:?}"))
    }
}

impl Config {
    fn draw(&self, ctx: &Context, events: Vec<Event>, suffix: bool, value: &str) -> LayoutResult {
        let mut editor = None;
        let mut leading = None;
        let mut trailing = None;
        let bounds = Rect::from_min_size(Pos2::ZERO, vec2(self.width, 180.));
        let output = ctx.run(
            RawInput {
                events,
                screen_rect: Some(bounds),
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default()
                    .frame(Frame::NONE)
                    .show(ctx, |parent| {
                        let layout = if self.rtl {
                            Layout::right_to_left(Align::Min)
                        } else {
                            Layout::left_to_right(Align::Min)
                        };
                        let mut builder = UiBuilder::new().layout(layout).max_rect(bounds);
                        if let Some(logical) = self.logical {
                            builder = builder.ui_stack_info(crate::menus::direction_info(logical));
                        }
                        let mut ui = parent.new_child(builder);
                        let start = |ui: &mut Ui| {
                            leading =
                                Some(ui.allocate_exact_size(vec2(32., 32.), Sense::click()).1);
                        };
                        let end = |ui: &mut Ui| {
                            trailing =
                                Some(ui.allocate_exact_size(vec2(48., 32.), Sense::click()).1);
                        };
                        let mut text = value.to_string();
                        editor = Some(if self.glass {
                            let field = GlassTextField::new(&mut text)
                                .width(self.width)
                                .leading_content(start);
                            let field = if value.is_empty() {
                                field.hint("Search")
                            } else {
                                field.label("Label")
                            };
                            ui.add(if suffix {
                                field.suffix("%")
                            } else {
                                field.trailing_content(end)
                            })
                        } else {
                            let field = TextField::new(&mut text)
                                .width(self.width)
                                .leading_content(start);
                            let field = if value.is_empty() {
                                field.hint("Search")
                            } else {
                                field.label("Label")
                            };
                            ui.add(if suffix {
                                field.suffix("%")
                            } else {
                                field.trailing_content(end)
                            })
                        });
                    });
            },
        );
        LayoutResult {
            editor: editor.unwrap(),
            leading: leading.unwrap(),
            trailing,
            output,
        }
    }
}

fn pointer(pos: Pos2, pressed: bool) -> Vec<Event> {
    vec![
        Event::PointerMoved(pos),
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        },
    ]
}

#[test]
fn unequal_actions_exchange_hit_areas_and_leave_room_for_the_editor() {
    for glass in [false, true] {
        for (rtl, logical) in [
            (false, None),
            (true, None),
            (true, Some(false)),
            (false, Some(true)),
        ] {
            for width in [320., 104., 88.] {
                let config = Config {
                    glass,
                    rtl,
                    logical,
                    width,
                };
                let ctx = Context::default();
                let draw = |events| config.draw(&ctx, events, false, "a");
                draw(vec![]);
                let frame = draw(vec![]);
                let start = frame.leading.interact_rect;
                let end = frame.trailing.as_ref().unwrap().interact_rect;
                let edit = frame.editor.interact_rect;
                assert!(edit.width() >= EDITOR_MIN);
                let (left, right) = if logical.unwrap_or(rtl) {
                    (end, start)
                } else {
                    (start, end)
                };
                assert_eq!(left.left(), frame.editor.rect.left());
                assert_eq!(left.right(), edit.left());
                assert_eq!(right.left(), edit.right());
                assert_eq!(right.right(), frame.editor.rect.right());
                if width >= 104. {
                    assert_eq!(start.width(), 32.);
                    assert_eq!(end.width(), 48.);
                }
                for (pos, is_start) in [(start.center(), true), (end.center(), false)] {
                    draw(pointer(pos, true));
                    let hit = draw(pointer(pos, false));
                    assert_eq!(hit.leading.clicked(), is_start);
                    assert_eq!(hit.trailing.unwrap().clicked(), !is_start);
                    assert!(!hit.editor.has_focus());
                }
            }
        }
    }
}

#[test]
fn suffix_floating_label_hint_and_text_reflect_about_the_field_center() {
    for glass in [false, true] {
        for width in [320., 144.] {
            for value in ["12", ""] {
                let draw = |rtl| {
                    let ctx = Context::default();
                    let config = Config {
                        glass,
                        rtl,
                        logical: None,
                        width,
                    };
                    config.draw(&ctx, vec![], true, value);
                    config.draw(&ctx, vec![], true, value)
                };
                let left = draw(false);
                let right = draw(true);
                let items: &[&str] = if value.is_empty() {
                    &["Search", "%"]
                } else {
                    &["Label", "12", "%"]
                };
                for &item in items {
                    let a = left.text(item);
                    let b = right.text(item);
                    assert!(
                        (a.left() + b.right() - width).abs() <= 1.,
                        "{item} at {a:?} and {b:?} in {width}"
                    );
                    assert_eq!(a.top(), b.top());
                }
                assert!(right.text("%").right() <= right.editor.interact_rect.left() + 1.);
                assert!(left.text("%").left() >= left.editor.interact_rect.right() - 1.);
            }
        }
    }
}

#[test]
fn native_pointer_selection_and_ime_anchor_use_the_same_rtl_text_origin() {
    for glass in [false, true] {
        let ctx = Context::default();
        let config = Config {
            glass,
            rtl: true,
            logical: None,
            width: 320.,
        };
        let frame = config.draw(&ctx, vec![], true, "abc");
        let text = frame.text("abc");
        let hit = config.draw(&ctx, pointer(text.left_center(), true), true, "abc");
        assert!(hit.editor.has_focus());
        let state = TextEdit::load_state(&ctx, hit.editor.id).unwrap();
        assert_eq!(
            state.cursor.char_range().unwrap().single().unwrap().index,
            0
        );
        let ime = hit.output.platform_output.ime.unwrap();
        // The native cursor is a rectangle centred on the insertion position.
        assert!((ime.cursor_rect.center().x - text.left()).abs() <= 0.1);
    }
}

#[test]
fn short_and_empty_rows_share_the_logical_start_and_pointer_coordinates() {
    for glass in [false, true] {
        for rtl in [false, true] {
            let ctx = Context::default();
            let config = Config {
                glass,
                rtl,
                logical: None,
                width: 320.,
            };
            let value = "long first line\nx\n";
            let draw = |events| config.draw(&ctx, events, true, value);
            draw(vec![]).editor.request_focus();
            let frame = draw(vec![]);
            let shape = frame
                .output
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::Text(t) if t.galley.text() == value => Some(t),
                    _ => None,
                })
                .unwrap();
            let rows = &shape.galley.rows;
            assert_eq!(rows.len(), 3);
            let origin = shape.pos;
            let short = &rows[1];
            let left = origin.x + short.x_offset(0);
            let right = origin.x + short.x_offset(1);
            let edge = origin.x + if rtl { rows[0].size.x } else { 0. };
            assert!((if rtl { right } else { left } - edge).abs() <= 0.1);
            let ime = frame.output.platform_output.ime.unwrap();
            assert!((ime.cursor_rect.center().x - edge).abs() <= 0.1);
            let point = pos2(left, origin.y + short.rect().center().y);
            let clicked = draw(pointer(point, true));
            let state = TextEdit::load_state(&ctx, clicked.editor.id).unwrap();
            assert_eq!(
                state.cursor.char_range().unwrap().single().unwrap().index,
                16
            );
            let anchor = clicked.output.platform_output.ime.unwrap().cursor_rect;
            assert!((anchor.center().x - left).abs() <= 0.1);
        }
    }
}
