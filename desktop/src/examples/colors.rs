// Copyright 2025, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of the Apache-2.0 example/shared ColorPickerSection.kt.

use super::{channel, group};
use egui::{
    Align, Color32, CursorIcon, Frame, Margin, Response, Sense, Ui, WidgetInfo, WidgetType,
};
use miuix::{
    ColorPalette, ColorPicker, Divider, GlassDropdownPreference, Hsv, Palette, Preference,
    SliderPreference, SwitchPreference, Text, color::ColorSpace, typography::TextStyles,
};

/// ColorCodeSection reads straight RGB even when the alpha track is hidden.
/// At zero opacity every swatch has the same premultiplied Color32.
#[derive(Clone, Copy)]
struct Selected {
    rgb: Color32,
    alpha: u8,
}

impl Selected {
    fn new(color: Color32) -> Self {
        let [r, g, b, alpha] = color.to_srgba_unmultiplied();
        Self {
            rgb: Color32::from_rgb(r, g, b),
            alpha,
        }
    }

    fn color(self) -> Color32 {
        Color32::from_rgba_unmultiplied(self.rgb.r(), self.rgb.g(), self.rgb.b(), self.alpha)
    }

    fn update(&mut self, color: Color32) {
        self.alpha = color.a();
        if self.color() != color {
            *self = Self::new(color);
        }
    }

    fn codes(self) -> [String; 3] {
        let [r, g, b, _] = self.rgb.to_array();
        let alpha = self.alpha;
        let hex = if alpha == 255 {
            format!("#{r:02X}{g:02X}{b:02X}")
        } else {
            format!("#{alpha:02X}{r:02X}{g:02X}{b:02X}")
        };
        let opacity = (f32::from(alpha) * 1000. / 255.).round() / 1000.;
        let hsv = Hsv::from(self.rgb);
        let hue = hsv.h.round() as u16 % 360;
        let value = hsv.v / 100.;
        let chroma = value * hsv.s / 100.;
        let lightness = value - chroma * 0.5;
        let saturation = if chroma == 0. {
            0.
        } else {
            chroma / (1. - (2. * lightness - 1.).abs())
        };
        let sat = (100. * saturation).round() as u8;
        let light = (100. * lightness).round() as u8;
        [
            hex,
            format!("{r}, {g}, {b}, {opacity:?}"),
            format!("{hue}°, {sat}%, {light}%"),
        ]
    }
}

pub(super) struct Colors {
    selected: Option<Selected>,
    space: usize,
    preview: bool,
    show_alpha: bool,
    gray: bool,
    rows: f32,
    hues: f32,
    radius: f32,
}

impl Default for Colors {
    fn default() -> Self {
        Self {
            selected: None,
            space: 0,
            preview: false,
            show_alpha: true,
            gray: true,
            rows: 7.,
            hues: 12.,
            radius: 16.,
        }
    }
}

// The code itself owns the long press. Keep keyboard/assistive activation
// available without treating an ordinary pointer click as a copy command.
fn copy_requested(hit: &Response) -> bool {
    if !hit.enabled() {
        return false;
    }
    if hit.clicked() && !hit.clicked_by(egui::PointerButton::Primary) {
        return true;
    }
    let ctx = &hit.ctx;
    let (timeout, slop) = ctx.options(|o| {
        (
            o.input_options.max_click_duration,
            o.input_options.max_click_dist,
        )
    });
    let Some((start, elapsed, pressed, cancel)) = ctx.input(|i| {
        let origin = i.pointer.press_origin()?;
        let start = i.pointer.press_start_time()?;
        let cancel = !i.focused
            || !i.pointer.primary_down()
            || i.key_pressed(egui::Key::Escape)
            || !hit.contains_pointer()
            || i.pointer
                .interact_pos()
                .is_none_or(|p| p.distance(origin) > slop)
            || i.events.iter().any(|e| {
                matches!(
                    e,
                    egui::Event::Touch {
                        phase: egui::TouchPhase::Cancel,
                        ..
                    } | egui::Event::WindowFocused(false)
                )
            });
        Some((start, i.time - start, i.pointer.primary_pressed(), cancel))
    }) else {
        return false;
    };
    // egui drops its potential click when the hold timeout expires. Capture
    // ownership on the initial press and consume it once, including on cancel.
    let key = hit.id.with("copy_press");
    if pressed && hit.is_pointer_button_down_on() {
        ctx.data_mut(|d| d.insert_temp(key, start));
    }
    if ctx.data(|d| d.get_temp::<f64>(key)) != Some(start) {
        return false;
    }
    let remaining = timeout - elapsed;
    if !cancel && !hit.long_touched() && remaining > 0. {
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(remaining));
        return false;
    }
    ctx.data_mut(|d| d.remove::<f64>(key));
    !cancel
}

impl Colors {
    pub(super) fn show(&mut self, ui: &mut Ui, palette: bool) -> Option<String> {
        let mut copied = None;
        let selected = self
            .selected
            .get_or_insert_with(|| Selected::new(Palette::of(ui).primary));
        ui.add_space(12.);
        group(ui, "", 16, |ui| {
            let mut color = selected.color();
            let response = if palette {
                ui.add(
                    ColorPalette::grid(&mut color)
                        .straight_rgb(&mut selected.rgb)
                        .rows(self.rows.round() as usize)
                        .hue_columns(self.hues.round() as usize)
                        .include_gray_column(self.gray)
                        .corner_radius(self.radius)
                        .show_preview(self.preview)
                        .show_alpha(self.show_alpha),
                )
            } else {
                ui.add(
                    ColorPicker::new(&mut color)
                        .straight_rgb(&mut selected.rgb)
                        .color_space(ColorSpace::ALL[self.space])
                        .show_preview(self.preview)
                        .show_alpha(self.show_alpha),
                )
            };
            if response.changed() {
                selected.update(color);
            }
        });
        group(ui, "Color Code", 0, |ui| {
            for (key, value) in ["HEX", "RGBA", "HSL"].into_iter().zip(selected.codes()) {
                let row = Preference::new(key).show(ui, |ui| {
                    let text = ui.add(
                        Text::new(&value)
                            .style(TextStyles::of(ui).body2)
                            .text_align(Align::Max)
                            .color(miuix::Colors::of(ui).on_surface_variant_actions),
                    );
                    let hit = ui
                        .interact(text.rect, text.id.with("copy"), Sense::click())
                        .on_hover_cursor(CursorIcon::Copy);
                    hit.widget_info(|| {
                        WidgetInfo::labeled(
                            WidgetType::Button,
                            hit.enabled(),
                            format!("Copy {key}"),
                        )
                    });
                    copy_requested(&hit).then_some(hit.id)
                });
                if let Some(source) = row.inner {
                    ui.ctx().copy_text(value.clone());
                    miuix::perform_haptic_feedback(
                        ui.ctx(),
                        source,
                        miuix::HapticFeedbackType::LongPress,
                    );
                    copied = Some(format!("Copied {value}"));
                }
            }
        });
        group(ui, "Settings", 0, |ui| {
            if palette {
                ui.add(SwitchPreference::new("Grayscale Column", &mut self.gray));
            } else {
                ui.add(
                    GlassDropdownPreference::new(
                        "Color Space",
                        &mut self.space,
                        &ColorSpace::LABELS,
                    )
                    .backdrop_texture(crate::gpu::OVERLAY_GLASS),
                );
            }
            let preview = ui.add(SwitchPreference::new("Color Preview", &mut self.preview));
            let alpha = ui.add(SwitchPreference::new("Alpha Slider", &mut self.show_alpha));
            if preview.changed() || alpha.changed() {
                // The section above was already measured with the old flags. Recompose
                // on release so its first spring tick is the next display frame.
                ui.ctx().request_discard("Color picker section toggled");
            }
            if palette {
                Frame::NONE
                    .inner_margin(Margin::symmetric(16, 0))
                    .show(ui, |ui| {
                        ui.add(Divider);
                    });
                for (title, value, min, max) in [
                    ("Rows", &mut self.rows, 3_u16, 12_u16),
                    ("Hue Columns", &mut self.hues, 6, 18),
                ] {
                    let text = format!("{value:.0}");
                    ui.add(
                        SliderPreference::new(title, value, f32::from(min)..=f32::from(max))
                            .inside_margin(Margin {
                                bottom: 0,
                                ..Margin::same(16)
                            })
                            .steps(max - min - 1)
                            .value_text(&text),
                    );
                }
                channel(ui, "Corner Radius", &mut self.radius, 0, 32, " dp");
            }
        });
        copied
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, pos2, vec2};

    #[test]
    fn palette_and_copy_formats() {
        assert_eq!(
            Selected::new(Color32::RED).codes(),
            ["#FF0000", "255, 0, 0, 1.0", "0°, 100%, 50%"]
        );
        assert_eq!(Selected::new(Color32::WHITE).codes()[2], "0°, 0%, 100%");
        let mut blue = Selected::new(Color32::BLUE);
        blue.update(Color32::TRANSPARENT);
        assert_eq!(blue.codes()[0], "#000000FF");
        let mut tint = Selected::new(Color32::from_rgb(52, 130, 255));
        for alpha in [128, 1, 0, 255] {
            tint.update(Color32::from_rgba_unmultiplied(52, 130, 255, alpha));
            assert_eq!(tint.rgb, Color32::from_rgb(52, 130, 255));
        }
    }

    fn frame(
        ctx: &Context,
        state: &mut Colors,
        palette: bool,
        click: Option<Pos2>,
    ) -> Option<String> {
        let mut events = Vec::new();
        if let Some(pos) = click {
            events.push(Event::PointerMoved(pos));
            for pressed in [true, false] {
                events.push(Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                });
            }
        }
        step(ctx, state, palette, events).0
    }

    fn step(
        ctx: &Context,
        state: &mut Colors,
        palette: bool,
        events: Vec<Event>,
    ) -> (Option<String>, egui::FullOutput) {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(386., 940.))),
            events,
            ..Default::default()
        };
        let mut message = None;
        let output = ctx.run(input, |ctx| {
            egui::CentralPanel::default()
                .frame(Frame::NONE)
                .show(ctx, |ui| {
                    ui.spacing_mut().item_spacing = vec2(12., 0.);
                    ui.style_mut().animation_time = 0.;
                    if let Some(copied) = state.show(ui, palette) {
                        message = Some(copied);
                    }
                });
        });
        let holds = miuix::take_haptic_events(ctx)
            .into_iter()
            .filter(|event| event.kind == miuix::HapticFeedbackType::LongPress)
            .count();
        assert_eq!(holds, usize::from(message.is_some()));
        if let Some(message) = &message {
            assert!(output.platform_output.commands.iter().any(|command|
                matches!(command, egui::OutputCommand::CopyText(text) if message == &format!("Copied {text}"))));
        }
        (message, output)
    }

    fn label_center(output: &egui::FullOutput, text: &str) -> Pos2 {
        output
            .shapes
            .iter()
            .find_map(|item| match &item.shape {
                egui::Shape::Text(t) if t.galley.text() == text => {
                    let center = t.visual_bounding_rect().center();
                    item.clip_rect.contains(center).then_some(center)
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("missing label {text}"))
    }

    #[test]
    fn section_animation_starts_with_the_switch_release() {
        for palette in [false, true] {
            for toggle in ["Alpha Slider", "Color Preview"] {
                let ctx = Context::default();
                let mut state = Colors::default();
                let mut run = |frame: usize, events| {
                    let input = RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(386., 940.))),
                        time: Some(frame as f64 / 60.),
                        events,
                        ..Default::default()
                    };
                    ctx.run(input, |ctx| {
                        egui::CentralPanel::default()
                            .frame(Frame::NONE)
                            .show(ctx, |ui| {
                                ui.spacing_mut().item_spacing = vec2(12., 0.);
                                state.show(ui, palette);
                            });
                    })
                };
                let start = run(0, vec![]);
                let pos = label_center(&start, toggle);
                let code = label_center(&start, "Color Code").y;
                let button = |pressed| Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                };
                run(1, vec![Event::PointerMoved(pos), button(true)]);
                run(2, vec![]);
                let direction = if toggle == "Alpha Slider" { -1. } else { 1. };
                for frame in 3..=12 {
                    let events = if frame == 3 {
                        vec![button(false)]
                    } else {
                        vec![]
                    };
                    let out = run(frame, events);
                    // At density 1, 33 and 133 ms of the 38 dp spring are
                    // 6 and 29 pixels. The first clock is the post-click frame.
                    let shift = match frame {
                        3 | 4 => 0.,
                        6 => 6.,
                        12 => 29.,
                        _ => continue,
                    };
                    let dy = label_center(&out, "Color Code").y - code;
                    assert!(
                        (dy - direction * shift).abs() < 0.01,
                        "palette={palette} {toggle} frame={frame}, dy={dy}"
                    );
                }
            }
        }
    }

    #[test]
    fn alpha_switch_resizes_both_editors_without_changing_the_color() {
        for palette in [false, true] {
            let ctx = Context::default();
            let mut demo = Colors {
                selected: Some(Selected::new(Color32::from_rgba_unmultiplied(
                    255, 0, 0, 128,
                ))),
                ..Default::default()
            };
            let visible = step(&ctx, &mut demo, palette, vec![]).1;
            let switch = label_center(&visible, "Alpha Slider");
            assert!(demo.show_alpha);
            assert!(switch.y > label_center(&visible, "Color Preview").y);
            if palette {
                assert!(switch.y < label_center(&visible, "Rows").y);
            }
            let code = label_center(&visible, "#80FF0000");
            frame(&ctx, &mut demo, palette, Some(switch));
            let hidden = step(&ctx, &mut demo, palette, vec![]).1;
            assert!(!demo.show_alpha && !demo.preview);
            // The hidden track removes its 26dp height and 12dp gap.
            let shift = code.y - label_center(&hidden, "#80FF0000").y;
            assert!(
                (shift - 38.).abs() < 0.01,
                "palette={palette}, shift={shift}"
            );
            let switch = label_center(&hidden, "Alpha Slider");
            frame(&ctx, &mut demo, palette, Some(switch));
            let restored = step(&ctx, &mut demo, palette, vec![]).1;
            assert!(demo.show_alpha && !demo.preview);
            assert!(label_center(&restored, "#80FF0000").distance(code) < 0.01);
        }
    }

    #[test]
    fn hidden_alpha_keeps_color_codes_in_sync_at_zero_opacity() {
        for palette in [false, true] {
            let ctx = Context::default();
            let red = if palette { 187 } else { 255 };
            let mut demo = Colors {
                selected: Some(Selected::new(Color32::from_rgb(red, 0, 0))),
                ..Default::default()
            };
            frame(&ctx, &mut demo, palette, None);
            // A 330dp-wide grid has 178dp of swatches. The picker has three
            // tracks spanning 102dp. Tap the start of the alpha track.
            let body_height = if palette { 178. } else { 102. };
            let alpha_y = 28. + body_height + 12. + 13.;
            frame(&ctx, &mut demo, palette, Some(pos2(41., alpha_y)));
            assert_eq!(demo.selected.unwrap().alpha, 0);
            for title in ["Alpha Slider", "Color Preview"] {
                let out = step(&ctx, &mut demo, palette, vec![]).1;
                frame(&ctx, &mut demo, palette, Some(label_center(&out, title)));
            }
            assert!(!demo.show_alpha && demo.preview);
            frame(&ctx, &mut demo, palette, None);
            // The preview now shifts the editor by 38dp. Select the green
            // swatch or the midpoint of the HSV hue slider (cyan).
            let (target, expected) = if palette {
                (
                    pos2(142., 155.),
                    ["#0000BB00", "0, 187, 0, 0.0", "120°, 100%, 37%"],
                )
            } else {
                (
                    pos2(193., 79.),
                    ["#0000FFFF", "0, 255, 255, 0.0", "180°, 100%, 50%"],
                )
            };
            frame(&ctx, &mut demo, palette, Some(target));
            let out = step(&ctx, &mut demo, palette, vec![]).1;
            assert_eq!(demo.selected.unwrap().codes(), expected);
            for code in expected {
                label_center(&out, code);
            }
            frame(
                &ctx,
                &mut demo,
                palette,
                Some(label_center(&out, "Alpha Slider")),
            );
            frame(&ctx, &mut demo, palette, None);
            frame(&ctx, &mut demo, palette, Some(pos2(345., alpha_y + 38.)));
            assert_eq!(
                demo.selected.unwrap().codes()[0],
                if palette { "#00BB00" } else { "#00FFFF" }
            );
            if palette {
                // A second swatch at alpha 1/255 would decode as full blue
                // from Color32 alone, losing its actual 0xBB channel.
                frame(&ctx, &mut demo, true, Some(pos2(42., alpha_y + 38.)));
                frame(&ctx, &mut demo, true, Some(pos2(244., 155.)));
                assert_eq!(demo.selected.unwrap().codes()[0], "#010000BB");
            }
        }
    }

    #[test]
    fn alpha_and_preview_shift_the_code_section_by_one_desktop_track_each() {
        use miuix::typography::{FontWeight, set_platform_metrics};
        for palette in [false, true] {
            let ctx = Context::default();
            let mut fonts = egui::FontDefinitions::default();
            let stack = fonts.families[&egui::FontFamily::Proportional].clone();
            fonts.families.insert(FontWeight::Normal.family(), stack);
            ctx.set_fonts(fonts);
            set_platform_metrics(&ctx, true);
            let scale = 1.75;
            ctx.set_pixels_per_point(scale);
            let mut demo = Colors::default();
            frame(&ctx, &mut demo, palette, None);
            let mut out = step(&ctx, &mut demo, palette, vec![]).1;
            let start = label_center(&out, "Color Code").y;
            // ControlAnchors.kt rounds the 26dp track and its 12dp gap
            // separately at 1.75x. Each section therefore consumes 46 + 21px.
            for (title, expected) in [
                ("Alpha Slider", -67.),
                ("Color Preview", 0.),
                ("Alpha Slider", 67.),
                ("Color Preview", 0.),
            ] {
                frame(&ctx, &mut demo, palette, Some(label_center(&out, title)));
                out = step(&ctx, &mut demo, palette, vec![]).1;
                let delta = (label_center(&out, "Color Code").y - start) * scale;
                assert!((delta - expected).abs() < 0.05, "{title}: {delta}px");
            }
        }
    }

    #[test]
    fn picker_uses_four_spaces_and_copies_the_current_alpha() {
        let ctx = Context::default();
        let mut demo = Colors {
            selected: Some(Selected::new(Color32::RED)),
            ..Default::default()
        };
        for space in 0..ColorSpace::ALL.len() {
            demo.space = space;
            frame(&ctx, &mut demo, false, None);
            assert_eq!(demo.selected.unwrap().color(), Color32::RED);
        }
        // With the preview hidden the alpha channel is the fourth 26dp track.
        frame(&ctx, &mut demo, false, Some(pos2(193., 155.)));
        assert_eq!(demo.selected.unwrap().codes()[0], "#80FF0000");
        let output = step(&ctx, &mut demo, false, vec![]).1;
        let label = |text: &str| label_center(&output, text);
        let code = label("#80FF0000");
        assert!(frame(&ctx, &mut demo, false, Some(label("HEX"))).is_none());
        assert!(frame(&ctx, &mut demo, false, Some(code)).is_none());
        let button = |pos, pressed| Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Modifiers::NONE,
        };
        ctx.options_mut(|o| o.input_options.max_click_duration = 0.05);
        for (point, expected) in [(label("HEX"), 0), (code, 1)] {
            let down = vec![Event::PointerMoved(point), button(point, true)];
            assert!(step(&ctx, &mut demo, false, down).0.is_none());
            let messages = (0..8)
                .filter_map(|_| frame(&ctx, &mut demo, false, None))
                .collect::<Vec<_>>();
            assert_eq!(messages.len(), expected);
            if expected == 1 {
                assert_eq!(messages[0], "Copied #80FF0000");
            }
            assert!(
                step(&ctx, &mut demo, false, vec![button(point, false)])
                    .0
                    .is_none()
            );
        }
    }

    #[test]
    fn palette_grid_and_preview_follow_settings() {
        let ctx = Context::default();
        let mut demo = Colors::default();
        frame(&ctx, &mut demo, true, None);
        frame(&ctx, &mut demo, true, Some(pos2(40., 117.)));
        assert_eq!(demo.selected.unwrap().color(), Color32::from_rgb(187, 0, 0));
        demo.preview = true;
        demo.rows = 3.;
        demo.hues = 6.;
        demo.gray = false;
        frame(&ctx, &mut demo, true, None);
        // Six hues, no grayscale, two 16dp insets plus 12dp outer margins.
        frame(&ctx, &mut demo, true, Some(pos2(165., 148.)));
        assert_eq!(demo.selected.unwrap().color(), Color32::from_rgb(0, 187, 0));
    }
}

#[cfg(test)]
mod palette_corners {
    use egui::{CentralPanel, Context, Frame, Pos2, Rect, Shape, vec2};

    #[test]
    fn palette_route_forwards_live_corners_to_cards_and_grid() {
        let ctx = Context::default();
        let mut examples = crate::examples::Examples::default();
        let mut render = |smooth| {
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(386., 940.))),
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        miuix::Squircle::new(smooth)
                            .scope(ui, |ui| examples.show_content(ui, "ColorPalette"));
                    });
                },
            );
            let card = output
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::Vec(layers) => match layers.first()? {
                        Shape::Path(path) => Some(path),
                        _ => None,
                    },
                    _ => None,
                })
                .unwrap();
            let rect = Rect::from_points(&card.points);
            let extension = if smooth {
                miuix::geometry::DEFAULT_EXTENSION
            } else {
                1.
            };
            assert_eq!(
                card.points,
                miuix::geometry::squircle_points_with_extension(rect, 16., extension)
            );
            let grid = output
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::Mesh(mesh) if mesh.texture_id != egui::TextureId::default() => {
                        Some(mesh)
                    }
                    _ => None,
                })
                .unwrap();
            let tangent = (grid.vertices[0].pos.x + grid.vertices[1].pos.x) * 0.5;
            assert!((tangent - (rect.left() + 16. + 16. * extension)).abs() < 1e-4);
            (rect, grid.texture_id)
        };
        let original = render(true);
        assert_eq!(render(false), original);
        assert_eq!(render(true), original);
    }
}
