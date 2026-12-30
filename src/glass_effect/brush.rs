// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from GlassOverlays.kt (Apache-2.0).

//! Reuse immutable rings for each visible outline. The backdrop, tints,
//! content and animated stroke callback are still resolved on every paint.

use super::{EdgeBlendMode, EdgeStroke, GlassRim, GlassShadow, GlassShape, lighting};
use egui::{Color32, Mesh, Pos2, Rect, Ui, cache::ComputerMut, mutex::Mutex};
use std::{
    hash::{Hash, Hasher},
    sync::{Arc, OnceLock},
};

#[derive(Clone, Copy)]
struct Outline {
    rect: Rect,
    radii: [f32; 4],
    extension: f32,
    density: f32,
}

impl Hash for Outline {
    fn hash<H: Hasher>(&self, state: &mut H) {
        // egui meshes have absolute positions. Include subpixel translation
        // and resolve logical corners before looking up the outline.
        [
            self.rect.left(),
            self.rect.top(),
            self.rect.right(),
            self.rect.bottom(),
            self.extension,
            self.density,
        ]
        .map(f32::to_bits)
        .hash(state);
        self.radii.map(f32::to_bits).hash(state);
    }
}

struct Cached<T> {
    style: T,
    alpha: f32,
    mesh: Arc<Mesh>,
}

#[derive(PartialEq)]
struct Edge {
    stroke: Option<EdgeStroke>,
    rim: Option<(GlassRim, Color32)>,
}

pub(super) struct Brushes {
    outline: Outline,
    path: OnceLock<Vec<Pos2>>,
    shadow: Mutex<Option<Cached<GlassShadow>>>,
    additive: Mutex<Option<Cached<Edge>>>,
    source_over: Mutex<Option<Cached<Edge>>>,
}

#[derive(Default)]
struct Builder;

impl ComputerMut<Outline, Arc<Brushes>> for Builder {
    fn compute(&mut self, outline: Outline) -> Arc<Brushes> {
        // Build the contour and rings outside the egui memory lock.
        Arc::new(Brushes {
            outline,
            path: OnceLock::new(),
            shadow: Mutex::default(),
            additive: Mutex::default(),
            source_over: Mutex::default(),
        })
    }
}

impl Brushes {
    pub(super) fn get(ui: &Ui, rect: Rect, shape: GlassShape, rtl: bool) -> Arc<Self> {
        let outline = Outline {
            rect,
            radii: shape.radii(rect.size(), rtl),
            extension: shape.extension,
            density: ui.pixels_per_point(),
        };
        crate::presented::get::<_, Builder, _>(ui.ctx(), outline)
    }

    pub(super) fn path(&self) -> &[Pos2] {
        let o = self.outline;
        self.path.get_or_init(|| {
            crate::geometry::squircle_points_with_corners(o.rect, o.radii, o.extension)
        })
    }

    pub(super) fn shadow(&self, style: GlassShadow, alpha: f32) -> Option<Arc<Mesh>> {
        let mut slot = self.shadow.lock();
        if let Some(old) = slot.as_mut()
            && old.style == style
        {
            if old.alpha != alpha {
                style.recolor(Arc::make_mut(&mut old.mesh), alpha);
                old.alpha = alpha;
            }
            return Some(old.mesh.clone());
        }
        let mesh = style.mesh(self.path(), self.outline.density, alpha);
        if mesh.vertices.is_empty() {
            return None;
        }
        let mesh = Arc::new(mesh);
        *slot = Some(Cached {
            style,
            alpha,
            mesh: mesh.clone(),
        });
        Some(mesh)
    }

    pub(super) fn edge(
        &self,
        alpha: f32,
        stroke: Option<EdgeStroke>,
        rim: Option<(GlassRim, Color32)>,
        blend: EdgeBlendMode,
    ) -> Option<Arc<Mesh>> {
        let path = self.path();
        if path.len() < 3 {
            return None;
        }
        let style = Edge { stroke, rim };
        // A SrcOver stroke is followed by a separate additive rim. Neither
        // should evict the other. Overbright channels need alpha before
        // saturation, so changing alpha always evaluates lighting afresh.
        let mut slot = match blend {
            EdgeBlendMode::Plus => self.additive.lock(),
            EdgeBlendMode::SrcOver => self.source_over.lock(),
        };
        if let Some(old) = slot.as_ref()
            && old.style == style
            && old.alpha == alpha
        {
            return Some(old.mesh.clone());
        }
        let o = self.outline;
        let mut mesh = lighting(path, o.rect, o.density, alpha, stroke, rim);
        if mesh.vertices.is_empty() {
            return None;
        }
        blend.apply_to_stroke(&mut mesh);
        let mesh = Arc::new(mesh);
        *slot = Some(Cached {
            style,
            alpha,
            mesh: mesh.clone(),
        });
        Some(mesh)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{GlassEffect, GlassStyle, glass_effect::GlassTarget, glass_shadow};
    use egui::{CentralPanel, Context, Frame, RawInput, Shape, TextureId, pos2, vec2};

    fn rect() -> Rect {
        Rect::from_min_size(pos2(24.25, 36.), vec2(108., 56.))
    }

    fn frame(ctx: &Context, density: f32, rtl: bool, texture: u64) -> Vec<Arc<Mesh>> {
        let shape = GlassShape::corners(2., 4., 7., 8.);
        let mut style = GlassStyle::default();
        style.background.un_shade = 0.;
        let stroke = EdgeStroke::big(true);
        let shadow = GlassShadow::HIGH;
        let texture = TextureId::User(texture);
        let mut input = RawInput::default();
        input
            .viewports
            .entry(input.viewport_id)
            .or_default()
            .native_pixels_per_point = Some(density);
        let mut read = false;
        let out = ctx.run(input, |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                let slot = ui.painter().add(Shape::Noop);
                GlassEffect::new()
                    .style(style)
                    .shape(shape)
                    .alpha(0.49)
                    .backdrop_texture(texture)
                    .stroke_blend_mode(EdgeBlendMode::SrcOver)
                    .stroke_with(|| {
                        read = true;
                        Some(stroke)
                    })
                    .decorate(ui, rect(), slot, GlassTarget::Bar(Some(shadow), rtl));
            });
        });
        assert!(read);
        let mut meshes = Vec::new();
        for entry in out.shapes {
            match entry.shape {
                Shape::Vec(body) => {
                    let [Shape::Mesh(shadow), Shape::Mesh(face)] = body.as_slice() else {
                        panic!("expected a shadow and the live backdrop");
                    };
                    assert_eq!(face.texture_id, texture);
                    meshes.push(shadow.clone());
                }
                Shape::Mesh(mesh) => meshes.push(mesh),
                _ => {}
            }
        }
        let path = shape.contour(rect(), rtl);
        assert_eq!(meshes.len(), 3);
        assert_eq!(*meshes[0], shadow.mesh(&path, density, 0.49));
        let mut expected = lighting(&path, rect(), density, 0.49, Some(stroke), None);
        EdgeBlendMode::SrcOver.apply_to_stroke(&mut expected);
        assert_eq!(*meshes[1], expected);
        let rim = Some((style.into(), style.inner.tint));
        assert_eq!(
            *meshes[2],
            lighting(&path, rect(), density, 0.49, None, rim)
        );
        meshes
    }

    #[test]
    fn bar_retains_three_distinct_rings_but_refreshes_the_backdrop_and_callback() {
        let ctx = Context::default();
        let a = frame(&ctx, 1., false, 1);
        let b = frame(&ctx, 1., false, 2);
        assert!(a.iter().zip(&b).all(|(x, y)| Arc::ptr_eq(x, y)));
        let rtl = frame(&ctx, 1., true, 2);
        let scaled = frame(&ctx, 1.75, true, 2);
        assert!(rtl.iter().zip(&b).all(|(x, y)| !Arc::ptr_eq(x, y)));
        assert!(rtl.iter().zip(&scaled).all(|(x, y)| !Arc::ptr_eq(x, y)));
        let _ = ctx.run(Default::default(), |_| {});
        let next = frame(&ctx, 1.75, true, 2);
        assert!(
            scaled
                .iter()
                .zip(&next)
                .all(|(x, y)| !Arc::ptr_eq(x, y) && x == y)
        );
    }

    #[test]
    fn standalone_layers_reuse_their_own_slots_and_keep_fades_exact() {
        let shape = GlassShape::new(12.);
        let shadow = GlassShadow::REGULAR;
        let mut style = GlassStyle::default();
        style.background.un_shade = 0.;
        let stroke = EdgeStroke::big(false);
        let r = rect();
        let out = Context::default().run(Default::default(), |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                let draw = |r, opacity, color| {
                    glass_shadow(ui, r, shape, shadow, opacity);
                    shape.draw_glass_edge(ui, r, stroke, style, color, 1.);
                };
                draw(r, 1., Color32::WHITE);
                draw(r.translate(vec2(0.125, 0.)), 1., Color32::WHITE);
                draw(r, 0.43, Color32::WHITE);
                draw(r, 0.43, Color32::BLACK);
            });
        });
        let meshes = out
            .shapes
            .into_iter()
            .filter_map(|entry| match entry.shape {
                Shape::Mesh(mesh) => Some(mesh),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(meshes.len(), 8);
        let path = shape.contour(r, false);
        assert_eq!(*meshes[0], shadow.mesh(&path, 1., 1.));
        assert_ne!(meshes[0].calc_bounds(), meshes[2].calc_bounds());
        assert_eq!(*meshes[4], shadow.mesh(&path, 1., 0.43));
        assert!(Arc::ptr_eq(&meshes[1], &meshes[5]));
        assert!(Arc::ptr_eq(&meshes[4], &meshes[6]));
        assert!(!Arc::ptr_eq(&meshes[5], &meshes[7]));
        assert_eq!(
            *meshes[7],
            lighting(
                &path,
                r,
                1.,
                1.,
                Some(stroke),
                Some((style.into(), Color32::BLACK))
            )
        );
    }
}
