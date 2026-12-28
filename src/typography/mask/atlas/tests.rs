// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn subpixel_carry_preserves_the_signed_position() {
    for (x, expected) in [
        (0., (0., 0)),
        (0.125, (0., 1)),
        (0.7, (0., 3)),
        (0.9, (1., 0)),
        (-1.25, (-2., 3)),
        (-0.75, (-1., 1)),
    ] {
        assert_eq!(quarter(x), expected);
    }
}

#[test]
fn shelves_keep_empty_texels_and_do_not_advance_after_failure() {
    let mut shelf = Shelf::default();
    assert_eq!(shelf.allocate([usize::MAX, 4]), None);
    assert_eq!(shelf.allocate([10, 11]), Some([1, 1]));
    assert_eq!(shelf.allocate([13, 12]), Some([13, 1]));
    assert_eq!(shelf.allocate([PAGE - 2, PAGE - 2]), None);
    assert_eq!(shelf.allocate([1, 8]), Some([28, 1]));
    assert_eq!(shelf.allocate([PAGE - 2, PAGE - 16]), Some([1, 15]));
    assert_eq!(shelf.allocate([1, 1]), None);
}

#[test]
fn a_full_atlas_keeps_tiles_used_by_this_frame_and_recycles_afterwards() {
    let ctx = Context::default();
    let font = egui::FontDefinitions::default();
    let face = font.font_data.values().next().unwrap();
    let mut cache = Atlas::default();
    let mut r = Request {
        manager: ctx.tex_manager(),
        face,
        epoch: 0,
        em: 24.,
        ink: 1,
    };
    let full = [PAGE - 2; 2];
    for index in 0..LIMIT {
        assert_eq!(cache.place(&r, full), Some((index, [1, 1])));
    }
    assert!(cache.place(&r, [1; 2]).is_none());
    r.epoch = 5;
    cache.pages[0].last_use = 5;
    let original = cache.pages[0].image.id();
    let replaced = cache.pages[1].image.id();
    assert_eq!(cache.place(&r, full), Some((1, [1, 1])));
    assert_eq!(original, cache.pages[0].image.id());
    assert_ne!(replaced, cache.pages[1].image.id());
    assert_eq!(cache.pages.len(), LIMIT);
}

#[test]
fn a_page_uploads_once_then_merges_glyphs_by_shelf_and_expires() {
    let ctx = Context::default();
    let font = egui::FontDefinitions::default();
    let face = font.font_data.values().next().unwrap();
    let append = |colors: &[Color32]| {
        let mut texture = None;
        let out = ctx.run(Default::default(), |ctx| {
            let r = Request {
                manager: ctx.tex_manager(),
                face,
                epoch: ctx.cumulative_frame_nr(),
                em: 16.,
                ink: 0,
            };
            let shared = shared(ctx);
            let mut atlas = shared.lock().unwrap();
            for &color in colors {
                let (i, pos) = atlas.place(&r, [2, 3]).unwrap();
                let p = &mut atlas.pages[i];
                texture = Some(p.image.id());
                p.pending.push(Upload {
                    pos,
                    bitmap: ColorImage::filled([2, 3], color),
                });
            }
        });
        let id = texture.unwrap();
        let mut sent = out
            .textures_delta
            .set
            .into_iter()
            .filter_map(|(texture, delta)| (id == texture).then_some(delta));
        let delta = sent.next().unwrap();
        assert!(sent.next().is_none());
        (id, delta)
    };
    let (page, delta) = append(&[Color32::RED, Color32::GREEN]);
    assert_eq!(delta.pos, None);
    assert_eq!(delta.image.size(), [PAGE; 2]);
    let egui::ImageData::Color(pixels) = delta.image;
    assert_eq!(pixels[(1, 1)], Color32::RED);
    assert_eq!(pixels[(4, 2)], Color32::TRANSPARENT);
    assert_eq!(pixels[(5, 3)], Color32::GREEN);
    let blank = ctx.run(Default::default(), |_| {});
    assert!(!blank.textures_delta.free.contains(&page));
    let (next, delta) = append(&[Color32::BLUE, Color32::WHITE]);
    assert_eq!(page, next);
    assert_eq!(delta.pos, Some([9, 1]));
    assert_eq!(delta.image.size(), [6, 3]);
    let egui::ImageData::Color(pixels) = delta.image;
    assert_eq!(pixels[(0, 0)], Color32::BLUE);
    assert_eq!(pixels[(2, 1)], Color32::TRANSPARENT);
    assert_eq!(pixels[(5, 2)], Color32::WHITE);
    let mut expired = false;
    for _ in 0..GRACE_PASSES {
        let out = ctx.run(Default::default(), |_| {});
        expired |= out.textures_delta.free.contains(&page);
    }
    assert!(expired);
}

#[test]
fn clipped_single_line_shapes_only_the_visible_glyphs() {
    use egui::{
        FontId,
        text::{LayoutJob, TextWrapping},
    };
    let ctx = Context::default();
    let _ = ctx.run(Default::default(), |ctx| {
        let mut job = LayoutJob::simple_singleline(
            "Hello hidden tail".into(),
            FontId::proportional(17.),
            Color32::WHITE,
        );
        job.wrap = TextWrapping::truncate_at_width(58.);
        job.halign = egui::Align::Center;
        let line = ctx.fonts(|f| f.layout_job(job.clone()));
        assert!(line.elided);
        let shown = displayed_text(&line).unwrap();
        assert!(shown.starts_with('H') && shown.ends_with('…'));
        assert!(!shown.contains("tail"));
        assert_eq!(shown.chars().count(), line.rows[0].glyphs.len());
        job.wrap = TextWrapping::default();
        let whole = ctx.fonts(|f| f.layout_job(job));
        assert!(matches!(
            displayed_text(&whole),
            Some(std::borrow::Cow::Borrowed("Hello hidden tail"))
        ));
    });
}

#[test]
fn centered_and_trailing_alignment_keep_the_fractional_start() {
    use egui::Align;
    assert_eq!(anchor_x(45.5, 21.25, Align::Min), 21.);
    for (align, width, expected) in [
        (Align::Center, 49.5, (20., 3)),
        (Align::Max, 24.25, (21., 1)),
    ] {
        let x = anchor_x(45.5, 21.25, align);
        let (whole, phase) = quarter(x - x.round() - width * align.to_factor());
        assert_eq!((x.round() + whole, phase), expected);
    }
}
