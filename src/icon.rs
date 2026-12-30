// Copyright 2025, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of miuix-ui's basic/Icon.kt (Apache-2.0).

//! Non-interactive Miuix icons with optional image descriptions.

#[cfg(test)]
use crate::Palette;
use crate::{
    Symbol,
    symbols::{SymbolRef, VariableSymbol, painter::VariableSymbolPainter},
};
use egui::{
    Color32, ColorImage, Context, Painter, Rect, Response, Sense, Shape, TextureHandle, TextureId,
    TextureOptions, Ui, Vec2, Widget, WidgetInfo, WidgetType, cache::ComputerMut,
    epaint::ClippedShape, load::SizedTexture, vec2,
};
use std::sync::{Arc, OnceLock};

const DEFAULT_SIZE: f32 = 24.0;
type Draw<'a> = Box<dyn FnOnce(&Painter, Rect, Option<Color32>) + 'a>;

enum Source<'a> {
    Symbol(SymbolRef<'a>),
    SymbolBox(SymbolRef<'a>),
    Retained(&'a VariableSymbolPainter<'a>),
    Bitmap(&'a ColorImage),
    Texture(SizedTexture),
    Painter(Option<Vec2>, Draw<'a>),
}

enum DrawValue<'a, T> {
    Default,
    Fixed(T),
    Dynamic(Box<dyn FnOnce() -> T + 'a>),
}

impl<T> DrawValue<'_, T> {
    fn resolve(self, default: impl FnOnce() -> T) -> T {
        match self {
            Self::Default => default(),
            Self::Fixed(value) => value,
            Self::Dynamic(produce) => produce(),
        }
    }
}

/// An image centered in its allocated bounds, preserving its aspect ratio.
/// By default the icon inherits the local content color. Use `.tint(None)`
/// for native colors and omit the description for a purely decorative icon.
///
/// ```
/// # fn example(ui: &mut egui::Ui) {
/// use miuix::{Icon, Symbol};
/// ui.add(Icon::new(Symbol::Search).content_description("Search").size(28.0));
/// ui.add(Icon::new(Symbol::FavoritesFill).tint(None));
/// # }
/// ```
#[must_use = "Add the icon with ui.add(...) or ui.place(...)"]
pub struct Icon<'a> {
    source: Source<'a>,
    description: Option<&'a str>,
    tint: DrawValue<'a, Option<Color32>>,
    size: Option<Vec2>,
    weight: DrawValue<'a, f32>,
}

impl Symbol {
    /// Draw this symbol in a 24-point square using its native color, or black
    /// for a monochrome symbol. The outline fits the box at the current weight.
    /// Use [Icon::new] for intrinsic-width layout and inherited content color.
    ///
    /// ```
    /// # fn example(ui: &mut egui::Ui) {
    /// ui.add(miuix::Symbol::FavoritesFill.widget().size(28.0));
    /// # }
    /// ```
    pub fn widget<'a>(self) -> Icon<'a> {
        Icon::with_source(Source::SymbolBox(SymbolRef::Catalog(self))).tint(None)
    }
}

impl VariableSymbol {
    /// A square, native-color icon with the same sizing as [Symbol::widget].
    pub fn widget(&self) -> Icon<'_> {
        Icon::with_source(Source::SymbolBox(SymbolRef::Custom(self))).tint(None)
    }
}

impl<'a> Icon<'a> {
    fn with_source(source: Source<'a>) -> Self {
        Self {
            source,
            description: None,
            tint: DrawValue::Default,
            size: None,
            weight: DrawValue::Default,
        }
    }

    /// A variable symbol with an intrinsic height of 24 points.
    pub fn new(symbol: Symbol) -> Self {
        Self::with_source(Source::Symbol(SymbolRef::Catalog(symbol)))
    }

    /// Borrow a decoded symbol with a fixed intrinsic aspect ratio across weights.
    pub fn from_variable(symbol: &'a VariableSymbol) -> Self {
        Self::with_source(Source::Symbol(SymbolRef::Custom(symbol)))
    }

    pub(crate) fn from_retained(painter: &'a VariableSymbolPainter<'a>) -> Self {
        Self::with_source(Source::Retained(painter))
    }

    /// A bitmap measured in physical pixels. Tinting uses the source alpha
    /// as a mask, so even a black silhouette takes the full tint color.
    pub fn from_bitmap(bitmap: &'a ColorImage) -> Self {
        Self::with_source(Source::Bitmap(bitmap))
    }

    /// An existing egui texture, supplied as `&TextureHandle` or a pair of
    /// `(TextureId, size_in_texels)`. The caller keeps the texture alive.
    /// egui multiplies texture colors by the tint. Supply a white alpha mask
    /// for exact recoloring or use [Self::from_bitmap] for colored sources.
    pub fn from_texture(texture: impl Into<SizedTexture>) -> Self {
        Self::with_source(Source::Texture(texture.into()))
    }

    /// A custom vector painter. Its optional intrinsic size is in points.
    /// The callback receives the clipped painter, centered fitted bounds,
    /// and either the resolved tint or `None` to preserve native colors.
    pub fn from_painter(
        intrinsic_size: Option<Vec2>,
        paint: impl FnOnce(&Painter, Rect, Option<Color32>) + 'a,
    ) -> Self {
        Self::with_source(Source::Painter(intrinsic_size, Box::new(paint)))
    }

    /// Describe a meaningful image to accessibility services.
    pub fn content_description(mut self, description: &'a str) -> Self {
        self.description = Some(description);
        self
    }

    /// Request a square layout box in points.
    pub fn size(self, side: f32) -> Self {
        self.exact_size(Vec2::splat(side))
    }

    /// Request a rectangular layout box. The source fits without cropping.
    pub fn exact_size(mut self, size: Vec2) -> Self {
        if size.is_finite() {
            self.size = Some(size.max(Vec2::ZERO));
        }
        self
    }

    /// Set a weight on the symbol's axis (150–700 by default). Other sources ignore it.
    pub fn weight(mut self, weight: f32) -> Self {
        self.weight = DrawValue::Fixed(weight);
        self
    }

    /// Read a continuous weight only when a visible symbol is painted.
    pub fn weight_with(mut self, weight: impl FnOnce() -> f32 + 'a) -> Self {
        self.weight = DrawValue::Dynamic(Box::new(weight));
        self
    }

    /// Replace the inherited color. Pass `None` to paint native colors.
    pub fn tint(mut self, color: impl Into<Option<Color32>>) -> Self {
        self.tint = DrawValue::Fixed(color.into());
        self
    }

    /// Sample an animated color only when the icon is painted. A producer
    /// returning `None` selects native colors for that frame.
    pub fn tint_with<C: Into<Option<Color32>>>(mut self, color: impl FnOnce() -> C + 'a) -> Self {
        self.tint = DrawValue::Dynamic(Box::new(move || color().into()));
        self
    }

    fn intrinsic_size(&self, pixels_per_point: f32) -> Option<Vec2> {
        let size = match &self.source {
            Source::Symbol(s) => vec2(DEFAULT_SIZE * s.width_ratio(), DEFAULT_SIZE),
            Source::SymbolBox(_) => return None,
            Source::Retained(painter) => painter.intrinsic_size(),
            Source::Texture(t) => t.size / pixels_per_point,
            Source::Bitmap(b) => vec2(b.size[0] as f32, b.size[1] as f32) / pixels_per_point,
            Source::Painter(size, _) => (*size)?,
        };
        (size.is_finite() && size.min_elem() > 0.0).then_some(size)
    }
}

fn fit(source: Vec2, bounds: Vec2) -> Vec2 {
    source * (bounds / source).min_elem()
}

impl Widget for Icon<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let intrinsic = self.intrinsic_size(ui.pixels_per_point());
        let available = ui.available_size().max(Vec2::ZERO);
        let size = match (self.size, intrinsic) {
            (Some(size), _) => size.min(available),
            (None, Some(size)) => fit(size, size.min(available)),
            (None, None) => Vec2::splat(DEFAULT_SIZE).min(available),
        };
        let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
        if let Some(description) = self.description {
            response.widget_info(|| {
                WidgetInfo::labeled(WidgetType::Image, response.enabled(), description)
            });
        }
        if !rect.is_positive() || !ui.is_rect_visible(rect) {
            return response;
        }
        let bounds = intrinsic.map_or(rect, |size| {
            Rect::from_center_size(rect.center(), fit(size, rect.size()))
        });
        let painter = ui.painter_at(rect);
        if !bounds.is_finite() || !bounds.is_positive() || !bounds.intersects(painter.clip_rect()) {
            return response;
        }
        // Standalone Symbol samples weight before tint in the same draw pass.
        // Keep retained painters lazy when their alpha suppresses drawing.
        let weight = match (&self.source, self.weight) {
            (Source::SymbolBox(_), DrawValue::Dynamic(read)) => DrawValue::Fixed(read()),
            (_, weight) => weight,
        };
        let tint = self.tint.resolve(|| Some(crate::text::content_color(ui)));
        let draw_texture = |id| {
            painter.image(
                id,
                bounds,
                Rect::from_min_size(egui::Pos2::ZERO, Vec2::splat(1.0)),
                tint.unwrap_or(Color32::WHITE),
            );
        };
        match self.source {
            Source::Retained(source) => {
                // Keep fractional fits and ink overhang identical to Icon::new.
                // A custom callback would receive a clipped, already fitted box.
                if ui.painter().is_visible()
                    && let Some(color) = source.color(tint)
                {
                    source.symbol.paint_in_box(
                        ui.painter(),
                        rect,
                        color,
                        weight.resolve(|| source.weight()),
                        true,
                    );
                }
            }
            Source::Symbol(symbol) | Source::SymbolBox(symbol) => {
                symbol.paint_in_box(
                    ui.painter(),
                    rect,
                    tint.or_else(|| symbol.default_color())
                        .unwrap_or(Color32::BLACK),
                    weight.resolve(|| symbol.metrics().default_weight),
                    intrinsic.is_some(),
                );
            }
            Source::Texture(texture) => draw_texture(texture.id),
            Source::Bitmap(bitmap) => {
                if let Some(id) = bitmap_texture(ui, bitmap, tint.is_some()) {
                    draw_texture(id);
                }
            }
            Source::Painter(_, draw) => draw(&painter, bounds, tint),
        }
        response
    }
}

// Retain one upload per visible bitmap and mask mode. FrameCache evicts
// unused handles. Upload outside the memory lock to avoid re-entering egui.
type Slot = Arc<OnceLock<TextureHandle>>;
#[derive(Default)]
struct BitmapSlots;
impl ComputerMut<([usize; 2], &[Color32], bool), Slot> for BitmapSlots {
    fn compute(&mut self, _: ([usize; 2], &[Color32], bool)) -> Slot {
        Slot::default()
    }
}

fn bitmap_texture(ui: &Ui, bitmap: &ColorImage, mask: bool) -> Option<TextureId> {
    let [w, h] = bitmap.size;
    if w == 0
        || h == 0
        || w.max(h) > ui.input(|i| i.max_texture_side)
        || w.checked_mul(h)? != bitmap.pixels.len()
    {
        return None;
    }
    let slot = crate::presented::get::<Slot, BitmapSlots, _>(
        ui.ctx(),
        (bitmap.size, bitmap.pixels.as_slice(), mask),
    );
    let handle = slot.get_or_init(|| {
        let mut image = bitmap.clone();
        if mask {
            for pixel in &mut image.pixels {
                *pixel = Color32::from_white_alpha(pixel.a());
            }
        }
        ui.ctx()
            .load_texture("miuix::Icon", image, TextureOptions::LINEAR)
    });
    Some(handle.id())
}

// A recorded shape stores only a texture ID. Its source may leave the frame
// cache while a dialog, menu or navigation transition still replays the shape.
// Clones of one recording share ownership until the last picture is dropped.
#[derive(Clone, Default)]
pub(crate) struct RecordedTextures(Arc<[TextureHandle]>);

impl std::fmt::Debug for RecordedTextures {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list()
            .entries(self.0.iter().map(TextureHandle::id))
            .finish()
    }
}

impl RecordedTextures {
    fn all_managed(shapes: &[ClippedShape], mut visit: impl FnMut(TextureId) -> bool) -> bool {
        fn check(shape: &Shape, visit: &mut impl FnMut(TextureId) -> bool) -> bool {
            if let Shape::Vec(nested) = shape {
                nested.iter().all(|child| check(child, visit))
            } else if let TextureId::Managed(id) = shape.texture_id()
                && id != 0
            {
                visit(TextureId::Managed(id))
            } else {
                // The default font atlas lives with the context. User
                // textures belong to the backend and cannot be retained.
                true
            }
        }
        shapes.iter().all(|entry| check(&entry.shape, &mut visit))
    }

    /// Replace a recording in the same context. An unchanged texture set
    /// needs no new handles, scratch allocation, or texture manager locks.
    pub(crate) fn recapture(&mut self, ctx: &Context, shapes: &[ClippedShape]) {
        // Record membership in the sorted handle list. Multiple glyph runs
        // can reference the same page and paint order can change each frame.
        let mut seen = 0_u64;
        if self.0.len() <= u64::BITS as usize
            && Self::all_managed(shapes, |id| {
                let Ok(index) = self.0.binary_search_by_key(&id, TextureHandle::id) else {
                    return false;
                };
                seen |= 1 << index;
                true
            })
            && seen.count_ones() as usize == self.0.len()
        {
            return;
        }
        *self = Self::capture(ctx, shapes);
    }

    pub(crate) fn capture(ctx: &Context, shapes: &[ClippedShape]) -> Self {
        let mut ids = Vec::new();
        Self::all_managed(shapes, |id| {
            ids.push(id);
            true
        });
        if ids.is_empty() {
            return Self::default();
        }
        ids.sort_unstable();
        ids.dedup();
        let textures = ctx.tex_manager();
        let mut handles = Vec::with_capacity(ids.len());
        let mut manager = textures.write();
        for id in ids {
            if manager.meta(id).is_some() {
                // TextureHandle::new takes ownership of one existing reference.
                manager.retain(id);
                handles.push(TextureHandle::new(textures.clone(), id));
            }
        }
        drop(manager);
        Self(handles.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{
        CentralPanel, Context, Frame, FullOutput, Pos2, RawInput, Shape,
        epaint::{ImageData, Mesh},
    };

    fn draw(ctx: &Context, mut content: impl FnMut(&mut Ui)) -> FullOutput {
        ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::splat(320.0))),
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default()
                    .frame(Frame::NONE)
                    .show(ctx, &mut content);
            },
        )
    }

    fn images(output: &FullOutput) -> Vec<&Mesh> {
        output
            .shapes
            .iter()
            .filter_map(|entry| match &entry.shape {
                Shape::Mesh(mesh) => Some(mesh.as_ref()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn texture_fits_and_centers_inside_the_allocated_square() {
        let id = TextureId::User(42);
        let mut allocated = Rect::NOTHING;
        let output = draw(&Context::default(), |ui| {
            let response = ui.add(
                Icon::from_texture((id, vec2(40.0, 20.0)))
                    .size(64.0)
                    .content_description("Landscape")
                    .tint(None),
            );
            assert!(!response.sense.interactive());
            allocated = response.rect;
        });
        let mesh = images(&output)[0];
        assert_eq!(allocated.size(), Vec2::splat(64.0));
        assert_eq!(mesh.texture_id, id);
        assert_eq!(
            mesh.calc_bounds(),
            Rect::from_center_size(allocated.center(), vec2(64.0, 32.0))
        );
        assert!(mesh.vertices.iter().all(|v| v.color == Color32::WHITE));
    }

    #[test]
    fn physical_texture_pixels_and_logical_painter_points_measure_at_high_dpi() {
        let ctx = Context::default();
        ctx.set_pixels_per_point(2.0);
        let output = draw(&ctx, |ui| {
            let texture = ui.add(Icon::from_texture((TextureId::User(1), vec2(64.0, 32.0))));
            assert_eq!(texture.rect.size(), vec2(32.0, 16.0));
            let custom = ui.add(
                Icon::from_painter(Some(vec2(80.0, 40.0)), |_, rect, _| {
                    assert_eq!(rect.size(), vec2(40.0, 20.0));
                })
                .exact_size(vec2(40.0, 50.0)),
            );
            assert_eq!(custom.rect.size(), vec2(40.0, 50.0));
        });
        assert_eq!(images(&output)[0].calc_bounds().size(), vec2(32.0, 16.0));
    }

    #[test]
    fn scoped_ink_matches_the_global_egui_override_and_restores_after_nesting() {
        use crate::{
            text::Text,
            theme::{Colors, content_color, with_content_color},
        };

        let ctx = Context::default();
        let palette = Palette::DARK;
        palette.apply(&ctx);
        let ink = palette.on_surface;
        assert_ne!(ink, palette.on_background);
        let output = draw(&ctx, |ui| {
            let icon = || Icon::from_texture((TextureId::User(7), Vec2::splat(16.0)));
            assert_eq!(ui.visuals().override_text_color, Some(ink));
            assert_eq!(content_color(ui), palette.on_background);
            with_content_color(ui, ink, |ui| {
                assert_eq!(content_color(ui), ink);
                assert_eq!(Palette::of(ui), palette);
                ui.add(icon());
                Colors::fixed(false).scope(ui, |ui| {
                    let label = Text::new("Inherited").layout(ui, Vec2::INFINITY);
                    assert_eq!(label.galley.job.sections[0].format.color, ink);
                    with_content_color(ui, Color32::GREEN, |ui| {
                        assert_eq!(content_color(ui), Color32::GREEN);
                        ui.add(icon());
                        ui.add(icon().tint(Color32::RED));
                    });
                    assert_eq!(content_color(ui), ink);
                });
            });
            assert_eq!(content_color(ui), palette.on_background);
            ui.add(icon());
        });
        let tints: Vec<_> = images(&output)
            .iter()
            .map(|m| m.vertices[0].color)
            .collect();
        assert_eq!(
            tints,
            [ink, Color32::GREEN, Color32::RED, palette.on_background]
        );
    }

    #[test]
    fn symbol_keeps_native_width_and_uses_content_or_intrinsic_color() {
        let ctx = Context::default();
        Palette::DARK.apply(&ctx);
        let output = draw(&ctx, |ui| {
            let narrow = ui.add(Icon::new(Symbol::Next));
            assert!(narrow.rect.width() < 24.0);
            assert_eq!(narrow.rect.height(), 24.0);
            ui.add(Icon::new(Symbol::FavoritesFill).weight(150.0).tint(None));
            ui.visuals_mut().override_text_color = Some(Color32::GREEN);
            ui.add(Icon::new(Symbol::FavoritesFill).weight(700.0));
        });
        let icons = images(&output);
        assert_eq!(icons[0].vertices[0].color, Palette::DARK.on_background);
        assert_eq!(
            icons[1].vertices[0].color,
            Symbol::FavoritesFill.default_color().unwrap()
        );
        assert_eq!(icons[2].vertices[0].color, Color32::GREEN);
        assert_ne!(icons[1].texture_id, icons[2].texture_id);
    }

    #[test]
    fn standalone_symbols_keep_their_box_and_native_colors_in_both_directions() {
        let ctx = Context::default();
        Palette::DARK.apply(&ctx);
        for layout in [
            egui::Layout::left_to_right(egui::Align::Min),
            egui::Layout::right_to_left(egui::Align::Min),
        ] {
            let output = draw(&ctx, |ui| {
                ui.with_layout(layout, |ui| {
                    ui.visuals_mut().override_text_color = Some(Color32::GREEN);
                    let next = ui.add(Symbol::Next.widget());
                    assert_eq!(next.rect.size(), Vec2::splat(24.0));
                    ui.add(Symbol::FavoritesFill.widget().tint_with(|| None));
                    ui.add(Symbol::FavoritesFill.widget().tint(Color32::BLUE));
                    ui.add(Icon::new(Symbol::Next));
                });
            });
            let meshes = images(&output);
            assert_eq!(meshes[0].vertices[0].color, Color32::BLACK);
            assert_eq!(meshes[1].vertices[0].color, Color32::from_rgb(250, 56, 46));
            assert_eq!(meshes[2].vertices[0].color, Color32::BLUE);
            assert_eq!(meshes[1].texture_id, meshes[2].texture_id);
            assert_eq!(meshes[3].vertices[0].color, Color32::GREEN);
            for mesh in [meshes[0], meshes[3]] {
                let left = mesh.calc_bounds().left();
                assert!(
                    mesh.vertices
                        .iter()
                        .any(|v| v.pos.x == left && v.uv.x == 0.0)
                );
            }
        }
    }

    #[test]
    fn fitted_symbol_preserves_fractional_ink_inside_an_integer_pixel_frame() {
        let ctx = Context::default();
        let scale = 1.75;
        ctx.set_pixels_per_point(scale);
        let output = draw(&ctx, |ui| {
            ui.add(Icon::new(Symbol::Next).size(25.0));
            ui.add(Symbol::Next.widget().exact_size(vec2(16.0, 44.0) / scale));
            ui.add(Symbol::Next.widget().size(25.0));
        });
        let meshes = images(&output);
        // 25 dp measures 44 px. The painter is 44 * 475/1330 = 15.714 px
        // wide and starts at integer offset (44 - 16)/2 = 14.
        let fitted = meshes[0].calc_bounds();
        assert_eq!((fitted.min.x * scale).round(), 14.0);
        assert_eq!((fitted.size() * scale).round(), vec2(16.0, 44.0));
        assert_eq!(
            (meshes[2].calc_bounds().size() * scale).round(),
            Vec2::splat(44.0)
        );
        assert_ne!(meshes[0].texture_id, meshes[1].texture_id);
        let center = |index: usize| {
            let (_, delta) = output
                .textures_delta
                .set
                .iter()
                .find(|(id, _)| *id == meshes[index].texture_id)
                .unwrap();
            let ImageData::Color(image) = &delta.image;
            assert_eq!(image.size, [16, 44]);
            let mut mass = 0.0;
            let mut moment = 0.0;
            for (i, pixel) in image.pixels.iter().enumerate() {
                mass += f32::from(pixel.a());
                moment += (i % 16) as f32 * f32::from(pixel.a());
            }
            moment / mass
        };
        let shift = center(1) - center(0);
        let expected = (16.0 - 44.0 * Symbol::Next.width_ratio()) * 0.5;
        assert!((shift - expected).abs() < 0.06, "unexpected shift {shift}");
    }

    #[test]
    fn retained_icons_share_fractional_masks_and_accept_one_draw_weight_overrides() {
        let ctx = Context::default();
        ctx.set_pixels_per_point(1.75);
        let mut next = VariableSymbolPainter::new(Symbol::Next);
        next.set_weight_with(|| 430.25);
        let output = draw(&ctx, |ui| {
            ui.add(Icon::new(Symbol::Next).size(25.).weight(430.25));
            ui.add(next.icon().size(25.));
            ui.add(next.icon().size(25.).weight(700.));
            ui.add(next.icon().size(25.));
        });
        let icons = images(&output);
        assert_eq!(icons[0].texture_id, icons[1].texture_id);
        assert_ne!(icons[1].texture_id, icons[2].texture_id);
        assert_eq!(icons[1].texture_id, icons[3].texture_id);
    }

    #[test]
    fn bold_overhang_extends_the_mask_but_keeps_layout_and_parent_clip() {
        let mut slot = Rect::NOTHING;
        let mut clip = Rect::NOTHING;
        let output = draw(&Context::default(), |ui| {
            ui.add_space(8.0);
            ui.shrink_clip_rect(Rect::from_min_size(
                egui::pos2(0.0, 6.0),
                Vec2::splat(240.0),
            ));
            clip = ui.clip_rect();
            slot = ui
                .add(Symbol::CompressedFile.widget().size(56.0).weight(700.0))
                .rect;
            ui.add(Symbol::CompressedFile.widget().size(56.0));
            let mut retained = VariableSymbolPainter::new(Symbol::CompressedFile);
            retained.set_weight(700.0);
            ui.add(retained.icon().size(56.0));
        });
        let meshes = images(&output);
        assert_eq!(slot.size(), Vec2::splat(56.0));
        let bold = meshes[0].calc_bounds();
        assert_eq!(bold.top(), slot.top() - 1.0);
        assert_eq!(bold.bottom(), slot.bottom());
        assert_eq!(meshes[1].calc_bounds().size(), slot.size());
        assert_eq!(meshes[2].texture_id, meshes[0].texture_id);
        for entry in &output.shapes {
            if matches!(&entry.shape, Shape::Mesh(_)) {
                assert_eq!(entry.clip_rect, clip);
            }
        }
        let (_, delta) = output
            .textures_delta
            .set
            .iter()
            .find(|(id, _)| *id == meshes[0].texture_id)
            .unwrap();
        let ImageData::Color(image) = &delta.image;
        // The flat top reaches y=1050, ten design units above the ascender.
        let expected = (255.0_f32 * 10.0 * 56.0 / 1330.0).round() as u8;
        assert!(image[(31, 0)].a().abs_diff(expected) <= 1);
    }

    #[test]
    fn weight_producers_are_only_sampled_for_visible_symbols() {
        let mut calls = 0;
        let output = draw(&Context::default(), |ui| {
            ui.add(Symbol::Search.widget().weight_with(|| {
                calls += 1;
                1000.0
            }));
            ui.add(Symbol::Search.widget().weight(700.0));
            ui.add(Icon::from_painter(None, |_, _, _| {}).weight_with(|| panic!("painter")));
            ui.set_clip_rect(Rect::NOTHING);
            ui.add(Icon::new(Symbol::Next).weight_with(|| panic!("clipped")));
        });
        assert_eq!(calls, 1);
        let meshes = images(&output);
        assert_eq!(meshes[0].texture_id, meshes[1].texture_id);
    }

    #[test]
    fn a_recording_shares_one_reference_per_managed_texture_until_its_last_clone_drops() {
        let ctx = Context::default();
        let handle = ctx.load_texture(
            "recorded image",
            ColorImage::filled([2; 2], Color32::WHITE),
            TextureOptions::LINEAR,
        );
        let id = handle.id();
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::splat(2.0));
        let image = |id| Shape::image(id, rect, rect, Color32::WHITE);
        let shapes = [ClippedShape {
            clip_rect: rect,
            shape: Shape::Vec(vec![
                image(id),
                Shape::Vec(vec![image(id), image(TextureId::User(7))]),
                image(TextureId::default()),
                image(TextureId::Managed(u64::MAX)),
            ]),
        }];
        let held = RecordedTextures::capture(&ctx, &shapes);
        assert_eq!(held.0.len(), 1);
        let clone = held.clone();
        let count = || ctx.tex_manager().read().meta(id).map(|m| m.retain_count);
        assert_eq!(count(), Some(2));
        drop(handle);
        drop(held);
        assert_eq!(count(), Some(1));
        drop(clone);
        assert_eq!(count(), None);
    }

    #[test]
    fn recapture_reuses_the_texture_set_and_releases_missing_pages() {
        let ctx = Context::default();
        let load = |name| {
            ctx.load_texture(
                name,
                ColorImage::filled([2; 2], Color32::WHITE),
                TextureOptions::LINEAR,
            )
        };
        let page = load("page");
        let image = load("image");
        let (page_id, image_id) = (page.id(), image.id());
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::splat(2.));
        let mesh = Shape::image(page_id, rect, rect, Color32::WHITE);
        let brush = Shape::Rect(
            egui::epaint::RectShape::filled(rect, 0., Color32::WHITE).with_texture(image_id, rect),
        );
        let draw = |shape| ClippedShape {
            clip_rect: rect,
            shape,
        };
        let mut held = RecordedTextures::capture(&ctx, &[draw(mesh.clone()), draw(brush.clone())]);
        assert_eq!(held.0.len(), 2);
        drop((page, image));
        let previous = held.clone();
        held.recapture(
            &ctx,
            &[draw(Shape::Vec(vec![brush, mesh.clone(), mesh.clone()]))],
        );
        assert!(Arc::ptr_eq(&held.0, &previous.0));
        drop(previous);
        held.recapture(&ctx, &[draw(mesh)]);
        assert!(ctx.tex_manager().read().meta(image_id).is_none());
        assert_eq!(
            ctx.tex_manager().read().meta(page_id).unwrap().retain_count,
            1
        );
        held.recapture(&ctx, &[]);
        assert!(ctx.tex_manager().read().meta(page_id).is_none());
    }

    #[test]
    fn dialog_replays_the_last_icon_mask_and_releases_it_on_exit() {
        let ctx = Context::default();
        let frame = |time, mut open| {
            ctx.run(
                RawInput {
                    time: Some(time),
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(960.0, 640.0))),
                    ..Default::default()
                },
                |ctx| {
                    crate::Dialog::new("").show_open(ctx, &mut open, |ui| {
                        ui.add(Symbol::Next.widget());
                    });
                },
            )
        };
        for time in [0.0, 0.05, 0.8] {
            let _ = frame(time, true);
        }
        let live = frame(1.0, true);
        let id = images(&live)
            .iter()
            .map(|m| m.texture_id)
            .find(|id| *id != TextureId::default())
            .unwrap();
        for time in [1.1, 1.13, 1.18] {
            let exit = frame(time, false);
            assert!(images(&exit).iter().any(|m| m.texture_id == id));
            assert!(!exit.textures_delta.free.contains(&id));
            assert!(ctx.tex_manager().read().meta(id).is_some());
        }
        let gone = frame(1.4, false);
        assert!(gone.textures_delta.free.contains(&id));
        assert!(ctx.tex_manager().read().meta(id).is_none());
    }

    #[test]
    fn changing_bitmap_tint_reuses_the_alpha_mask_and_preserves_native_pixels() {
        let ctx = Context::default();
        let bitmap = ColorImage::new([2, 1], vec![Color32::BLACK, Color32::from_black_alpha(77)]);
        let frame = |tint: Option<Color32>| {
            draw(&ctx, |ui| {
                ui.add(Icon::from_bitmap(&bitmap).size(32.0).tint_with(|| tint));
            })
        };
        let pixels = |out: &FullOutput| {
            let id = images(out)[0].texture_id;
            let (_, delta) = out
                .textures_delta
                .set
                .iter()
                .find(|(key, _)| *key == id)
                .unwrap();
            let ImageData::Color(image) = &delta.image;
            image.pixels.clone()
        };
        let first = frame(Some(Color32::RED));
        let mask = images(&first)[0].texture_id;
        assert_eq!(
            pixels(&first),
            [Color32::WHITE, Color32::from_white_alpha(77)]
        );
        let next = frame(Some(Color32::BLUE));
        assert_eq!(images(&next)[0].texture_id, mask);
        assert_eq!(images(&next)[0].vertices[0].color, Color32::BLUE);
        assert!(!next.textures_delta.set.iter().any(|(id, _)| *id == mask));
        let native = frame(None);
        assert_eq!(pixels(&native), bitmap.pixels);
        assert!(native.textures_delta.free.contains(&mask));
    }

    #[test]
    fn custom_painter_falls_back_to_24_points_and_skips_clipped_producers() {
        let mut calls = 0;
        let _ = draw(&Context::default(), |ui| {
            for size in [None, Some(Vec2::splat(f32::INFINITY))] {
                ui.add(
                    Icon::from_painter(size, |painter, rect, tint| {
                        assert_eq!(rect.size(), Vec2::splat(24.0));
                        assert_eq!(tint, None);
                        painter.rect_filled(rect, 0.0, Color32::BLUE);
                        calls += 1;
                    })
                    .tint(None),
                );
            }
            ui.set_clip_rect(Rect::NOTHING);
            ui.add(Icon::new(Symbol::Search).tint_with(|| -> Color32 { panic!("clipped icon") }));
        });
        assert_eq!(calls, 2);
    }
}
