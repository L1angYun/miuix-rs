// SPDX-License-Identifier: GPL-3.0-only
// No Tauri app, native input injection, clipboard, GPU or external process.

#[test]
fn popup_click_and_escape_are_isolated_across_scale_changes() {
    use crate::events::Input;
    use egui::{CentralPanel, Context, Event, PointerButton, Rect, Sense};
    use tauri_runtime_wry::tao::event::WindowEvent;

    enum Step {
        Idle,
        Button(bool),
        Escape,
    }

    #[derive(Default)]
    struct Owner {
        ctx: Context,
        input: Input,
        size: [u32; 2],
        scale: f32,
        anchor: Option<Rect>,
        open: bool,
    }

    impl Owner {
        fn resize(&mut self, scale: f32) {
            let (width, height) = super::DEMO_SIZE;
            let mut size =
                tauri::LogicalSize::new(width, height).to_physical::<u32>(f64::from(scale));
            let change = WindowEvent::ScaleFactorChanged {
                scale_factor: f64::from(scale),
                new_inner_size: &mut size,
            };
            assert!(self.input.handle(&change, scale));
            assert!(self.input.handle(&WindowEvent::Resized(size), scale));
            self.size = size.into();
            self.scale = scale;
        }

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
                Step::Escape => super::dialog::send_escape(&mut raw),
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

    let mut main = Owner::default();
    let mut colors = Owner::default();
    for (owner, scale) in [(&mut main, 1.25), (&mut colors, 1.75)] {
        owner.ctx.style_mut(|s| s.animation_time = 0.);
        owner.resize(scale);
        owner.frame(Step::Idle, false);
    }
    main.frame(Step::Button(true), false);
    colors.frame(Step::Idle, false);
    main.frame(Step::Button(false), true);
    main.resize(2.);
    main.frame(Step::Idle, true);
    colors.frame(Step::Button(true), false);
    colors.frame(Step::Button(false), true);
    main.frame(Step::Escape, false);
    colors.frame(Step::Idle, true);
    colors.frame(Step::Escape, false);
}
