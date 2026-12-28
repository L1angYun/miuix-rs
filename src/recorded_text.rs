// SPDX-License-Identifier: GPL-3.0-only

//! Keep frozen egui text valid if the font atlas changes during a transition.

use egui::{
    Context, FontFamily, Shape,
    epaint::{ClippedShape, Fonts, Galley, TextureAtlas, mutex::Mutex},
};
use std::sync::{Arc, Weak};

/// egui replaces the contents of Managed(0) without changing its texture ID
/// on DPI changes and when the atlas fills up. Keep its identity, not the
/// entire old image. MiSans meshes use separately retained texture IDs.
#[derive(Clone, Debug)]
pub(crate) struct RecordedText(Weak<Mutex<TextureAtlas>>);

impl RecordedText {
    pub(crate) fn capture(ctx: &Context) -> Self {
        ctx.fonts(|fonts| Self(Arc::downgrade(&fonts.texture_atlas())))
    }

    /// Call before replaying a previous pass. Ordinary frames only compare
    /// atlas identities. In particular, appending glyphs is not a reset.
    pub(crate) fn refresh(&mut self, ctx: &Context, shapes: &mut Arc<[ClippedShape]>) {
        ctx.fonts(|fonts| {
            let atlas = fonts.texture_atlas();
            if self.0.as_ptr() == Arc::as_ptr(&atlas) {
                return;
            }
            self.0 = Arc::downgrade(&atlas);
            for entry in Arc::make_mut(shapes) {
                refresh_shape(fonts, &mut entry.shape);
            }
        });
    }
}

fn refresh_shape(fonts: &Fonts, shape: &mut Shape) {
    match shape {
        Shape::Vec(children) => {
            for child in children {
                refresh_shape(fonts, child);
            }
        }
        Shape::Text(text) => {
            let mut job = (*text.galley.job).clone();
            // set_fonts may also have unregistered the original named face.
            // egui panics if a layout job requests an absent font family.
            {
                let lock = fonts.lock();
                let families = &lock.fonts.definitions().families;
                for section in &mut job.sections {
                    let family = &mut section.format.font_id.family;
                    if !families.contains_key(family) {
                        if families.contains_key(&FontFamily::Proportional) {
                            *family = FontFamily::Proportional;
                        } else if let Some(other) = families.keys().next() {
                            *family = other.clone();
                        } else {
                            *shape = Shape::Noop;
                            return;
                        }
                    }
                }
            }
            let fresh = fonts.layout_job(job);
            if !copy_texels(Arc::make_mut(&mut text.galley), &fresh) {
                // A changed face can also change which characters are
                // visible (e.g. an ellipsis). Never mix different glyphs.
                let scale = recorded_scale(&text.galley);
                text.galley = fresh;
                if scale != 1. {
                    // Only the new galley needs the recorded scale. The
                    // shape origin and underline are already transformed.
                    let (pos, underline) = (text.pos, text.underline);
                    text.transform(egui::emath::TSTransform::from_scaling(scale));
                    text.pos = pos;
                    text.underline = underline;
                }
            }
        }
        _ => {}
    }
}

// TextShape::transform scales the mesh but leaves glyph metrics and the
// layout job untouched. A quad's height gives the original scale even if
// the new typeface has different line heights, widths or line breaks.
fn recorded_scale(galley: &Galley) -> f32 {
    galley
        .rows
        .iter()
        .find_map(|row| {
            let glyph = row.glyphs.iter().find(|g| !g.uv_rect.is_nothing())?;
            let vertices = row
                .visuals
                .mesh
                .vertices
                .get(row.visuals.glyph_vertex_range.clone())?
                .first_chunk::<4>()?;
            let height = vertices[2].pos.y - vertices[0].pos.y;
            if glyph.uv_rect.size.y > 0. {
                Some(height / glyph.uv_rect.size.y)
            } else {
                None
            }
        })
        .unwrap_or(1.)
}

/// Keep the old line breaks, pre-transformed vertex positions and colors.
/// The tessellator normalizes these texels against the current atlas size.
fn copy_texels(old: &mut Galley, fresh: &Galley) -> bool {
    let mut glyphs = fresh
        .rows
        .iter()
        .flat_map(|row| &row.glyphs)
        .filter(|glyph| !glyph.uv_rect.is_nothing());
    let mut vertices = fresh
        .rows
        .iter()
        .flat_map(|row| &row.visuals.mesh.vertices[row.visuals.glyph_vertex_range.clone()]);
    old.pixels_per_point = fresh.pixels_per_point;
    for placed in &mut old.rows {
        let row = Arc::make_mut(&mut placed.row);
        for glyph in &mut row.glyphs {
            if glyph.uv_rect.is_nothing() {
                continue;
            }
            let Some(next) = glyphs.next().filter(|next| next.chr == glyph.chr) else {
                return false;
            };
            glyph.uv_rect.min = next.uv_rect.min;
            glyph.uv_rect.max = next.uv_rect.max;
        }
        let range = row.visuals.glyph_vertex_range.clone();
        let Some(target) = row.visuals.mesh.vertices.get_mut(range) else {
            return false;
        };
        for vertex in target {
            let Some(next) = vertices.next() else {
                return false;
            };
            vertex.uv = next.uv;
        }
    }
    glyphs.next().is_none() && vertices.next().is_none()
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{
        Color32, FontId, RawInput, Rect, emath::TSTransform, epaint::TextShape, pos2, vec2,
    };

    fn text(entries: &[ClippedShape]) -> &TextShape {
        let Shape::Vec(nested) = &entries[0].shape else {
            panic!()
        };
        let Shape::Text(text) = &nested[0] else {
            panic!()
        };
        text
    }

    #[test]
    fn elided_text_keeps_its_scale_when_a_named_family_is_removed() {
        use egui::{FontDefinitions, text::LayoutJob};

        let ctx = Context::default();
        let mut fonts = FontDefinitions::default();
        let family = FontFamily::Name("temporary mono".into());
        let mono = fonts.families[&FontFamily::Monospace].clone();
        fonts.families.insert(family.clone(), mono);
        ctx.set_fonts(fonts);
        let mut recording = None;
        let _ = ctx.run(RawInput::default(), |ctx| {
            let mut job = LayoutJob::simple(
                "i".repeat(64),
                FontId::new(17., family.clone()),
                Color32::BLUE,
                80.,
            );
            job.wrap.max_rows = 1;
            let galley = ctx.fonts(|fonts| fonts.layout_job(job));
            assert!(galley.elided);
            let count = galley.rows[0].glyphs.len();
            let mut label = TextShape::new(pos2(30., 20.), galley, Color32::BLUE);
            label.underline = egui::Stroke::new(2_f32, Color32::BLUE);
            label.transform(TSTransform::from_scaling(0.8));
            let shapes: Arc<[ClippedShape]> = vec![ClippedShape {
                clip_rect: Rect::EVERYTHING,
                shape: Shape::Vec(vec![Shape::Text(label)]),
            }]
            .into();
            recording = Some((RecordedText::capture(ctx), shapes, count));
        });
        let (mut record, mut shapes, count) = recording.unwrap();
        let before = shapes.clone();
        ctx.set_fonts(FontDefinitions::default());
        let _ = ctx.run(RawInput::default(), |ctx| {
            record.refresh(ctx, &mut shapes);
            let label = text(&shapes);
            let fresh = ctx.fonts(|fonts| fonts.layout_job((*label.galley.job).clone()));
            assert_ne!(label.galley.rows[0].glyphs.len(), count);
            assert_eq!(label.pos, text(&before).pos);
            assert_eq!(label.underline, text(&before).underline);
            assert!((label.galley.size() - fresh.size() * 0.8).length() < 0.001);
        });
    }

    #[test]
    fn atlas_reset_rebinds_texels_without_moving_or_recoloring_frozen_text() {
        let ctx = Context::default();
        let mut recording = None;
        let _ = ctx.run(RawInput::default(), |ctx| {
            let layout = ctx.fonts(|fonts| {
                fonts.layout_no_wrap(
                    "Frozen text".into(),
                    FontId::proportional(17.),
                    Color32::BLUE,
                )
            });
            let mut shape = Shape::Vec(vec![Shape::Text(TextShape::new(
                pos2(11., 17.),
                layout,
                Color32::WHITE,
            ))]);
            shape.transform(TSTransform::new(vec2(12., 9.), 0.8));
            let shapes: Arc<[ClippedShape]> = vec![ClippedShape {
                clip_rect: Rect::EVERYTHING,
                shape,
            }]
            .into();
            recording = Some((RecordedText::capture(ctx), shapes));
        });
        let (mut record, mut shapes) = recording.unwrap();
        let before = shapes.clone();
        ctx.set_pixels_per_point(1.5);
        let _ = ctx.run(
            RawInput {
                max_texture_side: Some(1024),
                ..Default::default()
            },
            |ctx| {
                let old = text(&before);
                let fresh = ctx.fonts(|fonts| fonts.layout_job((*old.galley.job).clone()));
                record.refresh(ctx, &mut shapes);
                let new = text(&shapes);
                assert_eq!(old.pos, new.pos);
                assert_eq!(old.galley.rect, new.galley.rect);
                assert_eq!(new.galley.pixels_per_point, ctx.pixels_per_point());
                assert_ne!(new.galley.pixels_per_point, old.galley.pixels_per_point);
                let vertices = &new.galley.rows[0].visuals.mesh.vertices;
                let original = &old.galley.rows[0].visuals.mesh.vertices;
                let current = &fresh.rows[0].visuals.mesh.vertices;
                assert!(!vertices.is_empty());
                assert!(
                    vertices
                        .iter()
                        .zip(original)
                        .all(|(a, b)| a.pos == b.pos && a.color == b.color)
                );
                assert!(vertices.iter().zip(current).all(|(a, b)| a.uv == b.uv));
                let same = shapes.clone();
                record.refresh(ctx, &mut shapes);
                assert!(Arc::ptr_eq(&same, &shapes));
            },
        );
        // A resize of the atlas also invalidates texels at unchanged DPI.
        let previous = shapes.clone();
        let _ = ctx.run(
            RawInput {
                max_texture_side: Some(2048),
                ..Default::default()
            },
            |ctx| {
                record.refresh(ctx, &mut shapes);
                assert!(!Arc::ptr_eq(&previous, &shapes));
                assert_eq!(text(&previous).galley.rect, text(&shapes).galley.rect);
            },
        );
    }
}
