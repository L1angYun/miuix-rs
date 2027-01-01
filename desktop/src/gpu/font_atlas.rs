// SPDX-License-Identifier: GPL-3.0-only

use egui::{TextureId, TexturesDelta, epaint::ImageDelta};

// Context::run appends uploads from discarded layout passes. All uploads run
// before the first draw, so a later complete atlas supersedes its older writes
// even when there are no retired textures. Keep later patches in order.
pub(super) fn prune(delta: &mut TexturesDelta) {
    if delta.set.len() < 2 {
        return;
    }
    let atlas = TextureId::default();
    let Some(first) = delta.set.iter().position(|(id, _)| *id == atlas) else {
        return;
    };
    let Some(offset) = delta.set[first + 1..]
        .iter()
        .rposition(|(id, image)| *id == atlas && image.pos.is_none())
    else {
        return;
    };
    let last_full = first + 1 + offset;
    let mut index = 0;
    delta.set.retain(|(id, _)| {
        let keep = index >= last_full || *id != atlas;
        index += 1;
        keep
    });
}

// A full ImageDelta normally allocates a new wgpu texture and bind group.
// When the backing dimensions match, upload every texel to the existing
// allocation instead. egui-wgpu also handles sampler changes on this path.
pub(super) fn reuse(renderer: &egui_wgpu::Renderer, id: TextureId, image: &mut ImageDelta) {
    if id == TextureId::default()
        && image.pos.is_none()
        && let Some(slot) = renderer.texture(&id)
        && slot.options.is_some()
        && let Some(texture) = &slot.texture
        && image.image.size() == [texture.width() as usize, texture.height() as usize]
    {
        image.pos = Some([0, 0]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gpu::{Gpu, Result, prune_retired_uploads};
    use egui::{Color32, ColorImage, Pos2, Rect, TextureOptions, pos2, vec2};

    #[test]
    fn discarded_layout_before_atlas_growth_needs_one_upload() {
        let ctx = egui::Context::default();
        let mut out = ctx.run(Default::default(), |ctx| {
            if ctx.current_pass_index() == 0 {
                ctx.request_discard("remeasure a long list");
            } else {
                // Cross the real atlas growth threshold without depending on
                // installed fonts or a particular set of glyph metrics.
                let atlas = ctx.fonts(|fonts| fonts.texture_atlas());
                let mut atlas = atlas.lock();
                let height = atlas.size()[1];
                let _ = atlas.allocate((1, height));
            }
        });
        assert_eq!(out.platform_output.num_completed_passes, 2);
        let delta = &mut out.textures_delta;
        assert!(delta.free.is_empty());
        let atlas = TextureId::default();
        assert_eq!(delta.set.len(), 2);
        assert!(
            delta
                .set
                .iter()
                .all(|(id, d)| *id == atlas && d.pos.is_none())
        );
        assert!(delta.set[0].1.image.height() < delta.set[1].1.image.height());
        let newest = delta.set[1].clone();
        prune_retired_uploads(delta, &[]);
        assert!(delta.set == [newest]);
    }

    #[test]
    fn only_atlas_writes_before_the_last_full_copy_are_removed() {
        let atlas = TextureId::default();
        let other = TextureId::Managed(7);
        let user = TextureId::User(0);
        let image = |side| ColorImage::filled([side, side], Color32::WHITE);
        let full = |n| ImageDelta::full(image(n), TextureOptions::LINEAR);
        let patch = |x| ImageDelta::partial([x, 0], image(1), TextureOptions::NEAREST);
        let mut delta = TexturesDelta::default();
        delta.set.extend([
            (other, full(2)),
            (atlas, patch(0)),
            (atlas, full(2)),
            (user, full(1)),
            (atlas, patch(1)),
            (atlas, full(4)),
            (other, patch(1)),
            (atlas, patch(3)),
            (atlas, patch(0)),
        ]);
        delta.free.push(TextureId::Managed(8));
        let expected = [0_usize, 3, 5, 6, 7, 8].map(|i| delta.set[i].clone());
        prune_retired_uploads(&mut delta, &[]);
        assert!(delta.set == expected);
        assert_eq!(delta.free, [TextureId::Managed(8)]);
        prune_retired_uploads(&mut delta, &[]);
        assert!(delta.set == expected);
    }

    #[test]
    #[ignore = "requires a wgpu adapter"]
    fn same_size_atlas_reuses_storage_and_replaces_pixels() -> Result<()> {
        let mut gpu = pollster::block_on(Gpu::new(None))?;
        let ctx = egui::Context::default();
        let atlas = TextureId::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(8., 8.));
        let mut previous = None;
        for (size, color, options) in [
            ([4, 4], Color32::RED, TextureOptions::LINEAR),
            ([4, 4], Color32::GREEN, TextureOptions::LINEAR),
            ([4, 4], Color32::BLUE, TextureOptions::NEAREST),
            ([4, 8], Color32::RED, TextureOptions::LINEAR),
            ([8, 4], Color32::GREEN, TextureOptions::LINEAR),
        ] {
            let mut output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| {
                    let uv = Rect::from_min_max(pos2(0.5, 0.5), pos2(1., 1.));
                    ctx.layer_painter(egui::LayerId::background()).image(
                        atlas,
                        screen,
                        uv,
                        Color32::WHITE,
                    );
                },
            );
            let mut image = ColorImage::filled(size, color);
            image.pixels[0] = Color32::WHITE;
            output.textures_delta.set = vec![(atlas, ImageDelta::full(image, options))];
            let bytes = gpu.readback([8, 8], &ctx, output)?;
            assert_eq!(bytes.len(), 8 * 8 * 4);
            assert!(
                bytes
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .all(|p| *p == color.to_array())
            );
            let slot = gpu.renderer.texture(&atlas).unwrap();
            let texture = slot.texture.as_ref().unwrap();
            assert_eq!(slot.options, Some(options));
            if let Some((old_size, old_texture)) = previous {
                assert_eq!(*texture == old_texture, old_size == size);
            }
            previous = Some((size, texture.clone()));
        }
        Ok(())
    }
}
