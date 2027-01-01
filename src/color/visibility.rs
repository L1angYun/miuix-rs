// Copyright 2025, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// ColorPreviewSection and ColorAlphaSection in basic/ColorPicker.kt.

use super::sliders;
use crate::{controls::SliderHapticEffect, easing::folme_spring};
use egui::{Color32, Id, Pos2, Rect, Response, Sense, Ui, Vec2, vec2};

#[derive(Clone, Copy)]
struct Spring {
    value: f32,
    velocity: f32,
}

impl Spring {
    fn at(value: f32) -> Self {
        Self {
            value,
            velocity: 0.,
        }
    }

    // Critical damping. Size and opacity retain independent velocities on
    // reversals, including when fade-in changes to the faster fade-out.
    fn advance(&mut self, dt: f32, target: f32, response: f32, threshold: f32) {
        let omega = folme_spring::<f32>(1., response, None).stiffness.sqrt();
        let x = self.value - target;
        let b = self.velocity + omega * x;
        let decay = (-omega * dt).exp();
        self.value = target + (x + b * dt) * decay;
        self.velocity = (self.velocity - omega * b * dt) * decay;
        if (self.value - target).abs() < threshold && self.velocity.abs() < omega * threshold {
            *self = Self::at(target);
        }
    }
}

#[derive(Clone, Copy)]
struct Motion {
    frame: u64,
    clock: Option<f64>,
    visible: bool,
    height: Spring,
    opacity: Spring,
}

impl Motion {
    fn new(frame: u64, visible: bool) -> Self {
        Self {
            frame,
            clock: None,
            visible,
            height: Spring::at(f32::from(visible)),
            opacity: Spring::at(f32::from(visible)),
        }
    }

    fn moving(self) -> bool {
        let target = f32::from(self.visible);
        self.height.value != target
            || self.height.velocity != 0.
            || self.opacity.value != target
            || self.opacity.velocity != 0.
    }

    fn sample(&mut self, frame: u64, now: f64, visible: bool, pitch_px: f32, animate: bool) {
        if !animate || frame.wrapping_sub(self.frame) > 1 {
            *self = Self::new(frame, visible);
            return;
        }
        if self.frame != frame && self.moving() {
            // The first clock sample after a settled toggle is play time zero.
            // FloatSpringSpec samples whole milliseconds of cumulative time.
            let clock = self.clock.get_or_insert(now);
            let ms = (((now - *clock) * 1e9).round() as u64) / 1_000_000;
            if ms > 0 {
                *clock += ms as f64 * 0.001;
                let dt = ms as f32 * 0.001;
                let target = f32::from(self.visible);
                // IntSize.VisibilityThreshold is one physical pixel.
                self.height.advance(dt, target, 0.3, 1. / pitch_px);
                self.opacity
                    .advance(dt, target, if self.visible { 0.25 } else { 0.2 }, 0.01);
            }
        }
        self.frame = frame;
        self.visible = visible;
        if !self.moving() {
            self.clock = None;
        }
    }

    fn section(self, pitch: f32, density: f32) -> Section {
        let height = match self.height.value {
            value if value <= 0. => 0.,
            value if value >= 1. => pitch,
            value => ((value * pitch * density).round() / density).min(pitch),
        };
        Section {
            height,
            opacity: self.opacity.value.clamp(0., 1.),
            visible: self.visible,
            moving: self.moving(),
        }
    }
}

struct Section {
    height: f32,
    opacity: f32,
    visible: bool,
    moving: bool,
}

impl Section {
    fn drawn(&self) -> bool {
        self.height > 0. && self.opacity > 0.
    }
}

pub(super) struct Sections {
    rect: Rect,
    pub origin: Pos2,
    preview: Section,
    preview_slot: Option<egui::layers::ShapeIdx>,
    alpha: Section,
    alpha_id: Id,
    alpha_was_drawn: bool,
}

impl Sections {
    pub fn allocate(
        ui: &mut Ui,
        id: Id,
        mut size: Vec2,
        preview: bool,
        alpha: bool,
    ) -> (Self, Response) {
        let frame = ui.ctx().cumulative_frame_nr();
        let now = ui.input(|i| i.time);
        let animate = ui.style().animation_time > 0.;
        let pitch = sliders::pitch(ui);
        let density = ui.pixels_per_point();
        let targets = [preview, alpha];
        let (motions, alpha_was_drawn) = ui.data_mut(|d| {
            let motions = d.get_temp_mut_or_insert_with(id.with("color_sections"), || {
                targets.map(|visible| Motion::new(frame, visible))
            });
            let alpha_was_drawn = frame.wrapping_sub(motions[1].frame) <= 1
                && motions[1].section(pitch, density).drawn();
            for (motion, visible) in motions.iter_mut().zip(targets) {
                motion.sample(frame, now, visible, pitch * density, animate);
            }
            (*motions, alpha_was_drawn)
        });
        let [preview, alpha] = motions.map(|m| m.section(pitch, density));
        if preview.moving || alpha.moving {
            ui.ctx().request_repaint();
        }
        if preview.height + alpha.height > 0. {
            size.x = size.x.max(52.);
        }
        size.y += preview.height + alpha.height;
        let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
        let origin = rect.min + vec2(0., preview.height);
        // Compose's column paints the preview before the body and the alpha
        // slider. Reserve that position now, then fill it after both edits.
        let preview_slot = (preview.drawn() && ui.is_rect_visible(rect))
            .then(|| ui.painter().add(egui::Shape::Noop));
        (
            Self {
                rect,
                origin,
                preview,
                preview_slot,
                alpha,
                alpha_id: id.with("alpha"),
                alpha_was_drawn,
            },
            response,
        )
    }

    pub fn draw(
        self,
        ui: &mut Ui,
        response: &mut Response,
        base: Color32,
        color: &mut Color32,
        haptic_effect: SliderHapticEffect,
        extension: f32,
    ) {
        let clip = ui.clip_rect();
        let opacity = ui.opacity();
        if !self.alpha.visible {
            ui.memory_mut(|m| m.surrender_focus(self.alpha_id));
        }
        if self.alpha.drawn() {
            if !self.alpha_was_drawn {
                sliders::reset_alpha_indicator(ui, self.alpha_id, *color);
            }
            // Reveal the bottom of a full-height track. Only the clip and
            // layout extent change, never the thumb or gradient dimensions.
            let mut bounds = self.rect;
            bounds.min.y = bounds.bottom() - self.alpha.height;
            let mut draw = |ui: &Ui| {
                let hit = sliders::alpha_slider(
                    ui,
                    self.alpha_id,
                    sliders::bottom(self.rect),
                    base,
                    color,
                    self.alpha.visible.then_some(haptic_effect),
                    extension,
                );
                if self.alpha.visible {
                    let visible = hit.rect.intersect(bounds);
                    *response |= hit.with_new_rect(visible);
                }
            };
            if !self.alpha.moving {
                draw(ui);
            } else {
                ui.shrink_clip_rect(bounds);
                // On hosts with the isolated layer compositor the checkerboard,
                // gradient, border and ring must fade as a single image.
                let painter = ui.painter().clone();
                crate::glass_popup::paint_layer(
                    &painter,
                    None,
                    bounds,
                    self.alpha.opacity,
                    0.,
                    |layer| {
                        ui.multiply_opacity(layer.opacity());
                        draw(ui);
                    },
                );
                ui.set_opacity(opacity);
                ui.set_clip_rect(clip);
            }
        }
        if let Some(slot) = self.preview_slot {
            if self.preview.moving {
                // Top-aligned, including the trailing 12dp gap.
                let mut bounds = self.rect;
                bounds.set_height(self.preview.height);
                ui.shrink_clip_rect(bounds);
                ui.multiply_opacity(self.preview.opacity);
            }
            sliders::preview(ui, slot, self.rect, *color, extension);
            ui.set_opacity(opacity);
            ui.set_clip_rect(clip);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ColorPalette, ColorPicker, color::ColorSpace};
    use egui::{
        CentralPanel, Context, Event, Frame, FullOutput, Key, Modifiers, PointerButton, RawInput,
        Shape, pos2,
    };

    // An absent color space exercises the generated palette instead.
    fn frame(
        ctx: &Context,
        color: &mut Color32,
        space: Option<ColorSpace>,
        time: f64,
        visible: [bool; 2],
        events: Vec<Event>,
    ) -> (Response, FullOutput) {
        let (hit, out, ()) = inspect_frame(ctx, color, space, time, visible, events, |_| ());
        (hit, out)
    }

    fn inspect_frame<T>(
        ctx: &Context,
        color: &mut Color32,
        space: Option<ColorSpace>,
        time: f64,
        [preview, alpha]: [bool; 2],
        events: Vec<Event>,
        mut inspect: impl FnMut(&Response) -> T,
    ) -> (Response, FullOutput, T) {
        let mut response = None;
        let output = ctx.run(
            RawInput {
                time: Some(time),
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    let parent = (ui.clip_rect(), ui.opacity());
                    let hit = match space {
                        Some(space) => ui.add(
                            ColorPicker::new(color)
                                .width(260.)
                                .color_space(space)
                                .show_preview(preview)
                                .show_alpha(alpha),
                        ),
                        None => ui.add(
                            ColorPalette::grid(color)
                                .width(260.)
                                .show_preview(preview)
                                .show_alpha(alpha),
                        ),
                    };
                    // Read the registered children before end_pass swaps
                    // this_pass and prev_pass. Outside Context::run the old
                    // rect can otherwise win over this frame's painted one.
                    let sample = inspect(&hit);
                    response = Some((hit, sample));
                    assert_eq!((ui.clip_rect(), ui.opacity()), parent);
                });
            },
        );
        let (hit, sample) = response.unwrap();
        (hit, output, sample)
    }

    #[test]
    fn both_sections_reveal_full_size_contents_at_opposite_edges() {
        for space in ColorSpace::ALL.map(Some).into_iter().chain([None]) {
            let ctx = Context::default();
            let mut color = Color32::RED;
            let children = |hit: &Response| {
                let (id, first) = if let Some(space) = space {
                    let id = hit.id.with("channel_picker");
                    (id, id.with((space, 0_usize)))
                } else {
                    let id = hit.id.with("miuix_palette");
                    (id, id.with("grid"))
                };
                (
                    ctx.read_response(first).unwrap().rect,
                    ctx.read_response(id.with("alpha")),
                )
            };
            let mut draw = |time, visible| {
                let (hit, out, sample) = inspect_frame(
                    &ctx,
                    &mut color,
                    space,
                    time,
                    [visible; 2],
                    vec![],
                    children,
                );
                assert!(!hit.changed());
                assert_eq!(color, Color32::RED);
                (hit, out, sample)
            };
            let body = if space.is_some() { 102. } else { 140. };
            assert_eq!(draw(0., false).0.rect.height(), body);
            assert_eq!(draw(0.1, true).0.rect.height(), body);
            assert_eq!(draw(0.116, true).0.rect.height(), body);
            let (hit, out, (first, alpha)) = draw(0.166, true);
            // 50ms at response 0.3 gives 11px, including each section's padding.
            assert_eq!(hit.rect.height(), body + 22.);
            assert_eq!(first.top(), 11.);
            let alpha = alpha.unwrap();
            assert_eq!(alpha.rect.height(), 26.);
            assert_eq!(alpha.rect.bottom(), hit.rect.bottom());
            assert_eq!(alpha.interact_rect.top(), body + 11.);
            assert_eq!(alpha.interact_rect.height(), 11.);
            let (preview_index, clip, path) = out
                .shapes
                .iter()
                .enumerate()
                .find_map(|(index, s)| match &s.shape {
                    Shape::Path(p) if p.fill.r() > 0 && p.fill.g() == 0 => {
                        Some((index, s.clip_rect, p))
                    }
                    _ => None,
                })
                .unwrap();
            assert_eq!(clip.y_range(), hit.rect.top()..=11.);
            assert_eq!(Rect::from_points(&path.points).height(), 26.);
            assert!(
                path.fill.a().abs_diff(91) <= 1,
                "fade-in uses response 0.25"
            );
            let body_index = out
                .shapes
                .iter()
                .position(|s| {
                    matches!(
                        &s.shape,
                        Shape::Circle(c)
                            if c.stroke.color == Color32::WHITE && first.contains(c.center)
                    )
                })
                .expect("indicator in the first track or palette grid");
            let alpha_index = out
                .shapes
                .iter()
                .position(|s| {
                    matches!(
                        &s.shape,
                        Shape::Rect(r) if r.rect == alpha.rect && s.clip_rect == alpha.interact_rect
                    )
                })
                .expect("full alpha track behind the bottom clip");
            assert!(preview_index < body_index && body_index < alpha_index);
            assert_eq!(draw(0.8, true).0.rect.height(), body + 76.);
            draw(0.9, false);
            draw(0.916, false);
            let (closing, out, (first, alpha)) = draw(0.966, false);
            assert_eq!(closing.rect.height(), body + 54.);
            assert_eq!(first.top(), 27.);
            let alpha = alpha.unwrap();
            assert_eq!(alpha.rect.top(), body + 28.);
            assert_eq!(alpha.rect.bottom(), closing.rect.bottom());
            assert!(
                out.shapes.iter().any(|s| matches!(&s.shape,
                Shape::Path(p) if p.fill.a().abs_diff(136) <= 1 && p.fill.g() == 0)),
                "fade-out uses response 0.2"
            );
            assert_eq!(draw(1.6, false).0.rect.height(), body);
        }
    }

    #[test]
    fn preview_updates_on_the_frame_of_an_alpha_edit() {
        for space in [Some(ColorSpace::Hsv), None] {
            let ctx = Context::default();
            let mut color = Color32::RED;
            let (initial, _) = frame(&ctx, &mut color, space, 0., [true; 2], vec![]);
            let pos = initial.rect.center_bottom() - vec2(0., 13.);
            let button = |pressed| Event::PointerButton {
                pos,
                pressed,
                button: PointerButton::Primary,
                modifiers: Modifiers::NONE,
            };
            let events = vec![Event::PointerMoved(pos), button(true), button(false)];
            let (hit, out) = frame(&ctx, &mut color, space, 0.1, [true; 2], events);
            assert!(hit.changed());
            assert_eq!(color.a(), 128);
            let preview = Rect::from_min_size(hit.rect.min, vec2(260., 26.));
            assert!(out.shapes.iter().any(|s| {
                matches!(
                    &s.shape,
                    Shape::Path(path)
                        if path.fill == color && Rect::from_points(&path.points) == preview
                )
            }));
        }
    }

    #[test]
    fn alpha_fades_as_one_layer_with_a_pixel_rounded_gap() {
        let ctx = crate::typography::test_metrics_context(true);
        ctx.set_pixels_per_point(1.75);
        crate::set_glass_popup_filter(&ctx, |painter, _, bounds, opacity, radius| {
            assert_eq!(radius, 0.);
            painter
                .ctx()
                .data_mut(|d| d.insert_temp(Id::new("alpha_layer"), (bounds, opacity)));
        });
        let mut color = Color32::BLUE;
        let mut draw = |time, alpha| {
            frame(
                &ctx,
                &mut color,
                Some(ColorSpace::Hsv),
                time,
                [false, alpha],
                vec![],
            )
            .0
        };
        draw(0., false);
        draw(0.1, true);
        draw(0.116, true);
        let hit = draw(0.166, true);
        let (bounds, opacity) = ctx
            .data(|d| d.get_temp::<(Rect, f32)>(Id::new("alpha_layer")))
            .unwrap();
        assert!((opacity - 0.358).abs() < 0.001);
        // 3 * 46px tracks, two fixed 21px gaps, plus 19px of the 67px section.
        assert_eq!((bounds.top() * 1.75).round(), 180.);
        assert_eq!((bounds.height() * 1.75).round(), 19.);
        assert_eq!((hit.rect.height() * 1.75).round(), 199.);
        assert_eq!((draw(1., true).rect.height() * 1.75).round(), 247.);
    }

    #[test]
    fn hiding_alpha_drops_focus_and_retains_rgb_even_at_zero_opacity() {
        for space in [Some(ColorSpace::Hsv), None] {
            let ctx = Context::default();
            let original = Color32::from_rgb(187, 0, 0);
            let mut color = original;
            let mut draw = |time, alpha, events| {
                let hit = frame(&ctx, &mut color, space, time, [false, alpha], events).0;
                (hit, color)
            };
            let initial = draw(0., true, vec![]).0;
            let click = |x| {
                let pos = pos2(x, initial.rect.bottom() - 13.);
                let button = |pressed| Event::PointerButton {
                    pos,
                    pressed,
                    button: PointerButton::Primary,
                    modifiers: Modifiers::NONE,
                };
                vec![Event::PointerMoved(pos), button(true), button(false)]
            };
            assert_eq!(draw(0.05, true, click(13.)).1, Color32::TRANSPARENT);
            let end = Event::Key {
                key: Key::End,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            };
            assert!(!draw(0.1, false, vec![end]).0.changed());
            assert!(ctx.memory(|m| m.focused().is_none()));
            assert!(!draw(0.116, false, click(247.)).0.changed());
            let (hidden, selected) = draw(1., false, vec![]);
            assert_eq!(hidden.rect.height(), initial.rect.height() - 38.);
            assert_eq!(selected, Color32::TRANSPARENT);
            draw(1.1, true, vec![]);
            draw(1.116, true, vec![]);
            draw(2., true, vec![]);
            assert_eq!(draw(2.1, true, click(247.)).1, original);
        }
    }

    #[test]
    fn remounted_thumb_starts_at_the_opacity_supplied_while_hidden() {
        let ctx = Context::default();
        let draw =
            |time, alpha, mut color| frame(&ctx, &mut color, None, time, [false, alpha], vec![]);
        draw(0., true, Color32::RED);
        draw(0.1, false, Color32::RED);
        draw(0.116, false, Color32::RED);
        draw(1., false, Color32::TRANSPARENT);
        draw(1.1, true, Color32::TRANSPARENT);
        draw(1.116, true, Color32::TRANSPARENT);
        let (hit, out) = draw(2., true, Color32::TRANSPARENT);
        assert!(!hit.changed());
        assert!(out.shapes.iter().any(|s| matches!(&s.shape,
            Shape::Circle(c) if c.stroke.color == Color32::WHITE
                && c.center == hit.rect.left_bottom() + vec2(13., -13.))));
    }

    #[test]
    fn reversal_keeps_velocity_but_remount_and_reduced_motion_snap() {
        let mut motion = Motion::new(0, false);
        motion.sample(1, 0.1, true, 38., true);
        motion.sample(2, 0.116, true, 38., true);
        motion.sample(3, 0.166, false, 38., true);
        let at_turn = motion.height.value;
        motion.sample(3, 0.166, false, 38., true);
        assert_eq!(motion.height.value, at_turn);
        motion.sample(4, 0.17, false, 38., true);
        assert!(motion.height.value > at_turn);
        motion.sample(5, 0.18, false, 38., false);
        assert!(!motion.moving() && motion.height.value == 0.);
        motion.sample(7, 0.2, true, 38., true);
        assert!(!motion.moving() && motion.height.value == 1.);
    }
}
