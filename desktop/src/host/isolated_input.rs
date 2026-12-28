// SPDX-License-Identifier: GPL-3.0-only
// No Tauri app, native input injection, clipboard, GPU or external process.

#[test]
fn native_close_and_destruction_follow_distinct_routes() {
    use super::{
        Event, Message, WindowEvent, WindowMessage,
        dispatch::{self, Signal},
    };

    assert!(matches!(
        Signal::native(&WindowEvent::CloseRequested),
        Signal::Close
    ));
    assert!(matches!(
        Signal::native(&WindowEvent::Destroyed),
        Signal::Destroyed
    ));
    let id = 127_u32.into();
    let event = Event::UserEvent(Message::Window(id, WindowMessage::Destroy));
    assert!(
        matches!(Signal::decode(&event, |_| unreachable!()), Some((target, Signal::Destroy)) if target == id)
    );
    let mut escape = false;
    assert!(dispatch::close(false, true, &mut escape));
    assert!(escape);
}

#[test]
fn popup_click_and_escape_are_isolated_across_scale_changes() {
    use super::{
        COLORS, MAIN, Message, WindowMessage,
        dispatch::{self, Signal},
    };
    use crate::events::Input;
    use egui::{CentralPanel, Context, Event, PointerButton, Rect, Sense};
    use tauri_runtime_wry::tao::event::{Event as TaoEvent, WindowEvent};

    enum Step {
        Idle,
        Button(bool),
    }

    #[derive(Default)]
    struct Owner {
        ctx: Context,
        input: Input,
        size: [u32; 2],
        scale: f32,
        anchor: Option<Rect>,
        open: bool,
        escape: bool,
    }

    type Views = [Option<Owner>; 2];

    fn resize(views: &mut Views, label: &str, scale: f32) {
        let (width, height) = super::DEMO_SIZE;
        let mut size = tauri::LogicalSize::new(width, height).to_physical::<u32>(f64::from(scale));
        let physical = size;
        for event in [
            WindowEvent::ScaleFactorChanged {
                scale_factor: f64::from(scale),
                new_inner_size: &mut size,
            },
            WindowEvent::Resized(physical),
        ] {
            let Signal::Input(event) = Signal::native(&event) else {
                panic!()
            };
            let (_, dialog, owner) = dispatch::route(views, label).unwrap();
            let changed =
                dispatch::update_viewport(dialog, event, &mut owner.size, &mut owner.scale);
            if dialog {
                assert!(!changed);
            } else {
                assert!(owner.input.handle(event, owner.scale));
            }
        }
    }

    fn close(views: &mut Views, runtime_id: u32) -> bool {
        let event = TaoEvent::UserEvent(Message::Window(runtime_id.into(), WindowMessage::Close));
        let Some((id, Signal::Close)) = Signal::decode(&event, |_| panic!("unexpected Tao lookup"))
        else {
            panic!("unhandled Wry close");
        };
        // Deliberately unrelated IDs and slot indices, as in Wry.
        let label = [
            (91_u32, "miuix-colors-popup"),
            (17, "miuix-popup"),
            (62, "miuix"),
        ]
        .into_iter()
        .find(|(key, _)| id == (*key).into())
        .unwrap()
        .1;
        let (_, dialog, owner) = dispatch::route(views, label).unwrap();
        dispatch::close(dialog, owner.open, &mut owner.escape)
    }

    impl Owner {
        fn frame(&mut self, step: Step, expected: bool) {
            let time = self.ctx.cumulative_frame_nr() as f64 / 60.;
            let mut raw = self.input.take(self.size, self.scale, time);
            assert_eq!(raw.viewport().native_pixels_per_point, Some(self.scale));
            match step {
                Step::Idle => raw.events.push(Event::PointerGone),
                Step::Button(pressed) => {
                    let pos = self.anchor.expect("layout before input").center();
                    raw.events.extend([
                        Event::PointerMoved(pos),
                        Event::PointerButton {
                            pos,
                            button: PointerButton::Primary,
                            pressed,
                            modifiers: Default::default(),
                        },
                    ]);
                }
            }
            if std::mem::take(&mut self.escape) {
                super::dialog::send_escape(&mut raw);
            }
            let screen = raw.screen_rect.unwrap();
            let out = self.ctx.run(raw, |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let anchor = ui.add(egui::Label::new("Menu").sense(Sense::click()));
                    assert!(screen.contains_rect(anchor.rect));
                    self.anchor = Some(anchor.rect);
                    let _ = miuix::ListPopup::new(&anchor)
                        .window(true)
                        .open(&mut self.open)
                        .show(|ui| ui.label("Item"));
                });
            });
            assert_eq!(out.pixels_per_point, self.scale);
            assert!(out.platform_output.commands.is_empty());
            assert_eq!(self.open, expected);
            assert_eq!(miuix::take_window_popup(&self.ctx), expected);
            assert!(!miuix::take_window_popup(&self.ctx));
            assert!(!self.ctx.input(|i| i.key_down(egui::Key::Escape)));
        }
    }

    let mut views = [Some(Owner::default()), Some(Owner::default())];
    resize(&mut views, "miuix", 1.25);
    resize(&mut views, "miuix-colors", 1.75);
    for owner in views.iter_mut().flatten() {
        owner.ctx.style_mut(|s| s.animation_time = 0.);
        owner.frame(Step::Idle, false);
    }
    assert_eq!(views[MAIN].as_ref().unwrap().scale, 1.25);
    views[MAIN]
        .as_mut()
        .unwrap()
        .frame(Step::Button(true), false);
    views[COLORS].as_mut().unwrap().frame(Step::Idle, false);
    views[MAIN]
        .as_mut()
        .unwrap()
        .frame(Step::Button(false), true);
    resize(&mut views, "miuix", 2.);
    resize(&mut views, "miuix-popup", 1.);
    resize(&mut views, "miuix-colors-popup", 2.5);
    assert_eq!(views[MAIN].as_ref().unwrap().scale, 2.);
    assert_eq!(views[COLORS].as_ref().unwrap().scale, 1.75);
    views[MAIN].as_mut().unwrap().frame(Step::Idle, true);
    let colors = views[COLORS].as_mut().unwrap();
    colors.frame(Step::Button(true), false);
    colors.frame(Step::Button(false), true);
    assert!(close(&mut views, 17));
    views[MAIN].as_mut().unwrap().frame(Step::Idle, false);
    assert!(close(&mut views, 17)); // Late duplicate for a retained child.
    assert!(!views[MAIN].as_ref().unwrap().escape);
    assert!(!close(&mut views, 62)); // Owner close reaches Tauri.
    views[COLORS].as_mut().unwrap().frame(Step::Idle, true);
    assert!(close(&mut views, 91));
    views[COLORS].as_mut().unwrap().frame(Step::Idle, false);
    views[COLORS] = None;
    assert!(dispatch::route(&mut views, "miuix-colors-popup").is_none());
    assert!(dispatch::route(&mut views, "unknown").is_none());
}
