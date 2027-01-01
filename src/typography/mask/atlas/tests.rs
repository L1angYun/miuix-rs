// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use ab_glyph::{Font, FontRef};

#[test]
fn host_adjusted_faces_require_eguis_glyph_placement() {
    let defs = egui::FontDefinitions::default();
    let mut data = (*defs.font_data["Hack"]).clone();
    assert!(mask_face(&data).is_some());
    data.tweak.scale = 0.9;
    assert!(mask_face(&data).is_none());
    data.tweak = Default::default();
    data.tweak.y_offset_factor = 0.1;
    assert!(mask_face(&data).is_none());
    data.tweak = Default::default();
    data.tweak.y_offset = 1.;
    assert!(mask_face(&data).is_none());
    data.tweak = Default::default();
    data.tweak.baseline_offset_factor = -0.1;
    assert!(mask_face(&data).is_none());
}

#[test]
fn subpixel_carry_preserves_the_signed_position() {
    for (x, expected) in [
        (0., (0., 0)),
        (0.125, (0., 1)),
        (0.7, (0., 3)),
        (0.9, (1., 0)),
        (-0.125, (0., 0)),
        (-0.375, (-1., 3)),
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
fn a_full_atlas_keeps_tiles_used_by_this_pass_and_recycles_afterwards() {
    let ctx = Context::default();
    let font = egui::FontDefinitions::default();
    let face = font.font_data.values().next().unwrap();
    let mut cache = Atlas::default();
    let r = Request::new(&ctx, face, 24., 1);
    let full = [PAGE - 2; 2];
    for index in 0..LIMIT {
        assert_eq!(cache.place(&r, full), Some((index, [1, 1])));
    }
    assert!(cache.place(&r, [1; 2]).is_none());
    cache.finish_pass();
    cache.pages[0].last_use = cache.pass;
    let original = cache.pages[0].image.id();
    let replaced = cache.pages[1].image.id();
    assert_eq!(cache.place(&r, full), Some((1, [1, 1])));
    assert_eq!(original, cache.pages[0].image.id());
    assert_ne!(replaced, cache.pages[1].image.id());
    assert_eq!(cache.pages.len(), LIMIT);
}

#[test]
fn full_hot_pages_skip_scanning_and_retry_without_changing_coverage() {
    let ctx = Context::default();
    let fonts = egui::FontDefinitions::default();
    let face = &fonts.font_data["Hack"];
    let id = FontRef::try_from_slice_and_index(&face.font, face.index)
        .unwrap()
        .glyph_id('8')
        .0;
    let request = || Request::new(&ctx, face, 32. * 1.75, 1);
    let at = || Placement {
        pen: pos2(30., 64.),
        density: 1.75,
        clip: Rect::EVERYTHING,
    };
    let mut atlas = Atlas::default();
    for _ in 0..LIMIT {
        atlas.place(&request(), [PAGE - 2 * PAD; 2]).unwrap();
    }
    for _ in 0..2 {
        let mut r = request();
        assert!(atlas.tile(&mut r, id, 0, at()).is_none());
        assert!(r.rasterizer.is_none());
    }

    // Only page zero can be recycled. The second phase must fit there
    // even though every page is now in use, with no double reservation.
    atlas.finish_pass();
    for page in &mut atlas.pages[1..] {
        page.last_use = atlas.pass;
    }
    let draw = |cache: &mut Atlas, phase, cold| {
        let mut r = request();
        let Some(Lookup::Ready { texture, uv, rect }) = cache.tile(&mut r, id, phase, at()) else {
            panic!("a visible glyph should fit after the pass");
        };
        assert_eq!(r.rasterizer.is_some(), cold);
        let page = &cache.pages[0];
        assert_eq!(page.image.id(), texture);
        (uv, rect, page.pending.last().unwrap().bitmap.clone())
    };
    let mut fresh = Atlas::default();
    for phase in [0, 1] {
        let expected = draw(&mut fresh, phase, true);
        assert_eq!(draw(&mut atlas, phase, true), expected);
        assert_eq!(draw(&mut atlas, phase, false), expected);
    }
    assert_eq!(atlas.pages.len(), LIMIT);
    assert_eq!(atlas.pages[0].pending.len(), 2);
}

#[test]
fn clipping_uses_signed_mesh_bounds_and_preserves_fractional_edges() {
    let at = Placement {
        pen: pos2(6., 10.),
        density: 1.25,
        clip: Rect::from_min_max(pos2(0., 0.), pos2(4., 12.)),
    };
    let rect = at.rect(vec2(-2., -8.), vec2(17., 10.));
    assert!(at.pen.x / at.density > at.clip.right());
    assert!(at.clip.intersects(rect));
    assert_eq!(rect.right(), 4_f32 / 1.25 + 17_f32 / 1.25);
    assert!(rect.right() > 21_f32 / 1.25);
    let touching = Rect::from_min_size(rect.right_center(), vec2(1., 1.));
    assert!(rect.intersects(touching));
}

#[test]
fn cold_tiles_preserve_outline_bounds_and_coverage_at_all_phases() {
    let ctx = Context::default();
    let defs = egui::FontDefinitions::default();
    let face = &defs.font_data["Hack"];
    let font = FontRef::try_from_slice_and_index(&face.font, face.index).unwrap();
    for em in [17., 19.25, 29.75, 34.] {
        let mut cache = Atlas::default();
        let mut request = Request::new(&ctx, face, em, 1);
        let scale = font.height_unscaled() * em / font.units_per_em().unwrap();
        for ch in ['j', 'A', 'g'] {
            let id = font.glyph_id(ch);
            for phase in 0..4 {
                let pos = point(f32::from(phase) * 0.25, 0.);
                let original = font
                    .outline_glyph(id.with_scale_and_position(scale, pos))
                    .unwrap();
                let bb = original.px_bounds();
                let bounds = Rect::from_min_max(pos2(bb.min.x, bb.min.y), pos2(bb.max.x, bb.max.y));
                let (reference, _) = desktop::rasterize(face, &[original], bounds, em, 1).unwrap();
                let at = Placement {
                    pen: Pos2::ZERO,
                    density: 1.,
                    clip: Rect::EVERYTHING,
                };
                let Some(Lookup::Ready { rect, .. }) = cache.tile(&mut request, id.0, phase, at)
                else {
                    panic!("missing {ch} at {em} px phase {phase}");
                };
                assert_eq!(rect, bounds);
                let bitmap = &cache.pages.last().unwrap().pending.last().unwrap().bitmap;
                assert_eq!(bitmap.pixels, reference.pixels);
                assert!(request.font.is_none() && request.rasterizer.is_some());
            }
        }
    }
}

#[test]
fn rebuilding_curved_glyphs_after_expiry_preserves_all_phases() {
    let ctx = Context::default();
    let fonts = egui::FontDefinitions::default();
    let face = &fonts.font_data["Hack"];
    let id = FontRef::try_from_slice_and_index(&face.font, face.index)
        .unwrap()
        .glyph_id('g')
        .0;
    let mut atlas = Atlas::default();
    let mut draw = |cold: bool| {
        let mut tiles = Vec::new();
        for density in [1.25, 1.75] {
            let mut request = Request::new(&ctx, face, 13. * density, 1);
            for phase in 0..4 {
                let at = Placement {
                    pen: pos2(30., 40.),
                    density,
                    clip: Rect::EVERYTHING,
                };
                let Some(Lookup::Ready { texture, rect, .. }) =
                    atlas.tile(&mut request, id, phase, at)
                else {
                    panic!("missing tile for {density}, phase {phase}");
                };
                let page = atlas
                    .pages
                    .iter()
                    .find(|page| page.image.id() == texture)
                    .unwrap();
                let pixels = cold.then(|| page.pending.last().unwrap().bitmap.pixels.clone());
                tiles.push((texture, rect, pixels));
            }
            assert_eq!(request.rasterizer.is_some(), cold);
        }
        atlas.finish_pass();
        if !cold {
            for _ in 0..GRACE_PASSES {
                atlas.finish_pass();
            }
            assert!(atlas.pages.is_empty());
        }
        tiles
    };
    let first = draw(true);
    let cached = draw(false);
    let rebuilt = draw(true);
    for ((old, hit), new) in first.iter().zip(&cached).zip(&rebuilt) {
        assert_eq!((old.0, old.1), (hit.0, hit.1));
        assert_ne!(old.0, new.0);
        assert_eq!(old.1, new.1);
        assert_eq!(old.2, new.2);
    }
}

#[test]
fn hidden_glyphs_neither_allocate_nor_pin_pages() {
    let ctx = Context::default();
    let defs = egui::FontDefinitions::default();
    let face = &defs.font_data["Hack"];
    let font = FontRef::try_from_slice_and_index(&face.font, face.index).unwrap();
    let mut r = Request::new(&ctx, face, 24., 1);
    let mut cache = Atlas::default();
    let at = |x| Placement {
        pen: pos2(x, 20.),
        density: 1.75,
        clip: Rect::from_min_size(Pos2::ZERO, vec2(100., 100.)),
    };
    let mut count = 0;
    for (id, _) in font
        .codepoint_ids()
        .filter(|(id, _)| font.outline(*id).is_some())
        .take(1024)
    {
        assert!(matches!(
            cache.tile(&mut r, id.0, 0, at(-32. * (1024 - count) as f32)),
            Some(Lookup::Outside)
        ));
        count += 1;
    }
    assert_eq!(count, 1024);
    assert!(cache.pages.is_empty());
    assert!(
        cache
            .tile(&mut r, font.glyph_id(' ').0, 0, at(0.))
            .is_none()
    );
    assert!(r.rasterizer.is_none());

    let id = font.glyph_id('A').0;
    let Some(Lookup::Ready { rect, .. }) = cache.tile(&mut r, id, 0, at(174.)) else {
        panic!("the visible edge of A must reach the atlas");
    };
    assert!(rect.left() < 100. && rect.right() > 100.);
    assert!(r.rasterizer.is_some());
    assert_eq!(cache.pages[0].pending.len(), 1);
    cache.finish_pass();
    let mut next = Request::new(&ctx, face, 24., 1);
    assert!(matches!(
        cache.tile(&mut next, id, 0, at(256.)),
        Some(Lookup::Outside)
    ));
    assert_ne!(cache.pages[0].last_use, cache.pass);
    assert!(matches!(
        cache.tile(&mut next, id, 0, at(174.)),
        Some(Lookup::Ready { rect: other, .. }) if other == rect
    ));
    assert_eq!(cache.pages[0].last_use, cache.pass);
    assert!(cache.pages[0].pending.is_empty());
    assert!(next.font.is_none() && next.rasterizer.is_none());
}

#[test]
fn prepared_meshes_require_the_same_face_page_and_visible_range() {
    let ctx = Context::default();
    let _ = ctx.run(Default::default(), |ctx| {
        let line =
            ctx.fonts(|f| f.layout_no_wrap("ABC".into(), egui::FontId::default(), Color32::WHITE));
        let key = Arc::as_ptr(&line) as usize;
        let face = egui::FontDefinitions::default()
            .font_data
            .remove("Hack")
            .unwrap();
        let new_face = Arc::new((*face).clone());
        let weak = Arc::downgrade(&face);
        let mut cache = Atlas::default();
        let full = [PAGE - 2; 2];
        let request = Request::new(ctx, &face, 24., 1);
        cache.place(&request, full).unwrap();
        let mesh = Arc::new(Mesh::with_texture(cache.pages[0].image.id()));
        let clip = Rect::from_min_size(Pos2::ZERO, vec2(20., 20.));
        let prepared = || Prepared {
            source: Arc::downgrade(&line),
            face: weak.clone(),
            baseline: Pos2::ZERO,
            partial_clip: Some(clip),
            mesh: mesh.clone(),
            translated: None,
            color: Color32::WHITE,
            scale: 1.25,
            pass: 0,
        };
        cache.lines.insert(key, prepared());
        cache.finish_pass();
        let reuse = |c: &mut Atlas, font: &Weak<FontData>, at, scissor| {
            let at = Placement {
                pen: at,
                density: 1.25,
                clip: scissor,
            };
            c.reuse(&line, font, Color32::WHITE, at, 1.)
        };
        assert!(reuse(&mut cache, &Arc::downgrade(&new_face), Pos2::ZERO, clip).is_none());
        assert!(reuse(&mut cache, &weak, Pos2::ZERO, Rect::EVERYTHING).is_none());
        assert!(reuse(&mut cache, &weak, pos2(1., 0.), clip).is_none());
        assert_ne!(cache.pages[0].last_use, cache.pass);
        let hit = reuse(&mut cache, &weak, Pos2::ZERO, clip).unwrap();
        assert!(Arc::ptr_eq(&mesh, &hit));
        assert_eq!(cache.pages[0].last_use, cache.pass);
        cache.lines.get_mut(&key).unwrap().partial_clip = None;
        let shifted = reuse(&mut cache, &weak, pos2(1., 0.), Rect::EVERYTHING).unwrap();
        cache.finish_pass();
        let again = reuse(&mut cache, &weak, pos2(1., 0.), clip).unwrap();
        assert!(Arc::ptr_eq(&shifted, &again));
        let held = Arc::downgrade(&shifted);
        drop((shifted, again));
        assert!(reuse(&mut cache, &weak, pos2(0.25, 0.), clip).is_none());

        drop(request);
        drop(face);
        assert!(reuse(&mut cache, &weak, Pos2::ZERO, clip).is_none());
        cache.finish_pass();
        assert!(cache.lines.is_empty());
        assert!(held.upgrade().is_none());

        // Replacing a full page also releases its prepared line immediately.
        cache.lines.insert(
            key,
            Prepared {
                face: Arc::downgrade(&new_face),
                pass: cache.pass,
                ..prepared()
            },
        );
        let next = Request::new(ctx, &new_face, 24., 1);
        for _ in 0..LIMIT {
            cache.place(&next, full).unwrap();
        }
        assert_ne!(cache.pages[0].image.id(), mesh.texture_id);
        assert!(cache.lines.is_empty());
    });
}

fn prepared_quad() -> Prepared {
    let mut mesh = Mesh::with_texture(TextureId::Managed(1));
    mesh.add_rect_with_uv(
        Rect::from_min_size(pos2(-2., 5.) / 1.75, vec2(10., 13.) / 1.75),
        Rect::from_min_size(pos2(0.125, 0.25), vec2(0.5, 0.5)),
        Color32::RED,
    );
    Prepared {
        source: Weak::new(),
        face: Weak::new(),
        baseline: pos2(14.25, 18.),
        partial_clip: None,
        mesh: Arc::new(mesh),
        translated: None,
        color: Color32::RED,
        scale: 1.75,
        pass: 0,
    }
}

#[test]
fn scrolling_reuses_buffers_without_drift_or_mutating_recorded_meshes() {
    let mut line = prepared_quad();
    let original = line.mesh.clone();
    let offset = vec2(3., -9.);
    let captured = line.mesh_at(line.baseline + offset, 1.);
    let mut expected = (*original).clone();
    expected.translate(offset / line.scale);
    assert_eq!(captured.as_ref(), &expected);

    let next = line.mesh_at(line.baseline + vec2(2., 1.), 1.);
    assert!(!Arc::ptr_eq(&captured, &next));
    let buffers = (next.vertices.as_ptr(), next.indices.as_ptr());
    drop(next);
    for n in -128..=128 {
        let delta = vec2(2., n as f32);
        let moved = line.mesh_at(line.baseline + delta, 1.);
        assert_eq!((moved.vertices.as_ptr(), moved.indices.as_ptr()), buffers);
        let mut reference = (*original).clone();
        reference.translate(delta / line.scale);
        assert_eq!(moved.as_ref(), &reference);
    }
    assert_eq!(captured.as_ref(), &expected);
    assert!(Arc::ptr_eq(&line.mesh_at(line.baseline, 1.), &original));
    let mut fading = line.mesh_at(line.baseline + offset, 0.5);
    assert!(Arc::get_mut(&mut fading).is_some());
    assert!(line.translated.is_none());
}

#[test]
fn idle_pool_releases_translations_before_base_meshes_and_pages() {
    use egui::cache::CacheTrait;

    let ctx = Context::default();
    let _ = ctx.run(Default::default(), |ctx| {
        let galley =
            ctx.fonts(|f| f.layout_no_wrap("A".into(), egui::FontId::default(), Color32::WHITE));
        let defs = egui::FontDefinitions::default();
        let mut pool = Pool::default();
        let mut line = prepared_quad();
        line.source = Arc::downgrade(&galley);
        line.face = Arc::downgrade(&defs.font_data["Hack"]);
        let base = Arc::downgrade(&line.mesh);
        let shifted = Arc::downgrade(&line.mesh_at(pos2(14.25, 40.), 1.));
        pool.atlas
            .lock()
            .unwrap()
            .lines
            .insert(Arc::as_ptr(&galley) as usize, line);
        pool.update();
        assert!(shifted.upgrade().is_some());
        pool.update();
        assert!(shifted.upgrade().is_none());
        assert!(base.upgrade().is_some());
        pool.update();
        assert!(base.upgrade().is_none());
        assert_eq!(pool.len(), 1);
    });
}

#[test]
fn invisible_painters_leave_the_atlas_idle() {
    let ctx = Context::default();
    let _ = ctx.run(Default::default(), |ctx| {
        let line =
            ctx.fonts(|f| f.layout_no_wrap("ABC".into(), egui::FontId::default(), Color32::WHITE));
        ctx.memory_mut(|m| m.caches.cache::<Pool>().idle = 1);
        let mut invisible = ctx.debug_painter();
        invisible.set_invisible();
        let mut transparent = ctx.debug_painter();
        transparent.set_opacity(0.);
        let empty = ctx.debug_painter().with_clip_rect(Rect::NOTHING);
        for painter in [invisible, transparent, empty] {
            assert!(paint(&painter, Pos2::ZERO, &line, Color32::WHITE).is_some());
        }
        assert_eq!(ctx.memory_mut(|m| m.caches.cache::<Pool>().idle), 1);
    });
}

#[test]
fn old_density_pages_expire_during_reuse_and_fallback() {
    let ctx = Context::default();
    let fonts = egui::FontDefinitions::default();
    let face = &fonts.font_data["Hack"];
    let id = FontRef::try_from_slice_and_index(&face.font, face.index)
        .unwrap()
        .glyph_id('A')
        .0;
    let draw = |ctx: &Context, density: f32, fill: bool| {
        let mut request = Request::new(ctx, face, 16. * density, 1);
        let pages = shared(ctx);
        let mut atlas = pages.lock().unwrap();
        let at = Placement {
            pen: pos2(32., 48.),
            density,
            clip: Rect::EVERYTHING,
        };
        let Some(Lookup::Ready { texture, .. }) = atlas.tile(&mut request, id, 0, at) else {
            panic!("visible glyph must have a texture")
        };
        if fill {
            // Reserve the remaining rows to model a full page without
            // relying on a particular installed CJK font.
            let shelf = &mut atlas.pages.last_mut().unwrap().shelf;
            let remaining = PAGE - shelf.height - 2 * PAD;
            assert!(shelf.allocate([PAGE - 2 * PAD, remaining]).is_some());
        }
        texture
    };
    let mut ids = Vec::new();
    let initial = ctx.run(Default::default(), |ctx| {
        ids = [1.25, 1.75, 2.]
            .map(|density| draw(ctx, density, true))
            .to_vec();
    });
    for id in &ids {
        assert!(
            initial
                .textures_delta
                .set
                .iter()
                .any(|(t, d)| t == id && d.image.size() == [PAGE; 2])
        );
    }
    for pass in 1..=GRACE_PASSES {
        let out = ctx.run(Default::default(), |ctx| {
            if pass > LINE_PASSES + 2 {
                assert_eq!(draw(ctx, 2., false), ids[2]);
            }
        });
        for old in &ids[..2] {
            assert_eq!(out.textures_delta.free.contains(old), pass == GRACE_PASSES);
        }
        assert!(!out.textures_delta.free.contains(&ids[2]));
        assert!(
            !out.textures_delta
                .set
                .iter()
                .any(|(id, _)| ids.contains(id))
        );
    }
    for pass in 1..=GRACE_PASSES {
        let out = ctx.run(Default::default(), |ctx| {
            // paint_at probes the mesh cache before discovering that the
            // primary face cannot shape the requested script.
            let _atlas = shared(ctx);
            assert!(advances::cached(ctx, face, "\u{7c73}\u{1f642}").is_none());
        });
        assert_eq!(
            out.textures_delta.free.contains(&ids[2]),
            pass == GRACE_PASSES
        );
    }
}

#[test]
fn a_page_uploads_once_then_merges_glyphs_by_shelf_and_expires() {
    let ctx = Context::default();
    let font = egui::FontDefinitions::default();
    let face = font.font_data.values().next().unwrap();
    let append = |colors: &[Color32]| {
        let mut texture = None;
        let out = ctx.run(Default::default(), |ctx| {
            let r = Request::new(ctx, face, 16., 0);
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
    let snapshot = pixels;
    let atlas = shared(&ctx);
    assert!(Arc::ptr_eq(&snapshot, &atlas.lock().unwrap().pages[0].cpu));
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
    assert_eq!(snapshot[(9, 1)], Color32::TRANSPARENT);
    assert_eq!(snapshot[(14, 3)], Color32::TRANSPARENT);
    {
        let atlas = atlas.lock().unwrap();
        let cpu = &atlas.pages[0].cpu;
        assert!(!Arc::ptr_eq(cpu, &snapshot));
        assert_eq!(cpu[(1, 1)], Color32::RED);
        assert_eq!(cpu[(9, 1)], Color32::BLUE);
        assert_eq!(cpu[(14, 3)], Color32::WHITE);
    }
    drop(atlas);
    let mut expired = false;
    for _ in 0..GRACE_PASSES {
        let out = ctx.run(Default::default(), |_| {});
        expired |= out.textures_delta.free.contains(&page);
    }
    assert!(expired);
}

#[test]
fn merged_uploads_stop_at_a_new_shelf_and_keep_the_tallest_glyph() {
    let ctx = Context::default();
    let defs = egui::FontDefinitions::default();
    let face = &defs.font_data["Hack"];
    let append = |tiles: &[([usize; 2], Color32)]| {
        let mut id = TextureId::default();
        let out = ctx.run(Default::default(), |ctx| {
            let request = Request::new(ctx, face, 16., 0);
            let atlas = shared(ctx);
            let mut atlas = atlas.lock().unwrap();
            for &(size, color) in tiles {
                let (page, pos) = atlas.place(&request, size).unwrap();
                assert_eq!(page, 0);
                id = atlas.pages[page].image.id();
                atlas.pages[page].pending.push(Upload {
                    pos,
                    bitmap: ColorImage::filled(size, color),
                });
            }
        });
        out.textures_delta
            .set
            .into_iter()
            .filter_map(|(texture, delta)| (texture == id).then_some(delta))
            .collect::<Vec<_>>()
    };
    let _ = append(&[([2, 2], Color32::RED)]);
    // After 4 padded texels, the next three tiles consume 4 + 6 + 498.
    // The fourth tile starts a new shelf and can be sent unmodified.
    let deltas = append(&[
        ([2, 1], Color32::BLACK),
        ([4, 6], Color32::BLUE),
        ([PAGE - 16, 3], Color32::GREEN),
        ([1, 4], Color32::WHITE),
    ]);
    assert_eq!(deltas.len(), 2);
    assert_eq!(deltas[0].pos, Some([5, 1]));
    let egui::ImageData::Color(strip) = &deltas[0].image;
    assert_eq!(strip.size, [PAGE - 6, 6]);
    assert_eq!(strip[(0, 0)], Color32::BLACK);
    assert_eq!(strip[(0, 1)], Color32::TRANSPARENT);
    assert_eq!(strip[(4, 5)], Color32::BLUE);
    assert_eq!(strip[(PAGE - 7, 2)], Color32::GREEN);
    assert_eq!(deltas[1].pos, Some([1, 9]));
    let egui::ImageData::Color(last) = &deltas[1].image;
    assert_eq!(last.size, [1, 4]);
    assert_eq!(last.pixels, [Color32::WHITE; 4]);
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

#[test]
fn sequential_ink_counts_blanks_and_preserves_aligned_or_partial_runs() {
    let ctx = Context::default();
    let defs = egui::FontDefinitions::default();
    let face = &defs.font_data["Hack"];
    let _ = ctx.run(Default::default(), |ctx| {
        let layout = |text: &str| {
            ctx.fonts(|f| {
                f.layout_no_wrap(text.into(), egui::FontId::monospace(17.), Color32::WHITE)
            })
        };
        let mut line = layout("A A");
        let run = advances::cached(ctx, face, line.text()).unwrap();
        let mut pen = ink_pen(&line, &run, 25.).unwrap();
        let positions: Vec<_> = run.positions.iter().map(|p| pen.place(p)).collect();
        assert_eq!(positions.len(), 3);
        assert_eq!(positions[0], 0.);
        assert!(positions[1] > 0.);
        assert_eq!(positions[2], 2. * positions[1]);

        let line = Arc::make_mut(&mut line);
        for align in [egui::Align::Center, egui::Align::Max] {
            Arc::make_mut(&mut line.job).halign = align;
            assert!(ink_pen(line, &run, 25.).is_none());
        }
        Arc::make_mut(&mut line.job).halign = egui::Align::Min;
        line.elided = true;
        assert!(ink_pen(line, &run, 25.).is_none());

        for text in ["A\nA".to_owned(), "A".repeat(MAX_LINE_GLYPHS + 1)] {
            let line = layout(&text);
            let run = advances::cached(ctx, face, &text).unwrap();
            assert!(ink_pen(&line, &run, 25.).is_none());
        }
    });
}
