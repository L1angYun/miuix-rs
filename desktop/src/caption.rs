// SPDX-License-Identifier: GPL-3.0-only

//! Keep the native title strip outside both the page stack and its transforms.
use crate::{Gallery, Result};
use egui::emath::TSTransform;
use egui::{Context, Frame, Id, LayerId, Order, TextureHandle, Ui, UiBuilder};
use miuix::{MIUIX_CAPTION_BAR_HEIGHT, MiuixCaptionBar, Palette, WindowAction, WindowResizeEdge};
use tauri_runtime::ResizeDirection;
use tauri_runtime_wry::{
    WindowMessage,
    tao::{event::WindowEvent, keyboard::Key},
};

/// One cache per owner, including when its popup is the presentation target.
/// Wry allocates a response channel for each native status getter.
#[derive(Clone, Copy)]
pub(super) enum State {
    Native,
    Dirty,
    Fullscreen,
    Windowed { maximized: bool },
}

impl State {
    pub(super) fn new(custom: bool) -> Self {
        if custom { Self::Dirty } else { Self::Native }
    }

    pub(super) fn invalidate(&mut self) -> bool {
        if matches!(self, Self::Native) {
            return false;
        }
        *self = Self::Dirty;
        true
    }

    pub(super) fn observe(&mut self, event: &WindowEvent<'_>, popup: bool) -> bool {
        // Tao updates its maximize flag before forwarding WM_SIZE, including
        // shell shortcuts and resize events with unchanged client dimensions.
        let changed = match event {
            WindowEvent::Focused(_) | WindowEvent::Resumed => true,
            WindowEvent::Resized(_)
            | WindowEvent::Moved(_)
            | WindowEvent::ScaleFactorChanged { .. }
            | WindowEvent::DecorationsClick => !popup,
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } => !event.repeat && matches!(event.logical_key, Key::F11 | Key::Super | Key::Alt),
            _ => false,
        };
        changed && self.invalidate()
    }

    /// None means the OS supplies the caption or the window is fullscreen.
    pub(super) fn maximized_if_visible(&mut self, window: &tauri::Window) -> Result<Option<bool>> {
        self.read(|| window.is_fullscreen(), || window.is_maximized())
    }

    fn read(
        &mut self,
        fullscreen: impl FnOnce() -> tauri::Result<bool>,
        maximized: impl FnOnce() -> tauri::Result<bool>,
    ) -> Result<Option<bool>> {
        if matches!(self, Self::Dirty) {
            *self = if fullscreen()? {
                Self::Fullscreen
            } else {
                Self::Windowed {
                    maximized: maximized()?,
                }
            };
        }
        Ok(match *self {
            Self::Windowed { maximized } => Some(maximized),
            _ => None,
        })
    }
}

pub(super) fn changes_mode(message: &WindowMessage) -> bool {
    #[cfg(target_os = "macos")]
    if matches!(message, WindowMessage::SetSimpleFullscreen(_)) {
        return true;
    }
    matches!(
        message,
        WindowMessage::Maximize
            | WindowMessage::Unmaximize
            | WindowMessage::SetFullscreen(_)
            | WindowMessage::SetFullscreenOnMonitor(_)
    )
}

fn direction(edge: WindowResizeEdge) -> Option<ResizeDirection> {
    use WindowResizeEdge::*;
    Some(match edge {
        None => return Option::None,
        Left => ResizeDirection::West,
        Top => ResizeDirection::North,
        Right => ResizeDirection::East,
        Bottom => ResizeDirection::South,
        TopLeft => ResizeDirection::NorthWest,
        TopRight => ResizeDirection::NorthEast,
        BottomLeft => ResizeDirection::SouthWest,
        BottomRight => ResizeDirection::SouthEast,
    })
}

fn logo(ctx: &Context) -> TextureHandle {
    let id = Id::new("caption-logo");
    if let Some(icon) = ctx.data(|data| data.get_temp::<TextureHandle>(id)) {
        return icon;
    }
    let mut png = png::Decoder::new(&include_bytes!("../icons/icon.png")[..])
        .read_info()
        .expect("embedded PNG");
    let mut pixels = vec![0; png.output_buffer_size()];
    let frame = png.next_frame(&mut pixels).expect("embedded RGBA icon");
    let image = egui::ColorImage::from_rgba_unmultiplied(
        [frame.width as usize, frame.height as usize],
        &pixels[..frame.buffer_size()],
    );
    let icon = ctx.load_texture("caption-logo", image, egui::TextureOptions::LINEAR);
    ctx.data_mut(|data| data.insert_temp(id, icon.clone()));
    icon
}

pub(crate) fn show(ctx: &Context, gallery: &mut Gallery, maximized: bool) -> Option<WindowAction> {
    show_caption(ctx, gallery, maximized, CaptionSpace::install(ctx))
}

#[derive(Clone, Copy)]
struct CaptionSpace {
    layer: LayerId,
    to_screen: TSTransform,
}

impl CaptionSpace {
    fn install(ctx: &Context) -> Self {
        // The caption is a sibling of App in the desktop sample. Use the
        // owner's platform density, even when App has its own density scale.
        let layer = LayerId::new(Order::Middle, Id::new("miuix-window-caption"));
        let to_screen = TSTransform::from_scaling(ctx.zoom_factor().recip());
        ctx.set_transform_layer(layer, to_screen);
        Self { layer, to_screen }
    }

    // A WM_SIZE and a button press can arrive before the next layout. The
    // previous caption widgets are in platform points, anchored at the right.
    // Translate those hits only. The new layout already uses the new width.
    fn align_press(self, ctx: &Context, screen: egui::Rect, pos: egui::Pos2) -> bool {
        if !screen.contains(pos) {
            return false;
        }
        let old_width = ctx.input(|i| {
            (i.screen_rect.width() * i.pixels_per_point).round()
                / i.viewport().native_pixels_per_point.unwrap_or(1.)
        });
        let shift = screen.width() - old_width * self.to_screen.scaling;
        // When the window grows, the new left portion is also draggable.
        // Keep it over the start of the previous title instead of a gap.
        let dx = shift.min(pos.x - screen.left());
        if dx == 0. {
            return false;
        }
        let mut hit = self.to_screen;
        hit.translation.x = dx;
        ctx.set_transform_layer(self.layer, hit);
        true
    }
}

fn show_caption(
    ctx: &Context,
    gallery: &mut Gallery,
    maximized: bool,
    space: CaptionSpace,
) -> Option<WindowAction> {
    let ppp = ctx.pixels_per_point();
    let native = ctx.native_pixels_per_point().unwrap_or(1.);
    let strip = egui::TopBottomPanel::top("title-space")
        .frame(Frame::NONE)
        .exact_height((MIUIX_CAPTION_BAR_HEIGHT * native).round() / ppp)
        .show(ctx, |_| {})
        .response
        .rect;
    gallery.show(ctx);
    let strip = space.to_screen.inverse() * strip;
    let mut ui = Ui::new(
        ctx.clone(),
        space.layer.id,
        UiBuilder::new().layer_id(space.layer).max_rect(strip),
    );
    ui.set_clip_rect(strip);
    let colors = Palette::of(&ui);
    let logo = logo(ctx);
    MiuixCaptionBar::new()
        .height(strip.height())
        .maximized(maximized)
        .color(colors.surface)
        .dark(colors.dark)
        .content_color(colors.on_surface)
        .show(&mut ui, |ui| {
            ui.spacing_mut().item_spacing.x = 8.;
            ui.add_space(8.);
            ui.image((logo.id(), egui::Vec2::splat(18.)));
            ui.label(egui::RichText::new("Miuix").size(14.));
        })
        .and_then(|bar| bar.action)
}

fn caption_frame(
    ctx: &Context,
    mut raw: egui::RawInput,
    gallery: &mut Gallery,
    maximized: bool,
) -> (
    egui::FullOutput,
    Option<ResizeDirection>,
    Option<WindowAction>,
) {
    // Hit testing in Context::run uses the previous frame's widget rects.
    // Commit the new transform before the first press at a changed zoom.
    let space = CaptionSpace::install(ctx);
    let border = if maximized {
        0.
    } else {
        5. * space.to_screen.scaling
    };
    let mut resize = None;
    let mut press = None;
    // The system owns a press on a resize grip. Never also send it to a
    // caption control, navigation gesture or the page immediately beneath it.
    if let Some(screen) = raw.screen_rect {
        raw.events.retain(|event| {
            if let egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                ..
            } = event
            {
                if let Some(dir) = direction(WindowResizeEdge::hit_test(screen, *pos, border)) {
                    resize = Some(dir);
                    return false;
                }
                press = Some((screen, *pos));
            }
            true
        });
    }
    let shifted = press.is_some_and(|(screen, pos)| space.align_press(ctx, screen, pos));
    let mut action = None;
    let output = ctx.run(raw, |ctx| {
        if shifted {
            ctx.set_transform_layer(space.layer, space.to_screen);
        }
        action = show_caption(ctx, gallery, maximized, space).or(action);
        let cursor = ctx.input(|i| {
            i.pointer.hover_pos().and_then(|pos| {
                WindowResizeEdge::hit_test(i.screen_rect(), pos, border).cursor_icon()
            })
        });
        if let Some(cursor) = cursor {
            ctx.set_cursor_icon(cursor);
        }
    });
    (output, resize, action)
}

/// Native operations run once per frame, outside egui's repeatable layout pass.
pub(super) fn render(
    window: &tauri::Window,
    ctx: &Context,
    raw: egui::RawInput,
    gallery: &mut Gallery,
    state: &mut State,
) -> Result<egui::FullOutput> {
    let Some(maximized) = state.maximized_if_visible(window)? else {
        return Ok(ctx.run(raw, |ctx| gallery.show(ctx)));
    };
    let (output, resize, action) = caption_frame(ctx, raw, gallery, maximized);
    // Wry handles commands issued on the event thread synchronously. They
    // need not pass through Host::on_event before the next egui pass.
    if resize.is_some() || action.is_some() {
        state.invalidate();
    }
    if let Some(direction) = resize {
        window.start_resize_dragging(direction)?;
    } else if let Some(action) = action {
        match action {
            WindowAction::Minimize => window.minimize()?,
            WindowAction::Maximize => window.maximize()?,
            WindowAction::Restore => window.unmaximize()?,
            WindowAction::Close => window.close()?,
            WindowAction::Drag => window.start_dragging()?,
        }
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, PointerButton, Pos2, RawInput, Rect, pos2, vec2};

    #[test]
    fn native_getters_are_cached_per_owner_and_not_per_egui_pass() {
        let calls = std::cell::Cell::new(0);
        let read = |state: &mut State, fullscreen, maximized| {
            state
                .read(
                    || {
                        calls.set(calls.get() + 1);
                        Ok(fullscreen)
                    },
                    || {
                        calls.set(calls.get() + 1);
                        Ok(maximized)
                    },
                )
                .unwrap()
        };
        let mut main = State::new(true);
        let mut child = State::new(true);
        let mut native = State::new(false);
        assert_eq!(read(&mut main, false, false), Some(false));
        assert_eq!(read(&mut child, false, true), Some(true));
        assert_eq!(calls.get(), 4);
        let mut size = tauri::PhysicalSize::new(840, 1680);
        for _ in 0..120 {
            assert!(!main.observe(&WindowEvent::Resized(size), true));
            assert_eq!(read(&mut main, false, false), Some(false));
            assert_eq!(read(&mut child, false, true), Some(true));
            assert!(!native.observe(&WindowEvent::Focused(true), false));
            assert_eq!(read(&mut native, false, false), None);
        }
        assert_eq!(calls.get(), 4);
        assert!(main.observe(
            &WindowEvent::ScaleFactorChanged {
                scale_factor: 2.,
                new_inner_size: &mut size,
            },
            false,
        ));
        assert_eq!(read(&mut main, true, false), None);
        assert_eq!(read(&mut main, true, false), None);
        assert_eq!(read(&mut child, false, true), Some(true));
        assert_eq!(calls.get(), 5, "fullscreen never needs a maximize getter");
        // Several signals before the next draw require only one refresh.
        assert!(main.observe(&WindowEvent::Focused(false), false));
        assert!(main.observe(&WindowEvent::Focused(true), false));
        assert_eq!(read(&mut main, false, true), Some(true));
        assert_eq!(calls.get(), 7);
    }

    #[test]
    fn mode_messages_cover_both_directions_and_monitor_fullscreen() {
        for message in [
            WindowMessage::Maximize,
            WindowMessage::Unmaximize,
            WindowMessage::SetFullscreen(true),
            WindowMessage::SetFullscreen(false),
            WindowMessage::SetFullscreenOnMonitor(tauri::PhysicalPosition::new(-1., 0.)),
        ] {
            assert!(changes_mode(&message));
        }
        assert!(!changes_mode(&WindowMessage::RequestRedraw));
    }

    #[test]
    fn same_size_system_resize_refreshes_the_double_click_action() {
        let mut state = State::new(true);
        let size = tauri::PhysicalSize::new(600, 800);
        for (maximized, expected) in [
            (false, WindowAction::Maximize),
            (true, WindowAction::Restore),
            (false, WindowAction::Maximize),
        ] {
            assert!(state.observe(&WindowEvent::Resized(size), false));
            let ctx = Context::default();
            let mut ui = Gallery::new(&ctx, false);
            let screen =
                Rect::from_min_size(Pos2::ZERO, vec2(size.width as f32, size.height as f32));
            let pos = pos2(screen.center().x, MIUIX_CAPTION_BAR_HEIGHT / 2.);
            let mut frame = |click: bool| {
                let maximized = state.read(|| Ok(false), || Ok(maximized)).unwrap().unwrap();
                let mut raw = RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                };
                raw.events.push(Event::PointerMoved(pos));
                if click {
                    for pressed in [true, false] {
                        raw.events.push(Event::PointerButton {
                            pos,
                            pressed,
                            button: PointerButton::Primary,
                            modifiers: Modifiers::NONE,
                        });
                    }
                }
                let mut action = None;
                let _ = ctx.run(raw, |ctx| {
                    action = show(ctx, &mut ui, maximized).or(action);
                });
                action
            };
            assert_eq!(frame(false), None);
            assert_eq!(frame(true), None);
            assert_eq!(frame(true), Some(expected));
        }
    }

    #[test]
    fn resize_edges_keep_their_native_compass_direction() {
        use ResizeDirection as D;
        use WindowResizeEdge as E;
        for (edge, expected) in [
            (E::Left, D::West),
            (E::Top, D::North),
            (E::Right, D::East),
            (E::Bottom, D::South),
            (E::TopLeft, D::NorthWest),
            (E::BottomLeft, D::SouthWest),
            (E::TopRight, D::NorthEast),
            (E::BottomRight, D::SouthEast),
        ] {
            assert_eq!(direction(edge), Some(expected));
        }
        assert!(direction(E::None).is_none());
    }

    struct Owner {
        ctx: Context,
        gallery: Gallery,
        input: crate::Input,
        width: f32,
    }

    impl Owner {
        fn new() -> Self {
            let ctx = Context::default();
            Self {
                gallery: Gallery::new(&ctx, false),
                ctx,
                input: crate::Input::default(),
                width: 600.,
            }
        }

        fn frame(
            &mut self,
            native: f32,
            zoom: f32,
            maximized: bool,
            pointer: Option<(f32, bool)>,
        ) -> (Option<ResizeDirection>, Option<WindowAction>) {
            let size = [
                (self.width * native).round() as u32,
                (840. * native).round() as u32,
            ];
            let time = self.ctx.cumulative_frame_nr() as f64 / 60.;
            let mut raw = self.input.take_zoomed(&self.ctx, size, native, time, zoom);
            if let Some((from_right, pressed)) = pointer {
                let pos = pos2(self.width - from_right, 16.) / zoom;
                raw.events.extend([
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ]);
            }
            let (out, resize, action) = caption_frame(&self.ctx, raw, &mut self.gallery, maximized);
            let strip =
                egui::containers::panel::PanelState::load(&self.ctx, Id::new("title-space"))
                    .unwrap()
                    .rect;
            assert_eq!(out.pixels_per_point, native * zoom);
            assert!((strip.bottom() * out.pixels_per_point - (32. * native).round()).abs() < 0.05);
            // Check the transformed paint output, not just the panel reservation.
            let icon = logo(&self.ctx).id();
            let painted = out
                .shapes
                .iter()
                .find(|s| s.shape.texture_id() == icon)
                .unwrap();
            let width = painted.shape.visual_bounding_rect().width() * out.pixels_per_point;
            assert!((width - 18. * native).abs() < 0.05);
            let layer = LayerId::new(Order::Middle, Id::new("miuix-window-caption"));
            assert_eq!(
                self.ctx
                    .layer_transform_to_global(layer)
                    .unwrap_or_default()
                    .translation,
                egui::Vec2::ZERO,
                "input translation must not move painting or the next pass"
            );
            (resize, action)
        }
    }

    #[test]
    fn first_press_after_client_width_and_dpi_change_tracks_the_right_edge() {
        let mut owner = Owner::new();
        owner.frame(1.25, 0.8, false, None);
        // x=526 used to be maximize. x=528 used to be close.
        for (width, dpi, zoom, from_right, expected) in [
            (550., 1.5, 1.1, 24., WindowAction::Close),
            (600., 1.25, 0.8, 72., WindowAction::Maximize),
            (840., 1.25, 0.8, 116., WindowAction::Minimize),
        ] {
            owner.width = width;
            assert_eq!(
                owner.frame(dpi, zoom, false, Some((from_right, true))),
                (None, None)
            );
            assert_eq!(
                owner.frame(dpi, zoom, false, Some((from_right, false))),
                (None, Some(expected))
            );
        }
    }

    #[test]
    fn growing_the_caption_keeps_the_first_title_drag_on_the_left() {
        let mut owner = Owner::new();
        owner.frame(1.25, 1., false, None);
        owner.width = 840.;
        assert_eq!(
            owner.frame(1.5, 1., false, Some((808., true))),
            (None, None)
        );
        let time = owner.ctx.cumulative_frame_nr() as f64 / 60.;
        let mut raw = owner
            .input
            .take_zoomed(&owner.ctx, [1260, 1260], 1.5, time, 1.);
        raw.events.push(Event::PointerMoved(pos2(72., 16.)));
        let (_, resize, action) = caption_frame(&owner.ctx, raw, &mut owner.gallery, false);
        assert_eq!((resize, action), (None, Some(WindowAction::Drag)));
    }

    #[test]
    fn caption_tracks_each_owner_dpi_and_ignores_app_zoom_on_the_first_press() {
        let mut main = Owner::new();
        let mut child = Owner::new();
        main.frame(1.25, 1., false, None);
        child.frame(1.5, 1., true, None);
        // The close button always occupies the last 46 native points.
        let idle = (None, None);
        assert_eq!(main.frame(1.25, 0.8, false, Some((41., true))), idle);
        assert_eq!(child.frame(1.5, 1.1, true, Some((49., true))), idle);
        assert_eq!(
            main.frame(1.25, 0.8, false, Some((41., false))),
            (None, Some(WindowAction::Close))
        );
        assert_eq!(
            child.frame(1.5, 1.1, true, Some((49., false))),
            (None, Some(WindowAction::Restore))
        );
        // Moving to a fractional DPI and resetting zoom in one frame
        // must remove the old transform and round the strip to 42 pixels.
        assert_eq!(main.frame(1.3, 1., false, Some((44., true))), idle);
        assert_eq!(
            main.frame(1.3, 1., false, Some((44., false))),
            (None, Some(WindowAction::Close))
        );
    }

    #[test]
    fn resize_grip_uses_native_points_and_disappears_while_maximized() {
        let mut owner = Owner::new();
        owner.frame(2., 0.8, false, None);
        assert_eq!(
            owner.frame(2., 0.8, false, Some((4.5, true))),
            (Some(ResizeDirection::East), None)
        );
        owner.frame(2., 0.8, false, Some((4.5, false)));
        assert_eq!(owner.frame(2., 0.8, true, Some((4.5, true))), (None, None));
        assert_eq!(
            owner.frame(2., 0.8, true, Some((4.5, false))),
            (None, Some(WindowAction::Close))
        );
    }

    #[test]
    fn caption_keeps_its_own_hit_targets_over_a_destination() {
        let ctx = Context::default();
        let mut ui = Gallery::new(&ctx, true);
        let mut demo = crate::demo::Demo::new(0, true, false);
        demo.routes.open("Slider").unwrap();
        ui.demo = Some(demo);
        let mut frame = |down: Option<bool>| {
            let mut action = None;
            let pos = pos2(397., 16.);
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420., 840.))),
                events: down.map_or_else(Vec::new, |pressed| {
                    vec![
                        Event::PointerMoved(pos),
                        Event::PointerButton {
                            pos,
                            button: PointerButton::Primary,
                            pressed,
                            modifiers: Modifiers::NONE,
                        },
                    ]
                }),
                ..Default::default()
            };
            let _ = ctx.run(raw, |ctx| {
                action = show(ctx, &mut ui, false).or(action);
            });
            action
        };
        assert_eq!(frame(None), None);
        assert_eq!(frame(None), None);
        assert_eq!(frame(Some(true)), None);
        assert_eq!(frame(Some(false)), Some(WindowAction::Close));
    }
}
