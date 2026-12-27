// SPDX-License-Identifier: GPL-3.0-only

//! Keep the native title strip outside both the page stack and its transforms.
use crate::{Gallery, Result};
use egui::{Context, Frame, Id, LayerId, Order, TextureHandle, Ui, UiBuilder};
use miuix::{MIUIX_CAPTION_BAR_HEIGHT, MiuixCaptionBar, Palette, WindowAction, WindowResizeEdge};
use tauri_runtime::ResizeDirection;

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
    let strip = egui::TopBottomPanel::top("title-space")
        .frame(Frame::NONE)
        .exact_height(MIUIX_CAPTION_BAR_HEIGHT)
        .show(ctx, |_| {})
        .response
        .rect;
    gallery.show(ctx);
    let id = Id::new("miuix-window-caption");
    let mut ui = Ui::new(
        ctx.clone(),
        id,
        UiBuilder::new()
            .layer_id(LayerId::new(Order::Middle, id))
            .max_rect(strip),
    );
    ui.set_clip_rect(strip);
    let colors = Palette::of(&ui);
    let logo = logo(ctx);
    MiuixCaptionBar::new()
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

/// Native operations run once per frame, outside egui's repeatable layout pass.
pub(super) fn render(
    window: &tauri::Window,
    ctx: &Context,
    mut raw: egui::RawInput,
    gallery: &mut Gallery,
    custom_caption: bool,
) -> Result<egui::FullOutput> {
    if !custom_caption || window.is_fullscreen()? {
        return Ok(ctx.run(raw, |ctx| gallery.show(ctx)));
    }
    let maximized = window.is_maximized()?;
    let border = if maximized { 0. } else { 5. };
    let mut resize = None;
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
                && let Some(dir) = direction(WindowResizeEdge::hit_test(screen, *pos, border))
            {
                resize = Some(dir);
                return false;
            }
            true
        });
    }
    let mut action = None;
    let output = ctx.run(raw, |ctx| {
        action = show(ctx, gallery, maximized).or(action);
        let cursor = ctx.input(|i| {
            i.pointer.hover_pos().and_then(|pos| {
                WindowResizeEdge::hit_test(i.screen_rect(), pos, border).cursor_icon()
            })
        });
        if let Some(cursor) = cursor {
            ctx.set_cursor_icon(cursor);
        }
    });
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
