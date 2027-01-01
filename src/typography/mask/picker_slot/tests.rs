// SPDX-License-Identifier: GPL-3.0-only
use super::super::Run;
use super::*;
use crate::icon::RecordedTextures;
use egui::{CentralPanel, FontDefinitions, FullOutput, ImageData, Shape};

#[test]
fn guarded_patches_match_a_clamped_texture_after_every_resize() {
    // Every 5..=8 dimension maps to the same eight-texel slot. Poison
    // unused space and compute the expected upload by inspecting each texel.
    let sizes = (5..=8).flat_map(|w| (5..=8).map(move |h| [w, h]));
    for first in sizes.clone() {
        for second in sizes.clone() {
            let mut recent = Recent::default();
            let mut slot = ColorImage::filled([8, 8], Color32::RED);
            let mut known = [0, 0];
            for [w, h] in [first, second, first, second] {
                let mut image = ColorImage::filled([w, h], Color32::BLACK);
                image[(w - 1, h - 1)] = Color32::WHITE;
                let size = [(w + 1).min(8), (h + 1).min(8)];
                let mut expected = slot.clone();
                let (mut left, mut top, mut right, mut bottom) = (8, 8, 0, 0);
                for y in 0..size[1] {
                    for x in 0..size[0] {
                        let texel = image[(x.min(w - 1), y.min(h - 1))];
                        expected[(x, y)] = texel;
                        if x >= known[0] || y >= known[1] || slot[(x, y)] != texel {
                            left = left.min(x);
                            top = top.min(y);
                            right = right.max(x + 1);
                            bottom = bottom.max(y + 1);
                        }
                    }
                }
                let delta = recent.patch(TextureId::Managed(1), image, size);
                assert_eq!(delta.is_none(), right == 0);
                if let Some(delta) = delta {
                    assert_eq!(delta.pos, Some([left, top]));
                    let ImageData::Color(patch) = delta.image;
                    assert_eq!(patch.size, [right - left, bottom - top]);
                    for y in top..bottom {
                        for x in left..right {
                            slot[(x, y)] = patch[(x - left, y - top)];
                        }
                    }
                }
                assert_eq!(slot, expected);
                known = size;
            }
        }
    }
}

#[test]
fn a_shrinking_row_can_change_just_the_guard() {
    let mut recent = Recent::default();
    let id = TextureId::Managed(1);
    let mut old = ColorImage::filled([8, 8], Color32::BLACK);
    old[(7, 4)] = Color32::WHITE;
    old[(3, 7)] = Color32::WHITE;
    assert!(recent.patch(id, old, [8, 8]).is_some());
    for (size, pos) in [([7, 8], [7, 4]), ([7, 7], [3, 7])] {
        let mut image = ColorImage::filled(size, Color32::BLACK);
        if size[1] == 8 {
            image[(3, 7)] = Color32::WHITE;
        }
        let delta = recent.patch(id, image, [8, 8]).unwrap();
        assert_eq!(delta.pos, Some(pos));
        let ImageData::Color(patch) = delta.image;
        assert_eq!(patch.size, [1, 1]);
        assert_eq!(patch[(0, 0)], Color32::BLACK);
    }
}

#[test]
fn losing_the_raster_forces_a_complete_patch_even_for_transparent_pixels() {
    let mut recent = Recent::default();
    let image = || ColorImage::filled([64, 64], Color32::TRANSPARENT);
    for i in 1..=CACHE_SIZE + 1 {
        let id = TextureId::Managed(i as u64);
        let delta = recent.patch(id, image(), [64, 64]).unwrap();
        assert_eq!(delta.image.size(), [64, 64]);
    }
    assert_eq!(recent.len(), CACHE_SIZE);
    let id = TextureId::Managed(1);
    assert!(recent.patch(id, image(), [64, 64]).is_some());
    assert!(recent.patch(id, image(), [64, 64]).is_none());
    for _ in 0..16 {
        recent.update();
    }
    assert_eq!(recent.len(), 0);
    assert!(recent.patch(id, image(), [64, 64]).is_some());
}

#[test]
fn only_unrecorded_slots_can_skip_or_crop_a_recycled_upload() {
    let ctx = Context::default();
    let face = FontDefinitions::default().font_data["Hack"].clone();
    let draw = |keys: std::ops::Range<usize>| {
        ctx.run(Default::default(), |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                for key in keys.clone() {
                    let em = 32. + key as f32 * 0.25;
                    let run = Run {
                        face: face.clone(),
                        label: "15",
                        em,
                        half: false,
                        ink: Some(0),
                        origin: pos2(34., 30.),
                        color: Color32::WHITE,
                        cache_id: Id::new("test-picker-slot-deltas"),
                    };
                    assert!(run.paint_at_phase(
                        ui.painter(),
                        0.,
                        None,
                        Some(Use::new(ctx, em)),
                        |_, _| true,
                        |_| {
                            let mut image = ColorImage::filled([56, 41], Color32::BLACK);
                            if key > 2 * CACHE_SIZE {
                                image[(55, 40)] = Color32::WHITE;
                            }
                            Some((image, egui::Vec2::ZERO))
                        }
                    ));
                }
            });
        })
    };
    let ids = |out: &FullOutput| {
        out.shapes
            .iter()
            .filter_map(|s| match &s.shape {
                Shape::Mesh(mesh) => Some(mesh.texture_id),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let first = ids(&draw(0..CACHE_SIZE));
    let n = 2 * CACHE_SIZE;
    let warm = draw(CACHE_SIZE..n);
    assert_eq!(ids(&warm), first);
    let recorded = warm
        .shapes
        .iter()
        .find(|s| s.shape.texture_id() == first[0])
        .unwrap();
    let held = RecordedTextures::capture(&ctx, std::slice::from_ref(recorded));
    let next = draw(n..n + 2);
    assert_eq!(ids(&next), [first[1], first[2]]);
    let patches: Vec<_> = next
        .textures_delta
        .set
        .iter()
        .filter(|(id, _)| first.contains(id))
        .collect();
    assert_eq!(patches.len(), 1);
    let (id, patch) = patches[0];
    assert_eq!(*id, first[2]);
    assert_eq!(patch.pos, Some([55, 40]));
    assert_eq!(patch.image.size(), [2, 2]);
    let ImageData::Color(pixels) = &patch.image;
    assert_eq!(pixels.pixels, [Color32::WHITE; 4]);
    drop(held);
    let released = draw(n + 2..n + 3);
    assert_eq!(ids(&released), [first[0]]);
    assert!(
        released
            .textures_delta
            .set
            .iter()
            .any(|(id, patch)| *id == first[0] && patch.pos == Some([55, 40]))
    );
}
