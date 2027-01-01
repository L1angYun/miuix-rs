// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from the Apache-2.0 internal/AutofillHighlight.kt.

use crate::{
    Colors, Squircle,
    list_popup::{store_popup_state, store_popup_with_input, viewport_key},
};
use egui::{Color32, Context, Galley, Id, Painter, Pos2, Rect, Response, Ui, UiBuilder, pos2};
use std::{
    hash::{BuildHasher, RandomState},
    sync::Arc,
};

// Compose observes changes to the untransformed text, not the displayed
// password mask, formatter, selection or focus. Keep only a short-lived
// cache key. A new fill starts another observation, even at the same ID.
#[derive(Clone, Default)]
struct Mark(Option<(RandomState, u64)>);

fn mark_key(ctx: &Context, id: Id) -> Id {
    viewport_key(ctx, id.with("miuix::autofill"))
}

/// Mark a value supplied by the host as autofilled in the current viewport.
/// Call once with the field's stable editor ID when assigning the value.
/// A subsequent change to the underlying value (including an external
/// replacement), removing the field, or passing false clears the highlight.
///
/// This affects rendering only. The host owns the value and any connection
/// to an autofill service.
pub fn set_autofilled(ctx: &Context, id: Id, filled: bool) {
    let key = mark_key(ctx, id);
    let previous = ctx.data(|data| data.get_temp::<Mark>(key).is_some());
    if filled {
        store_popup_state(ctx, key, Mark::default(), [None; 2]);
    } else {
        ctx.data_mut(|data| data.remove::<Mark>(key));
    }
    if previous != filled {
        ctx.request_repaint();
    }
}

fn active(response: &Response, value: &str) -> bool {
    let ctx = &response.ctx;
    let key = mark_key(ctx, response.id);
    let Some(Mark(previous)) = ctx.data(|d| d.get_temp::<Mark>(key)) else {
        return false;
    };
    let update = match previous {
        // A user edit can arrive before the first layout of a host fill.
        None if !response.changed() => {
            let state = RandomState::new();
            let tag = state.hash_one(value);
            Some(Mark(Some((state, tag))))
        }
        Some((state, tag)) if state.hash_one(value) == tag => None,
        _ => {
            ctx.data_mut(|data| data.remove::<Mark>(key));
            return false;
        }
    };
    // The shared viewport registry releases the key when the field is
    // unmounted or its native window disappears. A sizing retry in the same
    // frame keeps the mark. Renew without reallocating an unchanged value.
    store_popup_with_input(ctx, key, update, [None; 2], None);
    true
}

type Brush = dyn Fn(&Painter, Rect) + Send + Sync;

/// Local autofill overlay. The default follows the enclosing color scheme
/// and corner setting. Overrides receive the whole decorator, as with a
/// custom LocalAutofillHighlightBrush in Compose.
#[derive(Clone, Default)]
pub enum AutofillHighlightBrush {
    #[default]
    Theme,
    /// Use a translucent solid color or Color32::TRANSPARENT to suppress it.
    Solid(Color32),
    /// Receives a painter clipped to the field and the full field bounds.
    Custom(Arc<Brush>),
}

impl AutofillHighlightBrush {
    const TAG: &'static str = "miuix.autofill.highlight";

    pub fn of(ui: &Ui) -> Self {
        ui.stack()
            .iter()
            .find_map(|node| node.tags().get_downcast::<Self>(Self::TAG))
            .cloned()
            .unwrap_or_default()
    }

    /// Override the brush in a subtree. Nested fields use the nearest override.
    pub fn scope<R>(
        self,
        ui: &mut Ui,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> egui::InnerResponse<R> {
        let info = egui::UiStackInfo::default().with_tag_value(Self::TAG, self);
        ui.scope_builder(UiBuilder::new().ui_stack_info(info), content)
    }

    /// Rounded theme fallback for a custom editor without text layout data.
    pub fn paint(&self, ui: &Ui, root: Rect) {
        self.draw(ui, root, || {
            (root.shrink(2_f32.min(root.size().min_elem() * 0.1)), 9.)
        });
    }

    fn draw(&self, ui: &Ui, root: Rect, resolve: impl FnOnce() -> (Rect, f32)) {
        if !root.is_finite() || !root.is_positive() || !ui.is_rect_visible(root) {
            return;
        }
        // Keep parent clipping out of layout calculations. A scrolled list
        // must crop the same contour without moving its bottom accent up.
        let painter = ui.painter_at(root);
        match self {
            Self::Theme => {
                let (pill, radius) = resolve();
                if pill.is_positive() && pill.is_finite() {
                    draw_pill(ui, &painter, pill, radius);
                }
            }
            Self::Solid(color) => {
                if *color != Color32::TRANSPARENT {
                    painter.rect_filled(root, 0., *color);
                }
            }
            Self::Custom(paint) => paint(&painter, root),
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Field {
    Boxed { floating: bool },
    Preference,
}

/// Pass the outer Ui, the editor response before merging any row interaction,
/// and the model value paired with the final displayed galley. Both positions
/// include the floating-label translation. Only the galley origin includes
/// the editor scroll offset.
pub(crate) fn paint(
    ui: &Ui,
    response: &Response,
    root: Rect,
    inner: Rect,
    (value, galley): (&str, &Galley),
    origin: Pos2,
    field: Field,
) {
    if !active(response, value) {
        return;
    }
    AutofillHighlightBrush::of(ui).draw(ui, root, || {
        let text = text_bounds(galley, origin, inner);
        let floating = matches!(field, Field::Boxed { floating: true });
        let rect = match text {
            Some(bounds) => fit(root, inner, bounds, field),
            None => inner.intersect(root),
        };
        (rect, if floating { 7.5 } else { 9. })
    });
}

fn text_bounds(galley: &Galley, origin: Pos2, inner: Rect) -> Option<Rect> {
    let first = galley.rows.first()?;
    let last = galley.rows.last()?;
    let mut left = f32::INFINITY;
    let mut right = f32::NEG_INFINITY;
    for row in &galley.rows {
        // For aligned RTL lines the row box can include the blank leading
        // span. The first caret tracks the physical start of the text.
        let l = row.pos.x + row.x_offset(0);
        let r = row.rect().right();
        if r > l {
            left = left.min(l);
            right = right.max(r);
        }
    }
    let bounds = Rect::from_min_max(pos2(left, first.min_y()), pos2(right, last.max_y()))
        .translate(origin.to_vec2())
        .intersect(inner);
    (bounds.is_finite() && bounds.is_positive()).then_some(bounds)
}

fn fit(root: Rect, inner: Rect, text: Rect, field: Field) -> Rect {
    // Logical egui points have the same scale as dp. The painter supplies
    // density, including fractional DPI, for both contours.
    let boxed = matches!(field, Field::Boxed { .. });
    let floating = matches!(field, Field::Boxed { floating: true });
    let (mut left, mut right) = (root.left() + 6., root.right() - 6.);
    let pad = if boxed { 6. } else { 7.5 };
    if !boxed {
        left = left.max(inner.left() - 4.);
        right = (root.right() - 8.).min(inner.right() + 6.);
    }
    let (above, below) = if floating { (2., 3.5) } else { (4.5, 4.5) };
    Rect::from_min_max(
        pos2(
            (text.left() - pad).max(left),
            (text.top() - above).max(root.top() + 4.),
        ),
        pos2(
            (text.right() + pad).min(right),
            (text.bottom() + below).min(root.bottom() - 3.5),
        ),
    )
}

fn draw_pill(ui: &Ui, painter: &Painter, pill: Rect, radius: f32) {
    let colors = Colors::of(ui);
    let [r, g, b, _] = egui::Rgba::from(colors.background).to_rgba_unmultiplied();
    let dark = 0.2126 * r + 0.7152 * g + 0.0722 * b < 0.5;
    let (fill, accent) = if dark { (0.14, 0.72) } else { (0.08, 0.58) };
    let radius = radius.min(pill.size().min_elem() * 0.5);
    Squircle::of(ui).fill(painter, pill, radius, colors.primary.gamma_multiply(fill));

    let height = (pill.height() * 0.35).min(2.);
    let inset = (radius * 0.72).min(pill.width() * 0.25);
    let bottom = pill.bottom() - 0.5;
    let left = pill.left() + inset;
    let band = Rect::from_min_max(
        pos2(left, bottom - height),
        pos2((pill.right() - inset).max(left + height), bottom),
    );
    Squircle::new(false).fill(
        painter,
        band,
        height * 0.5,
        colors.primary.gamma_multiply(accent),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{
        CentralPanel, Event, FontId, Frame, Key, Modifiers, RawInput, Sense, Shape,
        epaint::ClippedShape, vec2,
    };

    fn frame(ctx: &Context, content: impl FnMut(&mut Ui)) -> Vec<ClippedShape> {
        with_events(ctx, vec![], content)
    }

    fn with_events(
        ctx: &Context,
        events: Vec<Event>,
        mut content: impl FnMut(&mut Ui),
    ) -> Vec<ClippedShape> {
        let mut input = RawInput {
            events,
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(360., 120.))),
            ..Default::default()
        };
        input
            .viewports
            .get_mut(&input.viewport_id)
            .unwrap()
            .native_pixels_per_point = Some(2.);
        ctx.run(input, |ctx| {
            CentralPanel::default()
                .frame(Frame::NONE)
                .show(ctx, |ui| content(ui));
        })
        .shapes
    }

    fn band(shapes: &[ClippedShape]) -> Option<Rect> {
        let ink = Colors::fixed(false).primary.gamma_multiply(0.58);
        shapes.iter().find_map(|entry| match &entry.shape {
            Shape::Path(path) if path.fill == ink => Some(Rect::from_points(&path.points)),
            _ => None,
        })
    }

    fn root() -> Rect {
        Rect::from_min_size(pos2(20., 20.), vec2(320., 60.))
    }

    fn id() -> Id {
        Id::new("autofill-user")
    }

    fn field(
        ctx: &Context,
        text: &str,
        edited: bool,
        brush: AutofillHighlightBrush,
    ) -> Vec<(Rect, Color32)> {
        frame(ctx, |ui| {
            brush.clone().scope(ui, |ui| {
                let mut response = ui.interact(root(), id(), Sense::hover());
                if edited {
                    response.mark_changed();
                }
                let inner = Rect::from_min_size(pos2(36., 44.), vec2(288., 24.));
                let line = ui.painter().layout_no_wrap(
                    text.into(),
                    FontId::proportional(17.),
                    Color32::BLACK,
                );
                paint(
                    ui,
                    &response,
                    root(),
                    inner,
                    (text, &line),
                    inner.min,
                    Field::Boxed { floating: true },
                );
            });
        })
        .into_iter()
        .filter_map(|entry| match entry.shape {
            Shape::Path(path) => Some((Rect::from_points(&path.points), path.fill)),
            Shape::Rect(rect) if rect.fill != Color32::TRANSPARENT => Some((rect.rect, rect.fill)),
            _ => None,
        })
        .collect()
    }

    #[test]
    fn theme_primary_hugs_text_and_second_fill_remeasures_the_band() {
        let ctx = Context::default();
        let colors = Colors::fixed(false);
        colors.apply(&ctx);
        let draw = |s, edited| field(&ctx, s, edited, AutofillHighlightBrush::Theme);
        assert!(draw("hi", false).is_empty());
        set_autofilled(&ctx, id(), true);
        let short = draw("hi", false);
        assert_eq!(short.len(), 2);
        let (pill, fill) = short[0];
        let (band, accent) = short[1];
        assert_eq!(fill, colors.primary.gamma_multiply(0.08));
        assert_eq!(accent, colors.primary.gamma_multiply(0.58));
        assert_eq!(pill.left_top(), pos2(30., 42.));
        assert!(pill.right() < root().center().x);
        assert_eq!(band.height(), 2.);
        assert_eq!(band.bottom(), pill.bottom() - 0.5);
        assert!((band.left() - pill.left() - 7.5 * 0.72).abs() < 0.001);
        assert_eq!(draw("hi", false), short);
        assert!(draw("hi!", true).is_empty());
        assert!(draw("hi!", false).is_empty());
        set_autofilled(&ctx, id(), true);
        let long = draw("miuix.compose@example.com", false);
        assert!(long[1].0.right() > band.right() + 60.);
        set_autofilled(&ctx, id(), false);
        assert!(draw("miuix.compose@example.com", false).is_empty());
    }

    #[test]
    fn caller_brush_replaces_both_theme_passes_and_removed_editor_loses_mark() {
        let ctx = Context::default();
        set_autofilled(&ctx, id(), true);
        let solid = |color| field(&ctx, "miuix", false, AutofillHighlightBrush::Solid(color));
        assert!(solid(Color32::TRANSPARENT).is_empty());
        assert_eq!(solid(Color32::RED), vec![(root(), Color32::RED)]);
        let _ = frame(&ctx, |_| {});
        let key = mark_key(&ctx, id());
        assert!(ctx.data(|data| data.get_temp::<Mark>(key)).is_none());
        assert!(solid(Color32::RED).is_empty());
    }

    #[test]
    fn controlled_changes_clear_even_an_identical_display_and_refill_arms_a_new_value() {
        let ctx = Context::default();
        Colors::fixed(false).apply(&ctx);
        let draw = |value: &str| {
            let mut text = value.to_owned();
            band(&frame(&ctx, |ui| {
                ui.add(
                    crate::TextField::new(&mut text)
                        .id(id())
                        .output_transformation(|_| '*'),
                );
            }))
        };
        set_autofilled(&ctx, id(), true);
        assert!(draw("ab").is_some());
        assert!(draw("xy").is_none());
        assert!(draw("ab").is_none());
        set_autofilled(&ctx, id(), true);
        assert!(draw("xy").is_some());
        set_autofilled(&ctx, id(), true);
        assert!(draw("replacement").is_some());
        assert!(draw("").is_none());
    }

    #[test]
    fn mask_and_visibility_remeasure_without_clearing_but_a_same_length_reset_clears() {
        use crate::TextObfuscationMode::{Hidden, Visible};
        for preference in [false, true] {
            let ctx = Context::default();
            Colors::fixed(false).apply(&ctx);
            let draw = |value: &str, mode, mask| {
                let mut value = value.to_owned();
                band(&frame(&ctx, |ui| {
                    if preference {
                        ui.add(
                            crate::SecureTextFieldPreference::new("Code", &mut value)
                                .id(id())
                                .text_obfuscation_character(mask)
                                .text_obfuscation_mode(mode),
                        );
                    } else {
                        ui.add(
                            crate::SecureTextField::new(&mut value)
                                .id(id())
                                .text_obfuscation_character(mask)
                                .text_obfuscation_mode(mode),
                        );
                    }
                }))
            };
            set_autofilled(&ctx, id(), true);
            let hidden = draw("WWWW", Hidden, 'i').unwrap();
            let shown = draw("WWWW", Visible, 'i').unwrap();
            assert!(shown.width() > hidden.width());
            assert_eq!(draw("WWWW", Hidden, 'W'), Some(shown));
            assert_eq!(draw("WWWW", Hidden, 'i'), Some(hidden));
            assert!(draw("MMMM", Hidden, 'i').is_none());
        }
    }

    #[test]
    fn focus_transfer_and_selection_keep_the_band_but_undo_does_not_restore_it() {
        let ctx = Context::default();
        Colors::fixed(false).apply(&ctx);
        let mut value = String::from("host");
        let other = Id::new("other");
        let mut draw = |events| {
            let shapes = with_events(&ctx, events, |ui| {
                ui.add(crate::TextField::new(&mut value).id(id()).single_line(true));
                let _ = ui.interact(
                    Rect::from_min_size(pos2(0., 85.), vec2(72., 24.)),
                    other,
                    Sense::click(),
                );
            });
            (value.clone(), band(&shapes))
        };
        let shortcut = |key| {
            [true, false]
                .map(|pressed| Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: Modifiers::COMMAND,
                })
                .to_vec()
        };
        set_autofilled(&ctx, id(), true);
        let original = draw(vec![]).1.unwrap();
        ctx.memory_mut(|memory| memory.request_focus(id()));
        assert_eq!(draw(shortcut(Key::A)).1, Some(original));
        ctx.memory_mut(|memory| memory.request_focus(other));
        assert_eq!(draw(vec![]).1, Some(original));
        assert!(ctx.memory(|memory| memory.has_focus(other)));
        ctx.memory_mut(|memory| memory.request_focus(id()));
        assert_eq!(draw(shortcut(Key::A)).1, Some(original));
        assert_eq!(
            draw(vec![Event::Paste("edited".into())]),
            ("edited".to_owned(), None)
        );
        assert_eq!(draw(shortcut(Key::Z)), ("host".to_owned(), None));
    }

    #[test]
    fn sizing_pass_without_the_field_is_not_a_removal() {
        let ctx = Context::default();
        Colors::fixed(false).apply(&ctx);
        let mut text = String::from("unchanged");
        set_autofilled(&ctx, id(), true);
        for retry in [false, true] {
            let shapes = frame(&ctx, |ui| {
                if retry && ui.ctx().current_pass_index() == 0 {
                    ui.ctx().request_discard("measure parent");
                } else {
                    ui.add(crate::TextField::new(&mut text).id(id()));
                }
            });
            assert!(band(&shapes).is_some());
        }
    }

    #[test]
    fn transparent_border_preserves_the_primary_band_and_layout_callback() {
        let ctx = Context::default();
        let colors = Colors::fixed(false);
        colors.apply(&ctx);
        let mut value = String::from("miuix");
        let mut observed = false;
        set_autofilled(&ctx, id(), true);
        let shapes = frame(&ctx, |ui| {
            let chrome = crate::TextFieldColors {
                border_color: Color32::TRANSPARENT,
                ..crate::TextFieldColors::of(ui)
            };
            ui.add(
                crate::TextField::new(&mut value)
                    .id(id())
                    .width(320.)
                    .label("Username")
                    .colors(chrome)
                    .on_text_layout(|layout| observed = layout.galley.text() == "miuix"),
            );
        });
        assert!(observed);
        assert!(
            shapes
                .iter()
                .any(|entry| matches!(&entry.shape, Shape::Path(p)
            if p.fill == colors.primary.gamma_multiply(0.58)
                && Rect::from_points(&p.points).right() < 160.))
        );
    }

    #[test]
    fn fallback_obeys_scoped_corners_background_luminance_primary_alpha_and_clip() {
        let mut colors = Colors::fixed(false);
        colors.background = Color32::BLACK;
        colors.primary = Color32::from_rgba_unmultiplied(215, 60, 17, 150);
        let clip = root().shrink2(vec2(12., 0.));
        let contours: Vec<_> = frame(&Context::default(), |ui| {
            colors.scope(ui, |ui| {
                Squircle::new(false).scope(ui, |ui| {
                    ui.shrink_clip_rect(clip);
                    AutofillHighlightBrush::of(ui).paint(ui, root());
                });
            });
        })
        .into_iter()
        .filter_map(|entry| match entry.shape {
            Shape::Path(path) => Some((path.points, path.fill, entry.clip_rect)),
            _ => None,
        })
        .collect();
        assert_eq!(contours.len(), 2);
        assert_eq!(
            contours[0].0,
            Squircle::new(false).points(root().shrink(2.), 9.)
        );
        assert_eq!(contours[0].1, colors.primary.gamma_multiply(0.14));
        assert_eq!(contours[1].1, colors.primary.gamma_multiply(0.72));
        assert_eq!(contours[0].2, clip);
        assert_eq!(contours[1].2, clip);
    }

    #[test]
    fn preference_hugs_the_physical_end_without_covering_the_title() {
        for rtl in [false, true] {
            let x = if rtl { 36. } else { 124. };
            let inner = Rect::from_min_size(pos2(x, 40.), vec2(200., 20.));
            let x = if rtl {
                inner.left()
            } else {
                inner.right() - 40.
            };
            let text = Rect::from_min_size(pos2(x, 40.), vec2(40., 20.));
            let pill = fit(root(), inner, text, Field::Preference);
            let (left, right) = if rtl { (32., 83.5) } else { (276.5, 330.) };
            assert_eq!(
                pill,
                Rect::from_min_max(pos2(left, 35.5), pos2(right, 64.5))
            );
        }
    }

    #[test]
    fn preference_band_follows_layout_direction_outside_the_editor_clip() {
        for rtl in [false, true] {
            let ctx = Context::default();
            let colors = Colors::fixed(false);
            colors.apply(&ctx);
            let mut value = String::from("hi");
            let mut row = Rect::NOTHING;
            set_autofilled(&ctx, id(), true);
            let shapes = frame(&ctx, |ui| {
                let mut child =
                    ui.new_child(UiBuilder::new().ui_stack_info(crate::menus::direction_info(rtl)));
                row = child
                    .add(crate::TextFieldPreference::new("User", &mut value).id(id()))
                    .rect;
            });
            let (band, clip) = shapes
                .iter()
                .find_map(|entry| match &entry.shape {
                    Shape::Path(p) if p.fill == colors.primary.gamma_multiply(0.58) => {
                        Some((Rect::from_points(&p.points), entry.clip_rect))
                    }
                    _ => None,
                })
                .expect("the preference editor should draw a theme accent");
            assert!(clip.contains_rect(band));
            if rtl {
                assert!(band.right() < row.center().x);
            } else {
                assert!(band.left() > row.center().x);
            }
        }
    }

    #[test]
    fn scrolled_origins_clip_once_and_rtl_row_padding_is_excluded() {
        let _ = frame(&Context::default(), |ui| {
            let font = FontId::proportional(17.);
            let mut g = ui
                .painter()
                .layout_no_wrap("miuix".into(), font.clone(), Color32::BLACK);
            let origin = pos2(30., 42.);
            let inner = Rect::from_min_size(origin, vec2(288., 22.));
            let width = g.rows[0].size.x;
            let shifted = text_bounds(&g, origin - vec2(8., 0.), inner).unwrap();
            assert_eq!(shifted.left(), inner.left());
            assert!((shifted.right() - (origin.x + width - 8.)).abs() < 0.001);
            let row = Arc::make_mut(&mut Arc::make_mut(&mut g).rows[0].row);
            row.size.x += 100.;
            for glyph in &mut row.glyphs {
                glyph.pos.x += 100.;
            }
            let rtl = text_bounds(&g, origin, inner).unwrap();
            assert_eq!(rtl.left(), origin.x + 100.);
            assert!((rtl.width() - width).abs() < 0.001);

            let g = ui
                .painter()
                .layout("first\nsecond\nthird".into(), font, Color32::BLACK, 200.);
            assert_eq!(g.rows.len(), 3);
            let shifted = text_bounds(&g, origin - vec2(0., 8.), inner).unwrap();
            assert_eq!(shifted.y_range(), inner.y_range());
            let pill = fit(root(), inner, shifted, Field::Boxed { floating: false });
            assert_eq!(pill.left(), root().left() + 6.);
            assert_eq!(pill.top(), inner.top() - 4.5);
            assert_eq!(pill.bottom(), inner.bottom() + 4.5);
        });
    }
}
