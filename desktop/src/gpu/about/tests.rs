// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::gpu::{Gpu, Result};
use egui::{CentralPanel, Context, Frame, RawInput, UiBuilder, ViewportId, vec2};

fn render(
    gpu: &mut Gpu,
    ctx: &Context,
    [w, h]: [u32; 2],
    scale: f32,
    time: f64,
    mut draw: impl FnMut(&mut Ui),
) -> Result<Vec<u8>> {
    let mut input = RawInput {
        screen_rect: Some(Rect::from_min_size(
            Pos2::ZERO,
            vec2(w as f32, h as f32) / scale,
        )),
        time: Some(time),
        ..Default::default()
    };
    input
        .viewports
        .get_mut(&ViewportId::ROOT)
        .unwrap()
        .native_pixels_per_point = Some(scale);
    let output = ctx.run(input, |ctx| {
        CentralPanel::default()
            .frame(Frame::NONE.fill(Color32::BLACK))
            .show(ctx, |ui| draw(ui));
    });
    gpu.readback([w, h], ctx, output)
}

fn pixel(bytes: &[u8], width: usize, x: usize, y: usize) -> [u8; 3] {
    let offset = (y * width + x) * 4;
    bytes[offset..offset + 3].try_into().unwrap()
}

fn field(color: [f32; 4]) -> Background {
    Background {
        time: 0.05,
        center: 0.4,
        height: 0.8,
        saturation: 0.,
        light: 0.,
        points: [[0.5, 0.5, 100., 0.]; 4],
        colors: [color; 4],
    }
}

const RED: [f32; 4] = [1., 0., 0., 1.];
const BLUE: [f32; 4] = [0., 0., 1., 1.];

#[test]
#[ignore = "requires a wgpu adapter"]
fn blur_captures_the_animated_background_before_later_foreground() -> Result<()> {
    let mut gpu = pollster::block_on(Gpu::new(None))?;
    let ctx = Context::default();
    let uv = Rect::from_min_max(Pos2::ZERO, pos2(1., 1.));
    for (frame, color) in [RED, BLUE, RED].into_iter().enumerate() {
        let bytes = render(&mut gpu, &ctx, [97, 81], 1., frame as f64, |ui| {
            let rect = ui.max_rect();
            assert!(field(color).paint(ui, rect, 1., None));
            ui.painter()
                .image(crate::gpu::NAV_BLUR, rect, uv, Color32::WHITE);
            ui.painter().rect_filled(
                Rect::from_min_max(pos2(49., 0.), rect.max),
                0.,
                Color32::GREEN,
            );
        })?;
        let [red, green, blue] = pixel(&bytes, 97, 47, 40);
        assert!(green < 8, "foreground leaked into blur");
        if color == RED {
            assert!(red > 240 && blue < 8);
        } else {
            assert!(blue > 240 && red < 8);
        }
        assert_eq!(pixel(&bytes, 97, 52, 40), [0, 255, 0]);
    }
    Ok(())
}

#[test]
#[ignore = "requires a wgpu adapter"]
fn foreground_card_captures_os3_and_can_pause_switch_to_os2_and_resume() -> Result<()> {
    use crate::settings::about::effect::{Clock, Field};
    let mut gpu = pollster::block_on(Gpu::new(None))?;
    let ctx = Context::default();
    miuix::Colors::fixed(false).apply(&ctx);
    let mut effects = crate::effects::Effects::default();
    let preview = render(&mut gpu, &ctx, [360, 320], 1., 0., |ui| {
        effects.show(ui, "Foreground Blur");
    })?;
    assert_eq!(gpu.about.panels.len(), 1);
    assert_eq!(gpu.about.panels[0].request.size, [360, 280]);
    let mut clock = Clock::default();
    let mut card = |t, os3, playing| {
        render(&mut gpu, &ctx, [360, 320], 1., t, |ui| {
            let rect = Rect::from_min_size(Pos2::ZERO, vec2(360., 280.));
            let phase = clock.sample(ui, playing, true, os3);
            Field::new(os3, false, false, true, rect.size(), phase).paint_card(
                ui,
                rect,
                miuix::Colors::of(ui).surface,
            );
        })
    };
    let first = card(0., true, true)?;
    assert_eq!(pixel(&first, 360, 0, 0), [0, 0, 0]);
    assert_eq!(&preview[..90 * 360 * 4], &first[..90 * 360 * 4]);
    assert_ne!(
        &preview[100 * 360 * 4..180 * 360 * 4],
        &first[100 * 360 * 4..180 * 360 * 4]
    );
    let moved = card(0.6, true, true)?;
    assert_ne!(first, moved);
    assert_eq!(moved, card(1.6, true, false)?);
    let os2 = card(1.6, false, false)?;
    assert_ne!(os2, moved);
    assert_eq!(os2, card(6.6, false, true)?);
    assert_ne!(os2, card(7.6, false, true)?);
    assert_eq!(gpu.about.panels.len(), 1);
    Ok(())
}

#[test]
#[ignore = "requires a wgpu adapter"]
fn os3_real_page_matches_physical_pixel_reference_in_both_themes() -> Result<()> {
    let mut gpu = pollster::block_on(Gpu::new(None))?;
    for dark in [false, true] {
        let ctx = Context::default();
        miuix::Colors::fixed(dark).apply(&ctx);
        let mut settings = crate::settings::Settings::new(dark);
        settings.set_about_inset(44.);
        settings.sub = 2;
        let mut page = |t| {
            render(&mut gpu, &ctx, [720, 1563], 1.75, t, |ui| {
                settings.show(ui);
            })
        };
        page(0.)?;
        let bytes = page(0.05)?;
        assert_eq!(gpu.about.panels.len(), 1);
        let r = gpu.about.panels[0].request;
        assert_eq!(r.size, [720, 1563]);
        assert_eq!(r.params[0][2], 0.05);
        // Independent f32 evaluation of OS3BgFrag.kt at pixel centers in
        // the gap between the top bar and logo, composited over Surface.
        for (x, y, light, night) in [
            (11, 180, [240, 219, 246], [8, 26, 79]),
            (326, 181, [233, 212, 245], [10, 31, 96]),
            (602, 201, [239, 225, 252], [26, 31, 93]),
            (621, 220, [244, 229, 255], [32, 34, 98]),
            (275, 207, [233, 209, 239], [7, 28, 91]),
        ] {
            let expected = if dark { night } else { light };
            let actual = pixel(&bytes, 720, x, y);
            assert!(
                actual
                    .iter()
                    .zip(expected)
                    .all(|(&a, b)| a.abs_diff(b) <= 2),
                "dark={dark} ({x},{y}) {actual:?} expected {expected:?}"
            );
        }
    }
    Ok(())
}

#[test]
#[ignore = "requires a wgpu adapter"]
fn simultaneous_panels_preserve_local_noise_clipping_opacity_and_retire_independently() -> Result<()>
{
    let mut gpu = pollster::block_on(Gpu::new(None))?;
    let ctx = Context::default();
    let size = [173, 85];
    let draw = |gpu: &mut Gpu, step| {
        render(gpu, &ctx, size, 1.75, step as f64, |ui| {
            let density = ui.pixels_per_point();
            let at = |x, y| pos2(x, y) / density;
            let second_w = if step >= 3 { 13. } else { 55. };
            for (key, x, w) in [(1, 8., 55.), (2, 92., second_w)] {
                if step >= 4 || (key == 1 && step >= 2) {
                    continue;
                }
                let rect = Rect::from_min_max(at(x, 11.), at(x + w, 72.));
                let mut child = ui.new_child(UiBuilder::new().id_salt(key).max_rect(rect));
                let clip =
                    Rect::from_min_max(at(if key == 1 { x } else { x + 7. }, 11.), at(x + w, 72.));
                child.shrink_clip_rect(clip);
                let other = step > 0 && key == 2;
                assert!(field(if other { BLUE } else { RED }).paint(
                    &child,
                    rect,
                    if other { 0.5 } else { 1. },
                    None,
                ));
            }
        })
    };
    let initial = draw(&mut gpu, 0)?;
    let ids: Vec<_> = gpu.about.panels.iter().map(|p| p.texture).collect();
    assert_eq!(ids.len(), 2);
    assert_ne!(ids[0], ids[1]);
    assert_eq!(pixel(&initial, 173, 94, 15), [0; 3]);
    for x in 8..54 {
        assert_eq!(
            pixel(&initial, 173, 8 + x, 15),
            pixel(&initial, 173, 92 + x, 15)
        );
    }
    let changed = draw(&mut gpu, 1)?;
    assert!(pixel(&changed, 173, 18, 15)[0] >= 244);
    let [r, g, b] = pixel(&changed, 173, 102, 15);
    assert!(r < 4 && g < 4 && (122..=129).contains(&b));
    assert_eq!(gpu.about.panels[1].texture, ids[1]);
    let single = draw(&mut gpu, 2)?;
    assert_eq!(pixel(&single, 173, 18, 15), [0; 3]);
    assert_eq!(pixel(&single, 173, 102, 15), [r, g, b]);
    assert!(gpu.renderer.texture(&ids[0]).is_none());
    assert_eq!(gpu.about.panels.len(), 1);
    assert_eq!(gpu.about.panels[0].texture, ids[1]);
    let resized = draw(&mut gpu, 3)?;
    assert!(pixel(&resized, 173, 101, 33)[2] > 120);
    assert_eq!(pixel(&resized, 173, 108, 33), [0; 3]);
    let last = gpu.about.panels[0].texture;
    assert_eq!(gpu.about.panels[0].request.size, [13, 61]);
    assert_ne!(ids[1], last);
    assert!(gpu.renderer.texture(&ids[1]).is_none());
    draw(&mut gpu, 4)?;
    assert!(gpu.about.panels.is_empty());
    assert!(gpu.renderer.texture(&last).is_none());
    Ok(())
}

#[test]
#[ignore = "requires a wgpu adapter"]
fn tiny_viewports_and_nested_navigation_captures_use_the_current_frame() -> Result<()> {
    let mut gpu = pollster::block_on(Gpu::new(None))?;
    let ctx = Context::default();
    for (i, size) in [[1, 1], [2, 3], [35, 29], [35, 29], [1, 1]]
        .into_iter()
        .enumerate()
    {
        let bytes = render(&mut gpu, &ctx, size, 1., i as f64, |ui| {
            let rect = ui.max_rect();
            let slot = ui.painter().add(Shape::Noop);
            // Deliberately use the same UI id for two requests.
            assert!(field(RED).paint(ui, rect, 1., None));
            assert!(field(BLUE).paint(ui, rect, 0.5, None));
            if i == 3 {
                crate::gpu::nav_filter(
                    ui.painter(),
                    slot,
                    &[pos2(3., 4.), pos2(27., 4.), pos2(27., 21.), pos2(3., 21.)],
                    1.,
                );
            }
        })?;
        assert_eq!(gpu.about.panels.len(), 2);
        let [w, h] = size.map(|v| v as usize);
        let [r, g, b] = pixel(&bytes, w, w / 2, h / 2);
        assert!(r > 110 && b > 110 && g < 9, "size={size:?} {r} {g} {b}");
        if i == 3 {
            assert_eq!(pixel(&bytes, w, 0, 0), [0; 3]);
        }
    }
    Ok(())
}
