// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
//
// Rust adaptation of GlassTextField.kt and basic/TextField.kt.

use super::{available_width, outline};
use crate::controls::reading_rtl;
use crate::glass_search::hint;
use crate::input::transform::{self, EditCheck};
use crate::{
    Colors, GlassSurface, Palette, Symbol,
    geometry::squircle_shape,
    motion::spring,
    typography::{TextStyle, TextStyles, paint_galley, uses_platform_metrics},
};
use egui::{
    Align, Color32, FontId, Id, Layout, Margin, Rect, Response, RichText, ScrollArea, Shape,
    Stroke, TextBuffer, TextEdit, TextureId, Ui, UiBuilder, Vec2, Widget, cache::FramePublisher,
    pos2, scroll_area::ScrollBarVisibility, text::CCursorRange, text_edit::TextEditState, vec2,
};
use std::sync::Arc;

const FONT: f32 = 17.;
const FLOATING: f32 = 10.;
const ICON: f32 = 24.;
const EDITOR_MIN: f32 = 24.;

type Slot<'a> = Box<dyn FnOnce(&mut Ui) + 'a>;
type Transform<'a> = Box<dyn Fn(&str) -> String + 'a>;

/// A Miuix glass text field. An empty field can display a placeholder with
/// [`Self::hint`] or a label that rises above the value with [`Self::label`].
/// The default grows vertically as the user types. The response preserves the
/// editor ID, focus, selection and change notifications of [`TextEdit`].
#[must_use = "Add the text field with ui.add(...)"]
pub struct GlassTextField<'a> {
    text: &'a mut String,
    id: Option<Id>,
    state: Option<&'a mut TextEditState>,
    enabled: bool,
    label: &'a str,
    placeholder: bool,
    texture: Option<TextureId>,
    width: Option<f32>,
    radius: f32,
    margin: [i8; 2],
    single: bool,
    lines: [usize; 2],
    offset: Option<&'a mut f32>,
    transform: Option<Transform<'a>>,
    display: Option<Box<dyn Fn(char) -> char + 'a>>,
    done: bool,
    action: Option<Box<dyn FnOnce() + 'a>>,
    password: bool,
    read_only: bool,
    limit: usize,
    reject_limit: Option<usize>,
    accept: Option<fn(&str) -> bool>,
    edit_check: Option<Box<EditCheck<'a>>>,
    suffix: Option<&'a str>,
    leading: Option<Symbol>,
    trailing: Option<Symbol>,
    leading_slot: Option<Slot<'a>>,
    trailing_slot: Option<Slot<'a>>,
    ink: Option<Color32>,
    cursor: Option<Color32>,
    font: Option<FontId>,
    background: Option<Color32>,
    label_color: Option<Color32>,
    border: Option<Color32>,
}

impl<'a> GlassTextField<'a> {
    pub fn new(text: &'a mut String) -> Self {
        Self {
            text,
            id: None,
            state: None,
            enabled: true,
            label: "",
            placeholder: false,
            texture: None,
            width: None,
            radius: 16.,
            margin: [16, 16],
            single: false,
            lines: [1, usize::MAX],
            offset: None,
            transform: None,
            display: None,
            done: false,
            action: None,
            password: false,
            read_only: false,
            limit: usize::MAX,
            reject_limit: None,
            accept: None,
            edit_check: None,
            suffix: None,
            leading: None,
            trailing: None,
            leading_slot: None,
            trailing_slot: None,
            ink: None,
            cursor: None,
            font: None,
            background: None,
            label_color: None,
            border: None,
        }
    }

    /// Keep focus and selection across changes to sibling widgets.
    pub fn id(mut self, id: Id) -> Self {
        self.id = Some(id);
        self
    }

    /// Supply and receive the native editing state, including the selection.
    pub fn state(mut self, state: &'a mut TextEditState) -> Self {
        self.state = Some(state);
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn font(mut self, font: FontId) -> Self {
        self.font = Some(font);
        self
    }

    /// Show the hint only when empty.
    pub fn hint(mut self, hint: &'a str) -> Self {
        self.label = hint;
        self.placeholder = true;
        self
    }

    /// Show a 17-point label when empty and a 10-point label above the value.
    pub fn label(mut self, label: &'a str) -> Self {
        self.label = label;
        self.placeholder = false;
        self
    }

    pub fn backdrop_texture(mut self, id: TextureId) -> Self {
        self.texture = Some(id);
        self
    }

    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    pub fn corner_radius(mut self, points: f32) -> Self {
        self.radius = points.max(0.);
        self
    }

    pub fn inside_margin(mut self, horizontal: i8, vertical: i8) -> Self {
        self.margin = [horizontal.max(0), vertical.max(0)];
        self
    }

    /// Scroll horizontally and surrender focus on Enter.
    pub fn single_line(mut self, enabled: bool) -> Self {
        self.single = enabled;
        self
    }

    /// Reserve at least this many rows, bounded by the configured maximum.
    pub fn min_lines(mut self, count: usize) -> Self {
        self.lines[0] = count.max(1);
        self
    }

    /// Scroll vertically after this many rows. Single-line mode takes precedence.
    pub fn max_lines(mut self, count: usize) -> Self {
        self.lines[1] = count.max(1);
        self
    }

    /// Supply and receive the vertical offset in points for bounded multiline text.
    pub fn scroll_offset(mut self, offset: &'a mut f32) -> Self {
        self.offset = Some(offset);
        self
    }

    /// Rewrite typed text, paste and committed IME insertions before validation.
    /// An empty result rejects that insertion and preserves the selection.
    pub fn input_transformation(mut self, transform: impl Fn(&str) -> String + 'a) -> Self {
        self.transform = Some(Box::new(transform));
        self
    }

    /// Map each displayed character independently, preserving cursor offsets
    /// and the original text on copy. Line breaks and passwords are excluded.
    pub fn output_transformation(mut self, transform: impl Fn(char) -> char + 'a) -> Self {
        self.display = Some(Box::new(transform));
        self
    }

    /// Submit on Enter and release focus, including after a custom action.
    /// Shift+Enter still inserts a line break in a multiline field.
    pub fn done(mut self, enabled: bool) -> Self {
        self.done = enabled;
        self
    }

    /// Handle plain Enter without inserting a newline. Focus stays in the
    /// field unless [Self::done] is enabled or the callback moves it.
    /// IME confirmation and read-only editors do not dispatch an action.
    pub fn on_keyboard_action(mut self, action: impl FnOnce() + 'a) -> Self {
        self.action = Some(Box::new(action));
        self
    }

    /// Mask the text and use the single-line editor's password protections.
    pub fn password(mut self, enabled: bool) -> Self {
        self.password = enabled;
        self
    }

    /// Keep the value selectable and copyable while preventing changes.
    pub fn read_only(mut self, enabled: bool) -> Self {
        self.read_only = enabled;
        self
    }

    /// Truncate insertions at a complete grapheme within this scalar limit.
    /// Use [Self::max_length_reject] for whole-edit rejection in UTF-16 units.
    pub fn char_limit(mut self, count: usize) -> Self {
        self.limit = count;
        self
    }

    /// Reject the entire edit when the result would exceed this UTF-16 length.
    /// Unlike char_limit this preserves the selected range on a failed paste.
    pub fn max_length_reject(mut self, limit: usize) -> Self {
        self.reject_limit = Some(limit);
        self
    }

    /// Validate each complete insertion, including paste and IME edits.
    pub fn accept_insertion(mut self, predicate: fn(&str) -> bool) -> Self {
        self.accept = Some(predicate);
        self
    }

    /// Validate a complete edit after insertion transforms and length checks.
    /// The arguments are the old text and selection, then the proposed text
    /// and selection, in character indices. Rejecting preserves the original
    /// selection, text and undo history. IME preedit is not committed text.
    pub fn accept_edit(
        mut self,
        predicate: impl Fn(&str, CCursorRange, &str, CCursorRange) -> bool + 'a,
    ) -> Self {
        self.edit_check = Some(Box::new(predicate));
        self
    }

    /// Render an uneditable suffix in the trailing slot, e.g. a percent sign.
    pub fn suffix(mut self, text: &'a str) -> Self {
        self.suffix = (!text.is_empty()).then_some(text);
        self.trailing = None;
        self.trailing_slot = None;
        self
    }

    pub fn leading_icon(mut self, icon: Symbol) -> Self {
        self.leading = Some(icon);
        self.leading_slot = None;
        self
    }

    pub fn trailing_icon(mut self, icon: Symbol) -> Self {
        self.suffix = None;
        self.trailing = Some(icon);
        self.trailing_slot = None;
        self
    }

    /// Measure and place independent leading content at the start of the field.
    pub fn leading_content(mut self, slot: impl FnOnce(&mut Ui) + 'a) -> Self {
        self.leading = None;
        self.leading_slot = Some(Box::new(slot));
        self
    }

    /// Place an independent action at the end, e.g. a password visibility toggle.
    pub fn trailing_content(mut self, slot: impl FnOnce(&mut Ui) + 'a) -> Self {
        self.trailing = None;
        self.suffix = None;
        self.trailing_slot = Some(Box::new(slot));
        self
    }

    pub fn text_color(mut self, color: Color32) -> Self {
        self.ink = Some(color);
        self
    }

    pub fn cursor_color(mut self, color: Color32) -> Self {
        self.cursor = Some(color);
        self
    }

    pub fn background_color(mut self, color: Color32) -> Self {
        self.background = Some(color);
        self
    }

    pub fn label_color(mut self, color: Color32) -> Self {
        self.label_color = Some(color);
        self
    }

    pub fn border_color(mut self, color: Color32) -> Self {
        self.border = Some(color);
        self
    }
}

type DisplayMap<'a> = &'a dyn Fn(char) -> char;

fn displayed(text: &str, map: Option<DisplayMap<'_>>) -> String {
    match map {
        None => text.to_owned(),
        Some(map) => text
            .chars()
            .map(|ch| {
                if matches!(ch, '\r' | '\n') {
                    ch
                } else {
                    map(ch)
                }
            })
            .collect(),
    }
}

// TextEdit aligns the galley as a whole. Align the shorter lines too, using
// the same local coordinates for glyphs, cursor lookup and pointer hits.
// Moving only PlacedRow::pos leaves egui's vertical cursor navigation behind.
fn align_rows_to_end(galley: &mut Arc<egui::Galley>) {
    if galley.rows.len() < 2 {
        return;
    }
    let galley = Arc::make_mut(galley);
    let width = galley.size().x;
    let mut bounds = Rect::NOTHING;
    for placed in &mut galley.rows {
        let dx = width - placed.size.x;
        if dx > 0. {
            let row = Arc::make_mut(&mut placed.row);
            row.size.x = width;
            for glyph in &mut row.glyphs {
                glyph.pos.x += dx;
            }
            let delta = vec2(dx, 0.);
            row.visuals.mesh.translate(delta);
            row.visuals.mesh_bounds = row.visuals.mesh_bounds.translate(delta);
        }
        bounds |= placed.visuals.mesh_bounds.translate(placed.pos.to_vec2());
    }
    galley.mesh_bounds = bounds;
}

fn slot(ui: &mut Ui, id: Id, rect: Rect, trailing: bool, enabled: bool, content: Slot<'_>) -> Vec2 {
    if !rect.is_positive() {
        return Vec2::ZERO;
    }
    let rtl = reading_rtl(ui);
    let layout = if trailing != rtl {
        Layout::right_to_left(Align::Center)
    } else {
        Layout::left_to_right(Align::Center)
    };
    let mut child = ui.new_child(
        UiBuilder::new()
            .id_salt((id, trailing))
            .ui_stack_info(crate::menus::direction_info(rtl))
            .max_rect(rect)
            .layout(layout),
    );
    child.shrink_clip_rect(rect);
    if !enabled {
        child.disable();
    }
    content(&mut child);
    let measured = child.min_size();
    vec2(measured.x.min(rect.width()), measured.y)
}

fn defaults(c: &Colors) -> (Color32, Color32) {
    let [r, g, b, _] = egui::Rgba::from(c.background).to_rgba_unmultiplied();
    let dark = 0.2126 * r + 0.7152 * g + 0.0722 * b < 0.5;
    let tone = c.on_background.to_opaque();
    (
        tone.gamma_multiply_u8(if dark { 26 } else { 24 }),
        tone.gamma_multiply(if dark { 0.5 } else { 0.45 }),
    )
}

impl Widget for GlassTextField<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let c = Colors::of(ui);
        let enabled = self.enabled && ui.is_enabled();
        let (base, tint) = defaults(&c);
        let background = self.background.unwrap_or(base);
        let label = self.label_color.unwrap_or(tint);
        let ink = self
            .ink
            .or(ui.visuals().override_text_color)
            .unwrap_or(c.on_background);
        let accent = self.border.unwrap_or(c.primary);
        let width = available_width(ui, self.width);
        let single = self.single || self.password;
        let max_lines = if single { 1 } else { self.lines[1] };
        let min_lines = self.lines[0].min(max_lines);
        let bounded = !single && max_lines < usize::MAX;
        let [horizontal, vertical] = self.margin;
        let font = self
            .font
            .unwrap_or_else(|| TextStyles::of(ui).main.font_id(ui));
        let line_height = ui.fonts(|fonts| fonts.row_height(&font));
        let vertical_pad = 2. * f32::from(vertical);
        let min_height = line_height * min_lines as f32 + vertical_pad;
        let id = self
            .id
            .unwrap_or_else(|| ui.next_auto_id().with("glass_edit"));
        // Only custom slots can paint before we know the outer height.
        // Ordinary fields need no empty draw commands in a clipped list.
        let custom = self.leading_slot.is_some() || self.trailing_slot.is_some();
        let layer = custom.then(|| ui.painter().add(Shape::Noop));
        let backdrop = (custom && self.texture.is_some()).then(|| ui.painter().add(Shape::Noop));
        let suffix = self.suffix.map(|text| {
            ui.painter()
                .layout_no_wrap(text.into(), font.clone(), c.on_surface_variant_actions)
        });
        // Slot content supplies its own padding. Measure actions independently
        // and shrink empty side margins before sacrificing a visible action.
        let slot_key = id.with("slot_height");
        let previous = if custom {
            ui.memory_mut(|m| {
                m.caches
                    .cache::<FramePublisher<Id, f32>>()
                    .get(&slot_key)
                    .copied()
            })
            .unwrap_or(min_height)
        } else {
            min_height
        };
        let mut available = ui.available_rect_before_wrap();
        match ui.layout().main_dir() {
            egui::Direction::TopDown => available.max.y = available.top() + previous,
            egui::Direction::BottomUp => available.min.y = available.bottom() - previous,
            egui::Direction::LeftToRight => available.max.x = available.left() + width,
            egui::Direction::RightToLeft => available.min.x = available.right() - width,
        }
        let estimate = ui
            .layout()
            .align_size_within_rect(vec2(width, previous), available);
        let room = (width - EDITOR_MIN).max(0.);
        let rtl = reading_rtl(ui);
        let has_start = self.leading.is_some() || self.leading_slot.is_some();
        let reserve = if has_start && room >= ICON * 2. {
            ICON
        } else {
            0.
        };
        let mut end = Vec2::ZERO;
        if let Some(content) = self.trailing_slot {
            let mut area = estimate;
            if rtl {
                area.max.x = area.left() + room - reserve;
            } else {
                area.min.x = area.right() - room + reserve;
            }
            end = slot(ui, id, area, true, enabled, content);
        } else if let Some(g) = &suffix {
            if g.size().x <= room {
                end = vec2(
                    (g.size().x.ceil() + f32::from(horizontal)).min(room),
                    g.size().y,
                );
            }
        } else if self.trailing.is_some() && room >= ICON {
            end = Vec2::splat(ICON);
        }
        let remaining = room - end.x;
        let mut start = Vec2::ZERO;
        if let Some(content) = self.leading_slot {
            let mut area = estimate;
            if rtl {
                area.min.x = area.right() - remaining;
            } else {
                area.max.x = area.left() + remaining;
            }
            start = slot(ui, id, area, false, enabled, content);
        } else if self.leading.is_some() && remaining >= ICON {
            start = Vec2::splat(ICON);
        }
        let (left, right) = if rtl { (end, start) } else { (start, end) };
        let sides = i8::from(left.x == 0.) + i8::from(right.x == 0.);
        let pad = horizontal.min(((remaining - start.x).max(0.) / f32::from(sides.max(1))) as i8);
        let mut margin = Margin {
            left: if left.x == 0. { pad } else { 0 },
            right: if right.x == 0. { pad } else { 0 },
            top: 0,
            bottom: 0,
        };
        let text_width = (width - left.x - right.x - margin.sum().x).max(EDITOR_MIN);
        if let Some(state) = self.state.as_deref() {
            TextEdit::store_state(ui.ctx(), id, state.clone());
        }
        let can_edit = enabled && !self.read_only;
        let mut preview = transform::preview(ui, id, self.text, can_edit, self.password);
        let visible = preview
            .as_ref()
            .map_or(self.text.as_str(), |p| p.text.as_str());
        let map = self.display.as_deref().filter(|_| !self.password);
        let natural = if single || visible.is_empty() {
            line_height
        } else {
            ui.painter()
                .layout(displayed(visible, map), font.clone(), ink, text_width)
                .size()
                .y
        };
        let height = natural.clamp(
            min_lines as f32 * line_height,
            max_lines as f32 * line_height,
        );
        let outer = (height + vertical_pad).max(left.y).max(right.y);
        let (_, rect) = ui.allocate_space(vec2(width, outer));
        let paint = ui.is_rect_visible(rect);
        if custom {
            ui.memory_mut(|m| {
                m.caches
                    .cache::<FramePublisher<Id, f32>>()
                    .set(slot_key, outer)
            });
            // The first measurement may wrap differently after the actions
            // claim their widths. Resolve their centers on the next pass.
            if paint && (outer - previous).abs() > 0.1 {
                ui.ctx().request_repaint();
            }
        }
        if !enabled {
            ui.memory_mut(|m| m.surrender_focus(id));
        }
        if paint {
            let add = |slot, shape| {
                if let Some(index) = slot {
                    ui.painter().set(index, shape);
                } else {
                    ui.painter().add(shape);
                }
            };
            if let Some(texture) = self.texture {
                add(
                    layer,
                    GlassSurface::new()
                        .backdrop_texture(texture)
                        .corner_radius(self.radius)
                        .shadow(false)
                        .stroke(false)
                        .popup_face(ui.painter(), Palette::of(ui), rect),
                );
            }
            add(
                backdrop.or(layer),
                squircle_shape(rect, self.radius, background),
            );
        }
        let painter = ui.painter_at(rect);
        if paint
            && let Some(galley) = suffix
            && end.x > 0.
        {
            let x = if rtl {
                rect.left() + end.x - galley.size().x
            } else {
                rect.right() - end.x
            };
            let pos = pos2(x, rect.center().y - galley.size().y * 0.5);
            paint_galley(&painter, pos, galley, label);
        }
        let (left_icon, right_icon) = if rtl {
            (self.trailing, self.leading)
        } else {
            (self.leading, self.trailing)
        };
        for (icon, space, x) in [
            (left_icon, left.x, rect.left() + ICON / 2.),
            (right_icon, right.x, rect.right() - ICON / 2.),
        ] {
            if let Some(icon) = icon.filter(|_| paint && space > 0.) {
                icon.paint(
                    &painter,
                    Rect::from_center_size(pos2(x, rect.center().y), Vec2::splat(ICON)),
                    label,
                );
            }
        }
        let has_label = !self.placeholder && !self.label.is_empty();
        let floating = has_label && !visible.is_empty();
        let empty = visible.is_empty();
        let offset = vertical / 2;
        let mut edit_rect = rect.shrink2(vec2(0., (outer - height - vertical_pad) / 2.));
        edit_rect.min.x += left.x;
        edit_rect.max.x -= right.x;
        if bounded {
            edit_rect = edit_rect.shrink2(vec2(0., f32::from(vertical)));
            if floating {
                edit_rect = edit_rect.translate(vec2(0., f32::from(offset)));
            }
        } else {
            margin.top = vertical.saturating_add(if floating { offset } else { 0 });
            margin.bottom = vertical - (margin.top - vertical);
        }
        let mut child = ui.new_child(
            UiBuilder::new()
                .id_salt(id)
                .max_rect(edit_rect)
                .layout(Layout::top_down(Align::Min)),
        );
        child.shrink_clip_rect(edit_rect);
        if !self.enabled {
            let opacity = child.opacity();
            child.disable();
            child.set_opacity(opacity);
        }
        let visuals = child.visuals_mut();
        visuals.selection.bg_fill = accent.gamma_multiply(0.22);
        visuals.selection.stroke.color = accent;
        visuals.text_cursor.stroke.color = self.cursor.unwrap_or(accent);
        let layout = |ui: &Ui, value: &str, width: f32| {
            let text = if self.password {
                std::iter::repeat_n(
                    egui::epaint::text::PASSWORD_REPLACEMENT_CHAR,
                    value.chars().count(),
                )
                .collect()
            } else {
                displayed(value, map)
            };
            if single {
                ui.painter()
                    .layout_job(egui::text::LayoutJob::simple_singleline(
                        text,
                        font.clone(),
                        ink,
                    ))
            } else {
                let mut galley = ui.painter().layout(text, font.clone(), ink, width);
                if rtl {
                    align_rows_to_end(&mut galley);
                }
                galley
            }
        };
        let batch = if enabled {
            transform::filter(
                &child,
                id,
                self.text,
                transform::Rules {
                    read_only: self.read_only,
                    password: self.password,
                    pending: preview.is_some(),
                    margin,
                    single,
                    enter_inserts: !single && !self.done && self.action.is_none(),
                    char_limit: self.limit,
                    limit: self.reject_limit,
                    accept: self.accept,
                    edit: self.edit_check.as_deref(),
                    transform: self.transform.as_deref(),
                },
                |value| layout(ui, value, text_width),
            )
        } else {
            None
        };
        let mut borrowed;
        let mut editable;
        let buffer: &mut dyn TextBuffer = if self.read_only {
            borrowed = self.text.as_str();
            &mut borrowed
        } else if let Some(preview) = &mut preview {
            &mut preview.text
        } else {
            editable = transform::Buffer(self.text);
            &mut editable
        };
        let mut layouter =
            |ui: &Ui, text: &dyn TextBuffer, width: f32| layout(ui, text.as_str(), width);
        let mut edit = if single {
            TextEdit::singleline(buffer)
        } else {
            TextEdit::multiline(buffer).desired_rows(min_lines)
        }
        .id(id)
        .frame(false)
        .horizontal_align(if rtl { Align::Max } else { Align::Min })
        .interactive(enabled)
        .password(self.password)
        .font(font.clone())
        .margin(margin)
        .text_color(ink)
        .char_limit(self.limit)
        .desired_width(f32::INFINITY)
        .return_key(None);
        let mut decoration = 0..0;
        if self.placeholder {
            let style = TextStyle::new(FONT).medium();
            // When this batch deletes the last character, use the same
            // baseline and clip as the following idle frame. Otherwise egui
            // briefly top-aligns its own hint inside the value's line box.
            if paint
                && single
                && !self.label.is_empty()
                && (empty || batch.as_ref().is_some_and(|batch| batch.clears_text))
                && uses_platform_metrics(ui)
            {
                // Paint only the decoration. TextEdit still owns selection,
                // composition, the caret and the accessible hint string.
                let bounds = edit_rect - margin;
                if bounds.is_positive() && child.is_rect_visible(bounds) {
                    let mut job = style.layout_job(&child, self.label, label, f32::INFINITY);
                    job.break_on_newline = false;
                    let galley = child.painter().layout_job(job);
                    let clip = child.clip_rect();
                    child.shrink_clip_rect(bounds);
                    decoration = hint::paint(&child, bounds, rtl, style, label, galley);
                    child.set_clip_rect(clip);
                }
                edit = edit.hint_text(hint::semantics(&child, self.label));
            } else {
                edit = edit.hint_text(
                    RichText::new(self.label)
                        .font(style.font_id(ui))
                        .color(label),
                );
            }
        }
        if map.is_some() || (rtl && !single) {
            edit = edit.layouter(&mut layouter);
        }
        let layer_id = ui.layer_id();
        let start = ui.ctx().graphics_mut(|g| g.entry(layer_id).next_idx());
        let out = if bounded {
            let mut area = ScrollArea::vertical()
                .id_salt(id.with("lines"))
                .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden)
                .auto_shrink([false, false])
                .animated(false)
                .min_scrolled_height(0.)
                .max_height(height);
            if let Some(y) = self.offset.as_deref() {
                area = area.vertical_scroll_offset(y.max(0.));
            }
            let scrolled = area.show(&mut child, |ui| edit.show(ui));
            if let Some(y) = self.offset {
                *y = scrolled.state.offset.y;
            }
            scrolled.inner
        } else {
            edit.show(&mut child)
        };
        if preview.is_none() {
            transform::remember_offset(ui, id, out.galley_pos.x - out.text_clip_rect.left());
        }
        let submit = batch.as_ref().is_some_and(|b| b.submit);
        if let Some(batch) = batch {
            ui.input_mut(|input| input.events = batch.original);
        }
        let filled = preview
            .as_ref()
            .map_or(!self.text.is_empty(), |p| !p.text.is_empty());
        if filled && !decoration.is_empty() {
            hint::hide(&child, decoration);
        }
        let state = if let Some(preview) = preview {
            TextEdit::store_state(ui.ctx(), id, preview.state.clone());
            preview.state
        } else {
            out.state
        };
        if let Some(external) = self.state {
            *external = state;
        }
        let mut response = out.response;
        if self.read_only {
            response.flags.remove(egui::response::Flags::CHANGED);
        }
        response.rect = rect;
        response.interact_rect = painter.clip_rect().intersect(edit_rect);
        if response.changed() {
            ui.ctx().request_repaint();
        }
        if submit && response.has_focus() {
            let release = self.done || (single && self.action.is_none());
            if let Some(action) = self.action {
                action();
            }
            if release && response.has_focus() {
                response.surrender_focus();
                ui.output_mut(|o| o.ime = None);
                ui.ctx().request_repaint();
            }
        }
        if has_label && floating != filled {
            // TextEdit handles input during painting. Move this editor's
            // text, caret, clip and IME anchor together on the change frame.
            let delta = vec2(0., f32::from(if filled { offset } else { -offset }));
            ui.ctx().graphics_mut(|g| {
                let list = g.entry(layer_id);
                list.transform_range(
                    start,
                    list.next_idx(),
                    egui::emath::TSTransform::from_translation(delta),
                );
            });
            if response.has_focus() {
                // IME output is already in viewport coordinates.
                let delta = delta
                    * ui.ctx()
                        .layer_transform_to_global(layer_id)
                        .unwrap_or_default()
                        .scaling;
                ui.output_mut(|o| {
                    if let Some(ime) = &mut o.ime {
                        ime.rect = ime.rect.translate(delta);
                        ime.cursor_rect = ime.cursor_rect.translate(delta);
                    }
                });
            }
        }
        // Keep TextEdit and its IME output alive while scrolled away. Hidden
        // decoration must not shape a label or run its focus/label springs.
        if !paint {
            return response;
        }
        if has_label {
            let up = spring(ui, id.with("label"), f32::from(filled)).clamp(0., 1.);
            let size = egui::lerp(FONT..=FLOATING, up);
            let mut job = egui::text::LayoutJob::simple_singleline(
                self.label.into(),
                TextStyle::new(size).medium().font_id(ui),
                label,
            );
            job.wrap = egui::text::TextWrapping::truncate_at_width(text_width);
            let galley = painter.layout_job(job);
            let position = rect.min
                + vec2(
                    if rtl {
                        rect.width() - right.x - f32::from(margin.right) - galley.size().x
                    } else {
                        left.x + f32::from(margin.left)
                    },
                    (outer - height) * 0.5 - f32::from(vertical) * 0.5 * up,
                );
            paint_galley(&painter, position, galley, label);
        }
        let focus = spring(
            ui,
            id.with("focus"),
            f32::from(enabled && response.has_focus()),
        )
        .clamp(0., 1.);
        if focus > 0. {
            outline(
                &painter,
                rect,
                self.radius,
                Stroke::new(2. * focus, crate::nav::mix_oklab(background, accent, focus)),
            );
        }
        response
    }
}

#[cfg(test)]
mod rtl_tests;
#[cfg(test)]
mod tests;
