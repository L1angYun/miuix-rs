// Copyright 2025, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from Apache-2.0 basic/Text.kt.

//! Miuix text, including annotated links and inline widgets.
//!
//! ```
//! # fn example(ui: &mut egui::Ui) {
//! use miuix::{text::{Text, TextOverflow}, typography::TextStyles};
//! ui.add(Text::new("Search results")
//!     .style(TextStyles::of(ui).title3)
//!     .max_lines(1)
//!     .overflow(TextOverflow::Ellipsis));
//! # }
//! ```

use std::{borrow::Cow, sync::Arc};

use crate::{
    theme::Palette,
    typography::{FontWeight, TextStyle, TextStyles},
};
use egui::{
    Align, Color32, CursorIcon, FontFamily, Galley, Pos2, Rect, Response, Sense, Stroke,
    TextFormat, Ui, UiBuilder, Vec2, Widget, WidgetInfo, WidgetType, vec2,
};

mod layout;
#[cfg(test)]
mod tests;

// Palette::apply sets egui's default ink to on_surface. A Miuix surface
// explicitly providing the same value must remain distinguishable from
// that default. Tags are inherited by nested UIs, including action slots.
const CONTENT_SCOPE: &str = "miuix.content_color";

pub(crate) fn content_scope() -> egui::UiStackInfo {
    egui::UiStackInfo::default().with_tag(CONTENT_SCOPE)
}

/// Provide the default text and icon color for a subtree of custom content.
/// The palette and parent visuals are preserved. An explicit text color or
/// icon tint still takes priority.
///
/// ```
/// # fn example(ui: &mut egui::Ui) {
/// use miuix::{Icon, Symbol, text::Text, theme::with_content_color};
/// with_content_color(ui, egui::Color32::LIGHT_BLUE, |ui| {
///     ui.add(Icon::new(Symbol::Search));
///     ui.add(Text::new("Search"));
/// });
/// # }
/// ```
pub fn with_content_color<R>(
    ui: &mut Ui,
    color: Color32,
    content: impl FnOnce(&mut Ui) -> R,
) -> egui::InnerResponse<R> {
    ui.scope_builder(UiBuilder::new().ui_stack_info(content_scope()), |ui| {
        ui.visuals_mut().override_text_color = Some(color);
        content(ui)
    })
}

/// Read the inherited color used by Miuix text and icons. Widgets placed
/// directly in an unthemed egui host follow its light or dark appearance.
pub fn content_color(ui: &Ui) -> Color32 {
    let color = ui.visuals().override_text_color;
    let Some(palette) = Palette::installed(ui) else {
        // Without an installed palette, even an override matching the
        // default on_surface was chosen by the host, not Palette::apply.
        return color.unwrap_or_else(|| Palette::host_default(ui).on_background);
    };
    let Some(ink) = color else {
        return palette.on_background;
    };
    if ink == palette.on_surface
        && ui.ctx().style().visuals.override_text_color == Some(ink)
        && !ui.stack().iter().any(|s| s.tags().contains(CONTENT_SCOPE))
    {
        palette.on_background
    } else {
        ink
    }
}

/// Treatment of text that cannot fit its line or layout constraints.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextOverflow {
    /// Clip against the allocated box without adding a marker.
    #[default]
    Clip,
    /// Append an ellipsis to the last visible line.
    Ellipsis,
    /// Preserve the end of a single line. Multiline paragraphs use clipping.
    StartEllipsis,
    /// Preserve both ends of a single line. Multiline paragraphs use clipping.
    MiddleEllipsis,
    /// Allow glyphs to extend outside the box, up to the parent's clip.
    Visible,
}

/// A measured paragraph. All coordinates are relative to its top left.
#[derive(Clone, Debug)]
pub struct TextLayoutResult {
    /// The shaped rows, with their glyph positions and formatting.
    pub galley: Arc<Galley>,
    /// Offset for painting the galley, including the Miuix baseline adjustment.
    pub offset: Vec2,
    /// Allocated logical dimensions, including the minimum line count.
    pub size: Vec2,
    /// The resolved size after automatic sizing.
    pub font_size: f32,
    pub first_baseline: f32,
    pub last_baseline: f32,
    /// True if a glyph extends past the available width.
    pub did_overflow_width: bool,
    /// True if the paragraph exceeded its height or maximum line count.
    pub did_overflow_height: bool,
    // Source character range replaced by a start/middle ellipsis.
    removed: Option<std::ops::Range<usize>>,
}

impl TextLayoutResult {
    /// Number of actual text lines, excluding extra reserved space.
    pub fn line_count(&self) -> usize {
        self.galley.rows.len()
    }

    pub fn has_visual_overflow(&self) -> bool {
        self.did_overflow_width || self.did_overflow_height || self.galley.elided
    }
}

/// Interaction and paragraph metrics returned by [Text::show].
pub struct TextOutput {
    pub response: Response,
    pub layout: TextLayoutResult,
}

type OnLayout<'a> = Box<dyn FnOnce(&TextLayoutResult) + 'a>;
type OnLink<'a> = Box<dyn FnOnce(&Ui) + 'a>;

enum Action<'a> {
    None,
    Link(OnLink<'a>),
    Inline(Vec2, Box<dyn FnOnce(&mut Ui) + 'a>),
}

struct Run<'a> {
    text: Cow<'a, str>,
    format: Option<TextFormat>,
    action: Action<'a>,
}

enum Foreground<'a> {
    Color(Color32),
    Producer(Box<dyn Fn(&Ui) -> Color32 + 'a>),
}

enum LineHeight {
    Em(f32),
    Points(f32),
}

/// A paragraph with Miuix typography. Explicit options override the base
/// style regardless of builder order. A span may supply its own format.
#[must_use = "Add the text to a Ui with ui.add(text) or text.show(ui)"]
pub struct Text<'a> {
    runs: Vec<Run<'a>>,
    style: Option<TextStyle>,
    style_color: Option<Color32>,
    foreground: Option<Foreground<'a>>,
    size: Option<f32>,
    weight: Option<FontWeight>,
    family: Option<FontFamily>,
    italic: bool,
    spacing: f32,
    underline: bool,
    strikethrough: bool,
    align: Align,
    justify: bool,
    line_height: Option<LineHeight>,
    overflow: TextOverflow,
    soft_wrap: bool,
    selectable: bool,
    min_lines: usize,
    max_lines: usize,
    auto_size: Option<(f32, f32, f32)>,
    width: Option<f32>,
    on_layout: Option<OnLayout<'a>>,
}

impl<'a> Text<'a> {
    /// Use the main role from [TextStyles::of] at layout time, with soft
    /// wrapping and clipping by default.
    pub fn new(text: impl Into<Cow<'a, str>>) -> Self {
        Self {
            runs: vec![Run {
                text: text.into(),
                format: None,
                action: Action::None,
            }],
            style: None,
            style_color: None,
            foreground: None,
            size: None,
            weight: None,
            family: None,
            italic: false,
            spacing: 0.,
            underline: false,
            strikethrough: false,
            align: Align::LEFT,
            justify: false,
            line_height: None,
            overflow: TextOverflow::Clip,
            soft_wrap: true,
            selectable: false,
            min_lines: 1,
            max_lines: usize::MAX,
            auto_size: None,
            width: None,
            on_layout: None,
        }
    }

    /// Replace the theme's main role. Individual attributes take precedence.
    pub fn style(mut self, style: TextStyle) -> Self {
        self.style = Some(style);
        self
    }

    /// Set a base color between the explicit foreground and local content color.
    pub fn style_color(mut self, color: Color32) -> Self {
        self.style_color = Some(color);
        self
    }

    pub fn color(mut self, color: Color32) -> Self {
        self.foreground = Some(Foreground::Color(color));
        self
    }

    /// Evaluate a changing foreground once per layout, including auto sizing.
    pub fn color_producer(mut self, producer: impl Fn(&Ui) -> Color32 + 'a) -> Self {
        self.foreground = Some(Foreground::Producer(Box::new(producer)));
        self
    }

    pub fn font_size(mut self, points: f32) -> Self {
        assert!(points.is_finite() && points > 0.);
        self.size = Some(points);
        self
    }

    pub fn font_weight(mut self, weight: FontWeight) -> Self {
        self.weight = Some(weight);
        self
    }

    /// An installed egui family overrides the Miuix face for the chosen weight.
    pub fn font_family(mut self, family: FontFamily) -> Self {
        self.family = Some(family);
        self
    }

    pub fn italic(mut self, italic: bool) -> Self {
        self.italic = italic;
        self
    }

    /// Additional tracking in logical points. Negative values tighten spacing.
    pub fn letter_spacing(mut self, points: f32) -> Self {
        assert!(points.is_finite());
        self.spacing = points;
        self
    }

    pub fn underline(mut self, underline: bool) -> Self {
        self.underline = underline;
        self
    }

    pub fn strikethrough(mut self, strikethrough: bool) -> Self {
        self.strikethrough = strikethrough;
        self
    }

    pub fn text_align(mut self, align: Align) -> Self {
        self.align = align;
        self
    }

    /// Stretch word-wrapped lines to the available width.
    pub fn justify(mut self, justify: bool) -> Self {
        self.justify = justify;
        self
    }

    /// Set a relative line height, in em, as in [TextStyle::line_height].
    pub fn line_height(mut self, em: f32) -> Self {
        assert!(em.is_finite() && em > 0.);
        self.line_height = Some(LineHeight::Em(em));
        self
    }

    /// Set an absolute line height that stays fixed during auto sizing.
    pub fn line_height_points(mut self, points: f32) -> Self {
        assert!(points.is_finite() && points > 0.);
        self.line_height = Some(LineHeight::Points(points));
        self
    }

    pub fn overflow(mut self, overflow: TextOverflow) -> Self {
        self.overflow = overflow;
        self
    }

    /// Explicit newlines still separate paragraphs with soft wrapping disabled.
    pub fn soft_wrap(mut self, enabled: bool) -> Self {
        self.soft_wrap = enabled;
        self
    }

    /// Reserve space for at least this many lines. Must be in `1..=max_lines`.
    pub fn min_lines(mut self, count: usize) -> Self {
        self.min_lines = count;
        self
    }

    /// Limit visible lines. Must be greater than or equal to `min_lines`.
    pub fn max_lines(mut self, count: usize) -> Self {
        self.max_lines = count;
        self
    }

    /// Select the largest fitting size on a grid beginning at `min`, in points.
    /// Takes precedence over the style and [Self::font_size].
    pub fn auto_size(mut self, min: f32, max: f32, step: f32) -> Self {
        assert!(min > 0. && max >= min && max.is_finite() && step > 0. && step.is_finite());
        self.auto_size = Some((min, max, step));
        self
    }

    /// Request an exact column width, limited by the surrounding layout.
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width.max(0.));
        self
    }

    /// Observe the final measurement once, before the paragraph is painted.
    pub fn on_text_layout(mut self, callback: impl FnOnce(&TextLayoutResult) + 'a) -> Self {
        self.on_layout = Some(Box::new(callback));
        self
    }

    /// Opt in to mouse drag selection and copying within this paragraph.
    /// Defaults to false.
    ///
    /// Selection uses the measured Miuix layout with egui's text painter.
    /// Links keep their own click targets. Touch, scrolling and other widgets'
    /// drag gestures take priority. Only a nonempty range is copied.
    /// Paragraphs with inline widgets skip selection because the
    /// layout contains placeholder glyphs instead of their accessible labels.
    /// Text inside the widget can have its own selection. Copying a range
    /// that includes an ellipsis preserves the visible marker.
    ///
    /// ```
    /// # fn example(ui: &mut egui::Ui) {
    /// ui.add(miuix::Text::new("Build 42").selectable(true));
    /// # }
    /// ```
    pub fn selectable(mut self, selectable: bool) -> Self {
        self.selectable = selectable;
        self
    }

    /// Append more text with the paragraph's style.
    pub fn append(mut self, text: impl Into<Cow<'a, str>>) -> Self {
        self.runs.push(Run {
            text: text.into(),
            format: None,
            action: Action::None,
        });
        self
    }

    /// Append a fully formatted span. A placeholder color inherits the foreground.
    pub fn span(mut self, text: impl Into<Cow<'a, str>>, format: TextFormat) -> Self {
        self.runs.push(Run {
            text: text.into(),
            format: Some(format),
            action: Action::None,
        });
        self
    }

    /// Add an underlined link in the Miuix primary color.
    pub fn link(self, label: impl Into<Cow<'a, str>>, action: impl FnOnce(&Ui) + 'a) -> Self {
        self.styled_link(label, None, action)
    }

    /// Add a clickable range, retaining an explicit format when supplied.
    pub fn styled_link(
        mut self,
        label: impl Into<Cow<'a, str>>,
        format: Option<TextFormat>,
        action: impl FnOnce(&Ui) + 'a,
    ) -> Self {
        self.runs.push(Run {
            text: label.into(),
            format,
            action: Action::Link(Box::new(action)),
        });
        self
    }

    /// Ask the host to open a URL when the link is activated.
    pub fn url(self, label: impl Into<Cow<'a, str>>, url: impl Into<String>) -> Self {
        let url = url.into();
        self.link(label, move |ui| {
            ui.ctx().open_url(egui::OpenUrl::new_tab(url));
        })
    }

    /// Embed a child UI at the current text position. The accessibility label
    /// substitutes `alternate_text` for the inline object.
    pub fn inline_content(
        mut self,
        alternate_text: impl Into<Cow<'a, str>>,
        size: Vec2,
        content: impl FnOnce(&mut Ui) + 'a,
    ) -> Self {
        assert!(size.is_finite() && size.x > 0. && size.y > 0.);
        self.runs.push(Run {
            text: alternate_text.into(),
            format: None,
            action: Action::Inline(size, Box::new(content)),
        });
        self
    }

    /// Allocate and paint this paragraph, returning the native response and metrics.
    pub fn show(mut self, ui: &mut Ui) -> TextOutput {
        let mut layout = self.layout(ui, ui.available_size());
        let sense = if ui.memory(|m| m.options.screen_reader) {
            Sense::focusable_noninteractive()
        } else {
            Sense::hover()
        };
        let selectable = self.selectable
            && ui.is_enabled()
            && !self
                .runs
                .iter()
                .any(|run| matches!(run.action, Action::Inline(..)));
        let mut response = ui.allocate_response(layout.size, sense);
        response.intrinsic_size = Some(layout.galley.intrinsic_size());
        response.widget_info(|| {
            let label: String = self.runs.iter().map(|r| r.text.as_ref()).collect();
            WidgetInfo::labeled(WidgetType::Label, response.enabled(), label)
        });
        // A justified parent (including add_sized) can enlarge the text box.
        let extra = response.rect.size() - layout.size;
        layout.size = response.rect.size();
        layout.offset += vec2(self.align.to_factor() * extra.x, extra.y * 0.5);
        layout.first_baseline += extra.y * 0.5;
        layout.last_baseline += extra.y * 0.5;
        if let Some(callback) = self.on_layout.take() {
            callback(&layout);
        }
        let origin = response.rect.min + layout.offset;
        let clip = match self.overflow {
            TextOverflow::Visible => ui.clip_rect(),
            _ => ui.clip_rect().intersect(response.rect),
        };
        let painter = ui.painter().with_clip_rect(clip);
        if selectable {
            if clip.is_positive() {
                let mut galley = layout.galley.clone();
                select_text(ui, &response, origin, &mut galley);
                painter.galley(origin, galley, ui.visuals().text_color());
            }
        } else {
            crate::typography::paint_galley(
                &painter,
                origin,
                layout.galley.clone(),
                ui.visuals().text_color(),
            );
        }
        if self.runs.len() > 1 {
            self.actions(ui, &mut response, &layout, origin, clip);
        }
        TextOutput { response, layout }
    }

    fn actions(
        self,
        ui: &mut Ui,
        response: &mut Response,
        layout: &TextLayoutResult,
        origin: Pos2,
        clip: Rect,
    ) {
        let mut start = 0;
        for (i, run) in self.runs.into_iter().enumerate() {
            let len = if matches!(run.action, Action::Inline(..)) {
                1
            } else {
                run.text.chars().count()
            };
            let range = start..start + len;
            start += len;
            match run.action {
                Action::None => {}
                Action::Link(action) => {
                    let mut clicked = false;
                    for (n, rect) in layout.run_rects(range, origin).into_iter().enumerate() {
                        let rect = rect.intersect(clip);
                        if !rect.is_positive() {
                            continue;
                        }
                        let id = response.id.with(("link", i, n));
                        let hit = ui
                            .interact(rect, id, Sense::click())
                            .on_hover_cursor(CursorIcon::PointingHand);
                        hit.widget_info(|| {
                            WidgetInfo::labeled(WidgetType::Link, hit.enabled(), run.text.as_ref())
                        });
                        if hit.has_focus() {
                            ui.painter().rect_stroke(
                                rect,
                                2.,
                                Stroke::new(1.0_f32, Palette::of(ui).primary),
                                egui::StrokeKind::Inside,
                            );
                        }
                        clicked |= hit.clicked();
                        *response |= hit;
                    }
                    if clicked {
                        action(ui);
                    }
                }
                Action::Inline(size, content) => {
                    if let Some(rect) = layout.run_rects(range, origin).first() {
                        let rect = Rect::from_center_size(rect.center(), size);
                        let mut child = ui.new_child(
                            UiBuilder::new()
                                .id_salt(("inline", response.id, i))
                                .max_rect(rect),
                        );
                        child.set_clip_rect(clip.intersect(rect));
                        content(&mut child);
                    }
                }
            }
        }
    }
}

// Observe mouse motion without claiming the parent's click or pager gestures.
// The shared egui label selection would copy a whole label on an empty click
// and append that command after the host's own copy at the end of the pass.
fn select_text(ui: &Ui, response: &Response, origin: Pos2, galley: &mut Arc<Galley>) {
    use egui::text_selection::{CCursorRange, visuals::paint_text_selection};

    let ctx = ui.ctx();
    if response.hovered() {
        ctx.set_cursor_icon(CursorIcon::Text);
    }
    let key = response
        .id
        .with(("miuix.text.selection", ctx.viewport_id()));
    let last = ui.data_mut(|d| d.remove_temp::<(u64, u64, CCursorRange)>(key));
    let pressed = ui.input(|i| i.pointer.primary_pressed()) && response.contains_pointer();
    if (!pressed && last.is_none()) || ctx.dragged_id().is_some() {
        return;
    }
    let frame = ctx.cumulative_frame_nr();
    // A narrower slot can change the visible range without changing the job text.
    let truncation = galley
        .elided
        .then(|| (galley.end().index, galley.job.wrap.overflow_character));
    let text = egui::Id::new((galley.text(), truncation)).value();
    let from_global = ctx
        .layer_transform_from_global(response.layer_id)
        .unwrap_or_default();
    let cursor = |pos: Pos2| galley.cursor_from_pos(from_global * pos - origin);
    let range = ui.input(|i| {
        if !i.focused || i.any_touches() || i.key_pressed(egui::Key::Escape) {
            return None;
        }
        if i.pointer.any_pressed() {
            return (pressed && i.pointer.primary_down())
                .then_some(CCursorRange::one(cursor(i.pointer.press_origin()?)));
        }
        let (previous, content, mut range) = last?;
        if frame.wrapping_sub(previous) > 1 || content != text {
            return None;
        }
        if (i.pointer.primary_down() || i.pointer.primary_released())
            && i.pointer.is_decidedly_dragging()
        {
            range.primary = cursor(i.pointer.interact_pos()?);
        }
        (!range.is_empty() || i.pointer.primary_down()).then_some(range)
    });
    let Some(range) = range else { return };
    ui.data_mut(|d| d.insert_temp(key, (frame, text, range)));
    if range.is_empty() {
        return;
    }
    if ui.input(|i| i.events.contains(&egui::Event::Copy))
        && ui.memory(|m| m.focused().is_none_or(|id| id == response.id))
        && !ui.output(|o| {
            o.commands.iter().any(|c| {
                matches!(
                    c,
                    egui::OutputCommand::CopyText(_) | egui::OutputCommand::CopyImage(_)
                )
            })
        })
    {
        // End elision replaces a glyph in the row but leaves the original
        // source in the job. Cursor indices count visible glyphs and hard breaks.
        let selected = if galley.elided {
            let chars = range.as_sorted_char_range();
            galley
                .rows
                .iter()
                .flat_map(|row| {
                    row.glyphs
                        .iter()
                        .map(|g| g.chr)
                        .chain(row.ends_with_newline.then_some('\n'))
                })
                .skip(chars.start)
                .take(chars.len())
                .collect()
        } else {
            range.slice_str(galley.text()).to_owned()
        };
        ctx.copy_text(selected);
    }
    paint_text_selection(galley, ui.visuals(), &range, None);
}

impl Widget for Text<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        self.show(ui).response
    }
}
