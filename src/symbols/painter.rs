// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of miuix-icons-symbol's VariableSymbolPainter.kt and Symbol.kt.

//! Retained painters for variable symbols.

use super::{Symbol, SymbolRef, SymbolWeights, VariableSymbol};
use crate::Icon;
use egui::{Color32, Painter, Rect, Vec2, vec2};

enum Value<'a, T> {
    Fixed(T),
    Dynamic(Box<dyn Fn() -> T + 'a>),
}

impl<T: Copy> Value<'_, T> {
    fn read(&self) -> T {
        match self {
            Self::Fixed(value) => *value,
            Self::Dynamic(produce) => produce(),
        }
    }
}

/// A reusable symbol whose weight and tint can be sampled at draw time.
/// The intrinsic width uses the regular advance, so animation leaves layout
/// unchanged. The egui context shares rasterized masks across painters.
///
/// ```
/// # fn example(ui: &mut egui::Ui) {
/// use miuix::{Symbol, symbols::painter::VariableSymbolPainter};
/// let weight = std::cell::Cell::new(330.0);
/// let mut search = VariableSymbolPainter::new(Symbol::Search);
/// search.set_weight_with(|| weight.get());
/// weight.set(500.0);
/// ui.add(search.icon().content_description("Search"));
/// # }
/// ```
pub struct VariableSymbolPainter<'a> {
    pub(crate) symbol: SymbolRef<'a>,
    height: f32,
    weight: Value<'a, f32>,
    tint: Value<'a, Option<Color32>>,
    alpha: f32,
    filter: Option<Box<dyn Fn(Color32) -> Color32 + 'a>>,
}

impl<'a> VariableSymbolPainter<'a> {
    /// Start at regular weight with native color and a 24-point height.
    pub const fn new(symbol: Symbol) -> Self {
        Self::from_source(SymbolRef::Catalog(symbol), SymbolWeights::REGULAR)
    }

    /// Borrow a decoded custom symbol and start at its default weight.
    pub fn from_variable(symbol: &'a VariableSymbol) -> Self {
        Self::from_source(SymbolRef::Custom(symbol), symbol.metrics().default_weight)
    }

    const fn from_source(symbol: SymbolRef<'a>, weight: f32) -> Self {
        Self {
            symbol,
            height: 24.0,
            weight: Value::Fixed(weight),
            tint: Value::Fixed(None),
            alpha: 1.0,
            filter: None,
        }
    }

    pub fn intrinsic_size(&self) -> Vec2 {
        vec2(self.height * self.symbol.width_ratio(), self.height)
    }

    /// Set the intrinsic height in points. Ignore non-positive or non-finite sizes.
    pub fn set_default_size(&mut self, height: f32) {
        let width = height * self.symbol.width_ratio();
        if height.is_finite() && height > 0.0 && width.is_finite() && width > 0.0 {
            self.height = height;
        }
    }

    /// Replace any weight provider. The renderer clamps to the symbol's axis.
    pub fn set_weight(&mut self, weight: f32) {
        self.weight = Value::Fixed(weight);
    }

    pub fn set_weight_with(&mut self, weight: impl Fn() -> f32 + 'a) {
        self.weight = Value::Dynamic(Box::new(weight));
    }

    /// Replace any tint provider. Pass `None` for the native color or black.
    pub fn set_tint(&mut self, tint: impl Into<Option<Color32>>) {
        self.tint = Value::Fixed(tint.into());
    }

    pub fn set_tint_with<C: Into<Option<Color32>>>(&mut self, tint: impl Fn() -> C + 'a) {
        self.tint = Value::Dynamic(Box::new(move || tint().into()));
    }

    /// Apply opacity after filtering. NaN restores full opacity.
    pub fn set_alpha(&mut self, alpha: f32) {
        self.alpha = if alpha.is_nan() {
            1.0
        } else {
            alpha.clamp(0.0, 1.0)
        };
    }

    /// Replace the filter on the resolved symbol color, including an icon tint.
    pub fn set_color_filter(&mut self, filter: impl Fn(Color32) -> Color32 + 'a) {
        self.filter = Some(Box::new(filter));
    }

    pub fn clear_color_filter(&mut self) {
        self.filter = None;
    }

    /// Borrow this painter for one icon. The icon inherits the local content
    /// color by default. Use `.icon().tint(None)` to keep this painter's tint.
    /// An explicit icon weight overrides the provider for this draw only.
    pub fn icon(&self) -> Icon<'_> {
        Icon::from_retained(self)
    }

    /// Fit the current outline into a caller-supplied rectangle.
    pub fn paint(&self, painter: &Painter, rect: Rect) {
        if !painter.is_visible()
            || !rect.is_finite()
            || !rect.is_positive()
            || !rect.size().is_finite()
            || !painter.clip_rect().intersects(rect)
        {
            return;
        }
        if let Some(color) = self.color(None) {
            self.symbol
                .paint_in_box(painter, rect, color, self.weight(), false);
        }
    }

    pub(crate) fn weight(&self) -> f32 {
        self.weight.read()
    }

    pub(crate) fn color(&self, icon_tint: Option<Color32>) -> Option<Color32> {
        if self.alpha == 0.0 {
            return None;
        }
        let color = icon_tint
            .or_else(|| self.tint.read())
            .or_else(|| self.symbol.default_color())
            .unwrap_or(Color32::BLACK);
        let color = self.filter.as_ref().map_or(color, |filter| filter(color));
        let color = color.gamma_multiply(self.alpha);
        (color != Color32::TRANSPARENT).then_some(color)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, LayerId, Pos2, Shape, TextureId};
    use std::cell::Cell;

    fn sample(ctx: &Context, symbol: &VariableSymbolPainter<'_>) -> (TextureId, Color32) {
        let output = ctx.run(Default::default(), |ctx| {
            let painter = ctx.layer_painter(LayerId::background());
            symbol.paint(
                &painter,
                Rect::from_min_size(Pos2::ZERO, symbol.intrinsic_size()),
            );
        });
        output
            .shapes
            .into_iter()
            .find_map(|item| match item.shape {
                Shape::Mesh(m) => Some((m.texture_id, m.vertices[0].color)),
                _ => None,
            })
            .unwrap()
    }

    #[test]
    fn animation_reuses_masks_for_color_changes_and_resamples_weight() {
        let ctx = Context::default();
        let weight = Cell::new(900.0);
        let tint = Cell::new(None::<Color32>);
        let mut symbol = VariableSymbolPainter::new(Symbol::FavoritesFill);
        symbol.set_weight_with(|| weight.get());
        symbol.set_tint_with(|| tint.get());
        let (heavy, native) = sample(&ctx, &symbol);
        assert_eq!(Some(native), Symbol::FavoritesFill.default_color());
        weight.set(SymbolWeights::MAX);
        tint.set(Some(Color32::BLUE));
        assert_eq!(sample(&ctx, &symbol), (heavy, Color32::BLUE));
        symbol.set_alpha(0.5);
        symbol.set_color_filter(|_| Color32::GREEN);
        symbol.set_color_filter(|color| {
            assert_eq!(color, Color32::BLUE);
            Color32::RED
        });
        assert_eq!(
            sample(&ctx, &symbol),
            (heavy, Color32::RED.gamma_multiply(0.5))
        );
        symbol.clear_color_filter();
        symbol.set_alpha(1.0);
        symbol.set_tint(None);
        weight.set(SymbolWeights::REGULAR);
        let (regular, color) = sample(&ctx, &symbol);
        assert_ne!(heavy, regular);
        assert_eq!(color, native);
        symbol.set_weight(f32::NAN);
        weight.set(SymbolWeights::MIN);
        assert_eq!(sample(&ctx, &symbol), (regular, native));
    }

    #[test]
    fn layout_and_hidden_draws_never_sample_providers() {
        let mut symbol = VariableSymbolPainter::new(Symbol::Next);
        symbol.set_weight_with(|| panic!("hidden weight"));
        symbol.set_tint_with(|| -> Color32 { panic!("hidden tint") });
        assert_eq!(symbol.intrinsic_size().y, 24.0);
        symbol.set_default_size(32.0);
        symbol.set_default_size(f32::NAN);
        symbol.set_default_size(-1.0);
        let size = vec2(32.0 * Symbol::Next.width_ratio(), 32.0);
        assert_eq!(symbol.intrinsic_size(), size);
        let _ = Context::default().run(Default::default(), |ctx| {
            let painter = ctx.layer_painter(LayerId::background());
            let rect = Rect::from_min_size(Pos2::ZERO, size);
            symbol.paint(&painter.with_clip_rect(Rect::NOTHING), rect);
            symbol.paint(&painter, Rect::EVERYTHING);
            symbol.set_alpha(0.0);
            symbol.paint(&painter, rect);
        });
    }

    #[test]
    fn icon_override_skips_the_retained_tint_without_replacing_it() {
        let samples = Cell::new(0);
        let mut symbol = VariableSymbolPainter::new(Symbol::Search);
        symbol.set_tint_with(|| {
            samples.set(samples.get() + 1);
            Color32::BLUE
        });
        let output = Context::default().run(Default::default(), |ctx| {
            samples.set(0);
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.add(symbol.icon().tint(Color32::GREEN));
                ui.add(symbol.icon().tint(None));
            });
        });
        assert_eq!(samples.get(), 1);
        let colors: Vec<_> = output
            .shapes
            .into_iter()
            .filter_map(|item| match item.shape {
                Shape::Mesh(m) => Some(m.vertices[0].color),
                _ => None,
            })
            .collect();
        assert_eq!(colors, [Color32::GREEN, Color32::BLUE]);
    }
}
