// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
//
// Rust adaptation of GlassTextField.kt and basic/TextField.kt.

use super::available_width;
use crate::controls::reading_rtl;
use crate::glass_search::hint;
use crate::input::transform::{self, EditCheck};
use crate::input::{TextField, TextFieldLayout, TextFieldOutput};
use crate::{
    Colors, Squircle, Symbol, TextObfuscationMode,
    motion::target_spring,
    typography::{TextStyle, TextStyles, paint_galley, uses_platform_metrics},
};
use egui::emath::GuiRounding as _;
use egui::{
    Align, Color32, FontId, Id, Layout, Margin, Rect, Response, RichText, ScrollArea, Shape,
    Stroke, TextBuffer, TextEdit, TextureId, Ui, UiBuilder, Vec2, Widget, cache::FramePublisher,
    pos2, scroll_area::ScrollBarVisibility, text::CCursorRange, text_edit::TextEditState, vec2,
};
use std::sync::Arc;

mod formatted;

const FONT: f32 = 17.;
const FLOATING: f32 = 10.;
const ICON: f32 = 24.;
const EDITOR_MIN: f32 = 24.;

type Slot<'a> = Box<dyn FnOnce(&mut Ui) + 'a>;
type Transform<'a> = Box<dyn Fn(&str) -> String + 'a>;
type Formatter<'a> = Box<dyn Fn(&str, &mut TextFieldOutput) + 'a>;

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
    formatter: Option<Formatter<'a>>,
    done: bool,
    action: Option<Box<dyn FnOnce() + 'a>>,
    obfuscation: Option<TextObfuscationMode>,
    mask: char,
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
    style: Option<TextStyle>,
    on_layout: Option<Box<dyn FnOnce(TextFieldLayout) + 'a>>,
    background: Option<Color32>,
    label_color: Option<Color32>,
    border: Option<Color32>,
}

impl<'a> GlassTextField<'a> {
    pub const CORNER_RADIUS: f32 = TextField::CORNER_RADIUS;
    pub const INSIDE_MARGIN: [i8; 2] = TextField::INSIDE_MARGIN;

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
            radius: Self::CORNER_RADIUS,
            margin: Self::INSIDE_MARGIN,
            single: false,
            lines: [1, usize::MAX],
            offset: None,
            transform: None,
            display: None,
            formatter: None,
            done: false,
            action: None,
            obfuscation: None,
            mask: TextField::OBFUSCATION_CHARACTER,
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
            style: None,
            on_layout: None,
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
    /// Password fields share the selection but keep undo history private
    /// to the focused editor, including while the password is visible.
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
        self.style = None;
        self
    }

    /// Apply the Miuix input style, overriding any previous [Self::font].
    pub fn text_style(mut self, style: TextStyle) -> Self {
        self.font = None;
        self.style = Some(style);
        self
    }

    /// Inspect the final displayed layout once per egui pass. A hidden
    /// password reports only the masked galley, including while composing.
    pub fn on_text_layout(mut self, callback: impl FnOnce(TextFieldLayout) + 'a) -> Self {
        self.on_layout = Some(Box::new(callback));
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

    /// Keep the label in the empty field instead of floating it above input.
    pub fn use_label_as_placeholder(mut self, placeholder: bool) -> Self {
        self.placeholder = placeholder;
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
    /// Focus and caret changes bring the active end into view. An unchanged
    /// selection allows manual scrolling away from the caret.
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
        self.formatter = None;
        self.display = Some(Box::new(transform));
        self
    }

    /// Format nonempty input, including IME preedit, with display-only
    /// insertions and replacements. The selection and clipboard still use
    /// the original text. Supersedes [Self::output_transformation] and is
    /// bypassed by password mode. See [TextField::output_formatter].
    pub fn output_formatter(mut self, format: impl Fn(&str, &mut TextFieldOutput) + 'a) -> Self {
        self.display = None;
        self.formatter = Some(Box::new(format));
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
        self.obfuscation = enabled.then_some(TextObfuscationMode::Hidden);
        self
    }

    /// Enable password editing with a separate visibility toggle. The
    /// layout callback sees the displayed characters while revealed.
    /// See [TextField::password_with_visibility].
    pub fn password_with_visibility(self, visible: bool) -> Self {
        self.text_obfuscation_mode(if visible {
            TextObfuscationMode::Visible
        } else {
            TextObfuscationMode::Hidden
        })
    }

    /// Use single-line password editing with the selected visibility policy.
    pub fn text_obfuscation_mode(mut self, mode: TextObfuscationMode) -> Self {
        self.obfuscation = Some(mode);
        self
    }

    /// Use single-line password editing with a custom replacement character.
    pub fn text_obfuscation_character(mut self, ch: char) -> Self {
        self.obfuscation.get_or_insert(TextObfuscationMode::System);
        self.mask = ch;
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
    /// If [Self::char_limit] shortens it, also validate the nonempty prefix.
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

// Paragraph tracking fixes each glyph's start, but there is no next glyph
// to fix the last stop. For an unwrapped shaped line keep the selection,
// pointer midpoint and IME anchor on the same pen as the painted caret.
fn align_editor_end(ui: &Ui, font: &FontId, galley: &mut Arc<egui::Galley>) {
    let [line] = galley.rows.as_slice() else {
        return;
    };
    if line.glyphs.is_empty() || galley.elided || font.family == egui::FontFamily::Proportional {
        return;
    }
    let Some(end) = crate::typography::editor_advance(ui, font, galley.text()) else {
        return;
    };
    let scale = ui.pixels_per_point();
    let last = line.glyphs.last().unwrap();
    if end <= last.pos.x
        || end > galley.job.wrap.max_width
        || (end * scale).round() == (line.size.x * scale).round()
    {
        return;
    }
    let advance = end - last.pos.x;
    let galley = Arc::make_mut(galley);
    let row = Arc::make_mut(&mut galley.rows[0].row);
    row.glyphs.last_mut().unwrap().advance_width = advance;
    row.size.x = end;
    galley.rect.max.x = end;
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

// Desktop TextFieldCursor.kt draws a 1 dp line inside the text viewport.
// Keep TextEdit's native blink, clip, IME anchor and hit testing. Its IME
// rectangle includes extra space above and below the row for scrolling.
pub(crate) fn desktop_caret(
    ui: &Ui,
    start: egui::layers::ShapeIdx,
    out: &egui::text_edit::TextEditOutput,
    range: CCursorRange,
    font_height: f32,
) {
    let origin = out.galley_pos.to_vec2();
    let native = egui::text_selection::text_cursor_state::cursor_rect(
        &out.galley,
        &range.primary,
        font_height,
    )
    .translate(origin);
    let row = out.galley.pos_from_cursor(range.primary).translate(origin);
    let scale = ui.pixels_per_point();
    let width = scale.floor().max(1.) / scale;
    let left = row
        .left()
        .min(out.text_clip_rect.right() - width)
        .max(out.text_clip_rect.left());
    let x = left + width * 0.5;
    let layer = ui.layer_id();
    ui.ctx().graphics_mut(|graphics| {
        let list = graphics.entry(layer);
        for i in start.0..list.next_idx().0 {
            list.mutate_shape(egui::layers::ShapeIdx(i), |entry| {
                if let Shape::LineSegment { points, stroke } = &mut entry.shape
                    && *points == [native.center_top(), native.center_bottom()]
                {
                    if range.is_empty() {
                        // epaint snaps the center by the physical width's parity.
                        stroke.width = width;
                        *points = [pos2(x, row.top()), pos2(x, row.bottom())];
                    } else {
                        entry.shape = Shape::Noop;
                    }
                }
            });
        }
    });
}

// Only the active, overflowing field publishes a target. Keep just the
// index and dimensions, including the side of a soft wrap that CCursor
// equality ignores.
#[derive(Clone, Copy, PartialEq)]
struct CaretTarget {
    index: usize,
    prefer_next_row: bool,
    viewport: Vec2,
    content_height: f32,
    // A replacement font can reflow a prefix without changing the total
    // row count or the selected character. Follow the new row just once.
    row: egui::Rangef,
}

impl CaretTarget {
    fn new(galley: &egui::Galley, height: f32, cursor: egui::text::CCursor) -> Self {
        Self {
            index: cursor.index,
            prefer_next_row: cursor.prefer_next_row,
            viewport: vec2(galley.job.wrap.max_width, height),
            content_height: galley.size().y,
            row: galley.pos_from_cursor(cursor).y_range(),
        }
    }
}

// ScrollArea clamps at the *end* of a pass. Clamp before painting as well,
// so a shorter replacement or a cancelled composition cannot show blank rows.
fn initial_scroll(
    ui: &Ui,
    id: Id,
    saved: Option<f32>,
    height: f32,
    measured: Option<&egui::Galley>,
    focused: bool,
    composing: bool,
) -> f32 {
    let Some(galley) = measured.filter(|g| g.size().y > height) else {
        return 0.;
    };
    let scope = crate::list_popup::viewport_key(ui.ctx(), id);
    let mut offset = saved.unwrap_or_else(|| {
        let scroll_id = ui.make_persistent_id(Id::new(scope.with("lines")));
        egui::scroll_area::State::load(ui.ctx(), scroll_id).map_or(0., |s| s.offset.y)
    });
    // TextEdit only scrolls on changes made inside its own event loop.
    // Programmatic focus, externally supplied selections and the temporary
    // IME selection are already in place by then. Resolve them before paint.
    if focused {
        let cursor = TextEdit::load_state(ui.ctx(), id)
            .and_then(|state| state.cursor.char_range())
            .map_or_else(|| galley.end(), |selection| selection.primary);
        let target = CaretTarget::new(galley, height, cursor);
        let changed = ui.memory_mut(|m| {
            m.caches
                .cache::<FramePublisher<Id, CaretTarget>>()
                .get(&scope)
                != Some(&target)
        });
        let follow = composing
            || ui.input(|i| {
                // A pointer press will choose its own caret in the visible rows.
                (changed && !i.pointer.any_pressed())
                    || i.events.iter().any(|e| matches!(e, egui::Event::Ime(_)))
            });
        if follow {
            offset = offset.max(target.row.max - height).min(target.row.min);
        }
    }
    offset.max(0.).min(galley.size().y - height)
}

// TextFieldDecorationBox uses animateDpAsState and animateFloatAsState.
// Their first frame clock sample establishes time zero. In particular the
// interval that ends with a commit or deletion belongs to the old target.
fn decoration_progress(ui: &Ui, id: Id, active: bool) -> f32 {
    target_spring(ui, id, f32::from(active), 1., 1500.).clamp(0., 1.)
}

// Compose shows focus on the first completed tap. Keep egui's press-time
// selection and IME routing, deferring only the caret and border until the
// tap ends. An existing focus, drag, long press or edit needs no delay.
pub(crate) fn awaiting_focus_tap(ui: &Ui, id: Id) -> bool {
    if !ui.input(|i| {
        i.pointer.primary_down()
            && i.pointer.could_any_button_be_click()
            && !i.events.iter().any(|e| {
                matches!(
                    e,
                    egui::Event::Key { pressed: true, .. }
                        | egui::Event::Text(_)
                        | egui::Event::Paste(_)
                        | egui::Event::Cut
                        | egui::Event::Ime(egui::ImeEvent::Commit(_) | egui::ImeEvent::Preedit(_))
                )
            })
    }) || !ui
        .ctx()
        .read_response(id)
        .is_some_and(|r| r.is_pointer_button_down_on())
    {
        return false;
    }
    struct FirstTap;
    ui.memory_mut(|m| {
        let focused = m.has_focus(id);
        let taps = m.caches.cache::<FramePublisher<Id, FirstTap>>();
        if focused && taps.get(&id).is_none() {
            return false;
        }
        taps.set(id, FirstTap);
        true
    })
}

// Scale the original label layer about its positioned top corner. Apply the
// inverse clip while collecting glyphs, including desktop atlas-backed meshes.
fn paint_title(
    ui: &Ui,
    id: Id,
    painter: &egui::Painter,
    position: egui::Pos2,
    galley: Arc<egui::Galley>,
    color: Color32,
    scale: f32,
) {
    if scale == 1. {
        paint_galley(painter, position, galley, color);
        return;
    }
    let transform = egui::emath::TSTransform::new(position.to_vec2(), scale);
    // TextShape::transform copies every row of a shared galley. Reuse the
    // settled copy while its layout and atlas identity are still current.
    if scale == FLOATING / FONT && !uses_platform_metrics(ui) {
        type Titles = FramePublisher<Id, (Arc<egui::Galley>, Arc<egui::Galley>)>;
        let scaled = ui.memory_mut(|m| {
            let cache = m.caches.cache::<Titles>();
            let scaled = if let Some((source, scaled)) = cache.get(&id)
                && Arc::ptr_eq(source, &galley)
            {
                scaled.clone()
            } else {
                let mut shape =
                    egui::epaint::TextShape::new(egui::Pos2::ZERO, galley.clone(), color);
                shape.transform(transform);
                shape.galley
            };
            cache.set(id, (galley, scaled.clone()));
            scaled
        });
        painter.galley(position, scaled, color);
        return;
    }
    let mut local = painter.clone();
    let clip = painter.clip_rect();
    local.set_clip_rect(transform.inverse() * clip);
    let layer = painter.layer_id();
    let start = painter.ctx().graphics_mut(|g| g.entry(layer).next_idx());
    paint_galley(&local, egui::Pos2::ZERO, galley, color);
    painter.ctx().graphics_mut(|g| {
        let list = g.entry(layer);
        for index in start.0..list.next_idx().0 {
            list.mutate_shape(egui::layers::ShapeIdx(index), |entry| {
                entry.shape.transform(transform);
                entry.clip_rect = clip;
            });
        }
    });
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
        // Use the same width egui will allocate, even with a fractional
        // constraint or a justified parent. Otherwise the initial layout
        // and the editor may wrap differently and map the entire text twice.
        let requested = self.width.filter(|_| !ui.layout().horizontal_justify());
        let width = available_width(ui, requested).round_ui();
        let password = self.obfuscation.is_some();
        let single = self.single || password;
        let max_lines = if single { 1 } else { self.lines[1] };
        let min_lines = self.lines[0].min(max_lines);
        let bounded = !single && max_lines < usize::MAX;
        let [horizontal, vertical] = self.margin;
        let platform = uses_platform_metrics(ui);
        let (font, custom_height, desktop_style) = if let Some(font) = self.font {
            (font, None, None)
        } else {
            let style = self.style.unwrap_or_else(|| TextStyles::of(ui).main);
            let height = style
                .line_height_em
                .map(|_| style.line_height_for(ui))
                .filter(|height| height.is_finite() && *height > 0.)
                .map(|height| height.max(ui.pixels_per_point().recip()));
            (style.font_id(ui), height, platform.then_some(style))
        };
        // Passwords and transformed buffers retain their own glyph mapping.
        let paragraph = desktop_style
            .filter(|_| !password && self.display.is_none() && self.formatter.is_none());
        let font_height = ui.fonts(|fonts| fonts.row_height(&font));
        // epaint rounds each row individually to the physical pixel grid.
        let line_height = custom_height
            .unwrap_or(font_height)
            .round_to_pixels(ui.pixels_per_point());
        let vertical_pad = 2. * f32::from(vertical);
        let min_height = line_height * min_lines as f32 + vertical_pad;
        let id = self
            .id
            .unwrap_or_else(|| ui.next_auto_id().with("glass_edit"));
        // Only custom slots can paint before we know the outer height.
        // Ordinary fields need no empty draw commands in a clipped list.
        let leading_slot = self.leading_slot.is_some();
        let trailing_slot = self.trailing_slot.is_some();
        let custom = leading_slot || trailing_slot;
        let backdrop = (custom && self.texture.is_some()).then(|| ui.painter().add(Shape::Noop));
        let fill = custom.then(|| ui.painter().add(Shape::Noop));
        let border = custom.then(|| ui.painter().add(Shape::Noop));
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
        let has_start = self.leading.is_some() || leading_slot;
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
        // TextFieldChrome removes padding for a supplied composable, even
        // when its conditional action emits nothing on the current pass.
        let pad_start = !leading_slot && start.x == 0.;
        let pad_end = !trailing_slot && end.x == 0.;
        let sides = i8::from(pad_start) + i8::from(pad_end);
        let pad = horizontal.min(((remaining - start.x).max(0.) / f32::from(sides.max(1))) as i8);
        let (pad_left, pad_right) = if rtl {
            (pad_end, pad_start)
        } else {
            (pad_start, pad_end)
        };
        let mut margin = Margin {
            left: if pad_left { pad } else { 0 },
            right: if pad_right { pad } else { 0 },
            top: 0,
            bottom: 0,
        };
        let text_width = (width - left.x - right.x - margin.sum().x).max(EDITOR_MIN);
        #[cfg(feature = "accesskit")]
        transform::accesskit_focus(ui, id, enabled, self.read_only, password);
        transform::activate_editor(ui.ctx(), id);
        let scope = crate::list_popup::viewport_key(ui.ctx(), id);
        let can_edit = enabled && !self.read_only;
        let session = if let Some(mode) = self.obfuscation {
            Some(transform::PasswordSession::open(
                ui,
                id,
                self.state.as_deref(),
                self.text,
                mode,
                self.mask,
                can_edit,
            ))
        } else {
            if let Some(state) = self.state.as_deref() {
                TextEdit::store_state(ui.ctx(), id, state.clone());
            }
            None
        };
        let mut preview =
            transform::preview_with_mode(ui, id, self.text, can_edit, single, password);
        let visible = preview
            .as_ref()
            .map_or(self.text.as_str(), |p| p.text.as_str());
        let map = self.display.as_deref().filter(|_| !password);
        let formatter = self.formatter.as_deref().filter(|_| !password);
        let layout = |ui: &Ui, value: &str, width: f32| {
            if let Some(style) = paragraph {
                // Reuse the paragraph advances and soft breaks for both
                // measurement and editing. Keep TextEdit's row height and
                // its one cursor stop per source character, even on fallback.
                let width = if single { f32::INFINITY } else { width };
                let mut job = style.layout_job(ui, value, ink, width);
                job.break_on_newline = !single;
                for section in &mut job.sections {
                    section.format.line_height = custom_height;
                }
                let mut galley = crate::typography::layout_paragraph(ui, job);
                // Keep explicit leading when a second row appears, including
                // temporary wraps introduced by the IME.
                if galley.rows.len() == 1 || custom_height.is_some() {
                    galley = transform::align_ink(ui, style, galley);
                }
                if rtl && !single {
                    align_rows_to_end(&mut galley);
                } else if !rtl {
                    align_editor_end(ui, &font, &mut galley);
                }
                return formatted::Layout::new(ui, value, galley, None);
            }
            let formatted = formatter.filter(|_| !value.is_empty()).and_then(|format| {
                let mut output = TextFieldOutput::default();
                format(value, &mut output);
                output.finish(value)
            });
            let (text, offsets) = if let Some((text, offsets)) = formatted {
                (text, Some(offsets))
            } else if let Some(session) = &session {
                (session.display(value), None)
            } else {
                (displayed(value, map), None)
            };
            let mut job = if single {
                egui::text::LayoutJob::simple_singleline(text, font.clone(), ink)
            } else {
                egui::text::LayoutJob::simple(text, font.clone(), ink, width)
            };
            job.sections[0].format.line_height = custom_height;
            let mut galley = ui.painter().layout_job(job);
            if custom_height.is_some()
                && let Some(style) = desktop_style
            {
                let y = style.galley_offset(ui, &galley).y;
                transform::shift_ink(&mut galley, y);
            }
            if rtl && !single {
                align_rows_to_end(&mut galley);
            }
            formatted::Layout::new(ui, value, galley, offsets)
        };
        // Multiline measurement already shaped the initial buffer. Share that
        // result with pointer/selection checks and the first native layout.
        // Never cache borrowed text or an output transform across frames.
        let mut measured = ((!single || formatter.is_some()) && !visible.is_empty())
            .then(|| layout(ui, visible, text_width));
        let natural = measured.as_ref().map_or(line_height, |g| g.editor.size().y);
        let height = natural.clamp(
            min_lines as f32 * line_height,
            max_lines as f32 * line_height,
        );
        // TextFieldDecorationBox measures the label at its normal size,
        // alongside the editor. Floating only transforms its painted layer:
        // the row breaks and the height reserved by the box stay unchanged.
        let has_label = !self.placeholder && !self.label.is_empty();
        let label_style = TextStyle::new(FONT).medium();
        let title = has_label.then(|| {
            // Both empty-field modes are the same Medium Text in
            // TextFieldDecorationBox, including tracking and fallback.
            let mut galley = if platform {
                let job = label_style.layout_job(ui, self.label, label, text_width);
                crate::typography::layout_paragraph(ui, job)
            } else {
                ui.painter().layout_job(egui::text::LayoutJob::simple(
                    self.label.into(),
                    label_style.font_id(ui),
                    label,
                    text_width,
                ))
            };
            if rtl {
                align_rows_to_end(&mut galley);
            }
            galley
        });
        let box_height = title.as_ref().map_or(height, |g| height.max(g.size().y));
        let outer = (box_height + vertical_pad).max(left.y).max(right.y);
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
        let chrome = paint.then(|| {
            let add = |slot, shape| {
                if let Some(index) = slot {
                    ui.painter().set(index, shape);
                } else {
                    ui.painter().add(shape);
                }
            };
            let corners = Squircle::of(ui);
            let path = corners.points(rect, self.radius);
            if path.len() >= 3 {
                if let Some(texture) = self.texture
                    && let Some(mesh) = crate::material::backdrop(ui.painter(), &path, texture, 1.)
                {
                    add(backdrop, Shape::mesh(mesh));
                }
                add(fill, Shape::convex_polygon(path, background, Stroke::NONE));
            }
            // The deferred border draws before drawContent(), including
            // edge actions. Its focus target is only known after editing.
            (
                corners,
                border.unwrap_or_else(|| ui.painter().add(Shape::Noop)),
            )
        });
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
        let floating = has_label && !visible.is_empty();
        let empty = visible.is_empty();
        let offset = vertical / 2;
        let mut edit_rect = rect.shrink2(vec2(0., (outer - box_height - vertical_pad) / 2.));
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
        let awaiting_tap = enabled && paint && awaiting_focus_tap(ui, id);
        let visuals = child.visuals_mut();
        visuals.selection.bg_fill = accent.gamma_multiply(0.22);
        visuals.selection.stroke.color = accent;
        visuals.text_cursor.stroke.color = if awaiting_tap {
            Color32::TRANSPARENT
        } else {
            self.cursor.unwrap_or(accent)
        };
        let focused_before_edit = bounded
            && natural > height
            && ui.memory(|m| m.has_focus(id))
            && ui.input(|i| i.focused);
        let scroll = bounded.then(|| {
            initial_scroll(
                &child,
                id,
                self.offset.as_deref().copied(),
                height,
                measured.as_ref().map(|m| m.editor.as_ref()),
                focused_before_edit,
                preview.is_some(),
            )
        });
        let batch = if enabled {
            transform::filter(
                &child,
                id,
                self.text,
                transform::Rules {
                    read_only: self.read_only,
                    password,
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
                |value| {
                    if let Some(galley) = &measured
                        && std::ptr::eq(value, visible)
                    {
                        return galley.editor.clone();
                    }
                    layout(ui, value, text_width).editor
                },
            )
        } else {
            None
        };
        let composing = preview.is_some();
        let submit = batch.as_ref().is_some_and(|b| b.submit);
        if let Some(session) = &session {
            session.prepare(ui, id, self.text, composing, submit);
        }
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
        let mut display = None;
        let mut password_layout = None;
        let mut layouter = |ui: &Ui, text: &dyn TextBuffer, width: f32| {
            // TextEdit lays out the initial buffer first and invokes us again
            // for every accepted edit. A scroll area can change the wrap width.
            let result = measured
                .take()
                .filter(|_| single || width == text_width)
                .unwrap_or_else(|| layout(ui, text.as_str(), width));
            display = result.display;
            if let Some(session) = &session {
                if self.on_layout.is_some() {
                    password_layout = Some(result.editor.clone());
                }
                session.for_editor(result.editor)
            } else {
                result.editor
            }
        };
        let mut edit = if single {
            TextEdit::singleline(buffer)
        } else {
            // TextEdit multiplies its unrounded font height by desired_rows.
            // Reserve additional rows via the pixel-aligned minimum below.
            TextEdit::multiline(buffer).desired_rows(1)
        }
        .id(id)
        .frame(false)
        .horizontal_align(if rtl { Align::Max } else { Align::Min })
        .interactive(enabled)
        .password(password)
        .font(font.clone())
        .margin(margin)
        .text_color(ink)
        .char_limit(self.limit)
        .desired_width(f32::INFINITY)
        .return_key(None);
        let mut decoration = 0..0;
        if self.placeholder {
            let style = label_style;
            // When this batch deletes the last character, use the same
            // baseline and clip as the following idle frame. Otherwise egui
            // briefly top-aligns its own hint inside the value's line box.
            if paint
                && !self.label.is_empty()
                && (empty || batch.as_ref().is_some_and(|batch| batch.clears_text))
                && platform
            {
                // Paint only the decoration. TextEdit still owns selection,
                // composition, the caret and the accessible hint string.
                let mut bounds = edit_rect - margin;
                if bounds.is_positive() && child.is_rect_visible(bounds) {
                    let width = if single {
                        f32::INFINITY
                    } else {
                        bounds.width()
                    };
                    let mut job = style.layout_job(&child, self.label, label, width);
                    job.break_on_newline = !single;
                    let mut galley = crate::typography::layout_paragraph(&child, job);
                    if rtl && !single {
                        align_rows_to_end(&mut galley);
                    }
                    // TextFieldDecorationBox uses TopStart in both modes.
                    // Even one native row can include extra font line gap.
                    // Do not center the hint within that extra space.
                    bounds.max.y = bounds.bottom().min(bounds.top() + galley.size().y);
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
        } else if has_label {
            // The floating label is painted separately. Keep its text on the
            // editor's accessibility events, including in password mode.
            edit = edit.hint_text(hint::semantics(&child, self.label));
        }
        if custom_height.is_some() || min_lines > 1 || box_height > height {
            // Keep a bounded editor's scroll viewport independent of its label.
            let minimum = if bounded { height } else { box_height };
            edit = edit.min_size(vec2(0., minimum + margin.sum().y));
        }
        // Keep TextEdit in password mode for native clipboard handling and
        // masked widget events. Only the rendered glyphs change on reveal.
        if !single
            || paragraph.is_some()
            || password
            || map.is_some()
            || formatter.is_some()
            || custom_height.is_some()
        {
            edit = edit.layouter(&mut layouter);
        }
        let layer_id = ui.layer_id();
        let desktop = paint && can_edit && platform;
        let mask = cfg!(windows) && paragraph.is_some() && !composing;
        let start = (paint
            && (desktop
                || mask
                || (single && composing)
                || (has_label && offset != 0)
                || formatter.is_some()))
        .then(|| ui.ctx().graphics_mut(|g| g.entry(layer_id).next_idx()));
        let mut out = if let Some(scroll) = scroll {
            let area = ScrollArea::vertical()
                .id_salt(scope.with("lines"))
                .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden)
                .auto_shrink([false, false])
                .animated(false)
                .min_scrolled_height(0.)
                .max_height(height)
                .vertical_scroll_offset(scroll);
            let scrolled = area.show(&mut child, |ui| transform::show_editor(ui, id, edit));
            if scope != id {
                transform::remember_child_scroll(ui.ctx(), scrolled.id);
            }
            if let Some(y) = self.offset {
                *y = scrolled.state.offset.y;
            }
            scrolled.inner
        } else {
            transform::show_editor(&mut child, id, edit)
        };
        if desktop
            && let Some(start) = start
            && let Some(range) = out.cursor_range
        {
            desktop_caret(&child, start, &out, range, font_height);
        }
        // Match the hint's MiSans rasterizer only for a plain, visible line.
        // The native command remains intact on selection, scroll or fallback.
        if mask
            && let (Some(first), Some(style)) = (start, paragraph)
            && out.galley.rows.len() == 1
            && !out.galley.text().contains(['\r', '\n'])
        {
            let align = if rtl { Align::Max } else { Align::Min };
            crate::typography::mask::editor_line(&child, first.0, &out, style, ink, align);
        }
        // Save the post-edit caret in source coordinates, before mapping the
        // selection to formatted text. A manual scroll on the following pass
        // must not be mistaken for another keyboard or selection change.
        if bounded
            && out.galley.size().y > height
            && let Some(range) = out.cursor_range
            && out.response.has_focus()
        {
            if focused_before_edit {
                let target = CaretTarget::new(&out.galley, height, range.primary);
                ui.memory_mut(|m| {
                    m.caches
                        .cache::<FramePublisher<Id, CaretTarget>>()
                        .set(scope, target)
                });
            } else if out.response.gained_focus() {
                // Tab focus can arrive during TextEdit::show, after the
                // viewport was chosen. Reveal the caret on the next pass.
                ui.ctx().request_repaint();
            }
        }
        let offsets = display.map(|display| display.paint(&child, start, &mut out));
        if !composing {
            transform::remember_offset(ui, id, out.galley_pos.x - out.text_clip_rect.left());
        }
        if let Some(batch) = batch {
            batch.finish(ui, &mut out, self.text);
        }
        let filled = preview
            .as_ref()
            .map_or(!self.text.is_empty(), |p| !p.text.is_empty());
        if filled && !decoration.is_empty() {
            hint::hide(&child, decoration);
        }
        let mut state = preview.map_or(out.state, |preview| preview.state);
        if let Some(session) = session {
            state = session.finish(ui, id, self.text, state, out.response.has_focus());
        } else if composing {
            TextEdit::store_state(ui.ctx(), id, state.clone());
        }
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
        let translation = if has_label && floating != filled && offset != 0 {
            vec2(0., f32::from(if filled { offset } else { -offset }))
        } else {
            Vec2::ZERO
        };
        // The temporary IME editor has fresh history and zero scroll. Reuse
        // the committed viewport as long as the active end remains visible.
        // Only the text and candidate anchor scroll inside the fixed clip.
        let mut delta = translation;
        let viewport = out.text_clip_rect;
        if single
            && composing
            && let Some(range) = out.cursor_range
            && viewport.width() > 0.
            && out.galley.size().x > viewport.width()
        {
            let end = out.galley.pos_from_cursor(range.primary).left();
            let scroll = (-transform::remembered_offset(ui, id))
                .clamp(end - viewport.width(), end)
                .clamp(0., out.galley.size().x - viewport.width());
            delta.x = viewport.left() - scroll - out.galley_pos.x;
        }
        if delta != Vec2::ZERO {
            if let Some(start) = start {
                // TextEdit expands the text viewport by one point for its
                // cursor. Apply the fixed parent clip *after* moving that
                // viewport, or a scrolled parent cuts off a second strip.
                let clip = out
                    .text_clip_rect
                    .expand(1.)
                    .intersect(edit_rect)
                    .translate(translation)
                    .intersect(painter.clip_rect());
                ui.ctx().graphics_mut(|g| {
                    let list = g.entry(layer_id);
                    for index in start.0..list.next_idx().0 {
                        list.mutate_shape(egui::layers::ShapeIdx(index), |entry| {
                            entry.clip_rect = clip;
                            // TextShape::transform clones every shared row even
                            // for pure translation. Only the origin changes.
                            if let Shape::Text(text) = &mut entry.shape {
                                text.pos += delta;
                            } else {
                                entry.shape.translate(delta);
                            }
                        });
                    }
                });
            }
            if response.has_focus() {
                // IME output is already in viewport coordinates.
                let scale = ui
                    .ctx()
                    .layer_transform_to_global(layer_id)
                    .unwrap_or_default()
                    .scaling;
                ui.output_mut(|o| {
                    if let Some(ime) = &mut o.ime {
                        ime.rect = ime.rect.translate(translation * scale);
                        ime.cursor_rect = ime.cursor_rect.translate(delta * scale);
                    }
                });
            }
        }
        if submit && response.has_focus() {
            let release = self.done || (single && self.action.is_none());
            if let Some(action) = self.action {
                action();
            }
            if release && response.has_focus() {
                response.surrender_focus();
            }
            if !response.has_focus() {
                if password {
                    // A custom keyboard action can also move focus.
                    transform::PasswordSession::forget(ui, id);
                }
                ui.output_mut(|o| o.ime = None);
                ui.ctx().request_repaint();
            }
        }
        #[cfg(feature = "accesskit")]
        if ui.ctx().accesskit_node_builder(id, |_| ()).is_some() {
            use egui::accesskit::{Action, Affine};

            // The native TextEdit is taller than its visible viewport in
            // a bounded field. Exclude separately actionable leading and
            // trailing slots from the editor's hit target.
            let bounds = if bounded {
                edit_rect.translate(translation)
            } else {
                edit_rect
            };
            let transform = ui.ctx().layer_transform_to_global(layer_id);
            let allowed = enabled && ui.memory(|m| m.allows_interaction(layer_id));
            let focused = response.has_focus();
            ui.ctx().accesskit_node_builder(id, |node| {
                node.set_bounds(egui::accesskit::Rect::new(
                    bounds.left().into(),
                    bounds.top().into(),
                    bounds.right().into(),
                    bounds.bottom().into(),
                ));
                if let Some(transform) = transform {
                    let scale = f64::from(transform.scaling);
                    node.set_transform(Affine::new([
                        scale,
                        0.,
                        0.,
                        scale,
                        transform.translation.x.into(),
                        transform.translation.y.into(),
                    ]));
                }
                // egui only publishes a hint, and omits even that on
                // selection changes. A floating label is a persistent name.
                if !self.label.is_empty() {
                    node.set_label(self.label);
                }
                if self.placeholder && !self.label.is_empty() {
                    node.set_placeholder(self.label);
                } else {
                    node.clear_placeholder();
                }
                if let Some(suffix) = self.suffix {
                    node.set_description(suffix);
                }
                if !allowed {
                    node.set_disabled();
                    node.remove_action(Action::Focus);
                    node.remove_action(Action::Click);
                } else {
                    node.add_action(Action::SetTextSelection);
                }
                if self.read_only || !allowed {
                    node.set_read_only();
                } else {
                    node.add_action(Action::SetValue);
                    node.add_action(Action::ReplaceSelectedText);
                }
                if !focused {
                    node.clear_text_selection();
                }
            });
        }
        crate::input::autofill::paint(
            ui,
            &response,
            rect,
            out.text_clip_rect
                .intersect(edit_rect)
                .translate(translation),
            (self.text.as_str(), &out.galley),
            out.galley_pos + delta,
            crate::input::autofill::Field::Boxed {
                floating: has_label && filled,
            },
        );
        if let Some(callback) = self.on_layout {
            let galley_pos = out.galley_pos + delta;
            let cursor_range = out.cursor_range.filter(|_| response.has_focus());
            let cursor_rect = cursor_range.map(|range| {
                egui::text_selection::text_cursor_state::cursor_rect(
                    &out.galley,
                    &range.primary,
                    font_height,
                )
                .translate(galley_pos.to_vec2())
            });
            callback(TextFieldLayout {
                galley: password_layout.unwrap_or(out.galley),
                galley_pos,
                text_clip_rect: out
                    .text_clip_rect
                    .intersect(edit_rect)
                    .translate(translation)
                    .intersect(painter.clip_rect()),
                cursor_range,
                cursor_rect,
                composing,
                offsets,
            });
        }
        // Keep TextEdit and its IME output alive while scrolled away. Hidden
        // decoration must not paint a label or run its focus/label springs.
        let Some((corners, border)) = chrome else {
            return response;
        };
        if let Some(title) = title {
            let up = decoration_progress(ui, id.with("label"), filled);
            let scale = egui::lerp(1.0..=FLOATING / FONT, up);
            let lift = (f32::from(vertical) * 0.5 * up).round_to_pixels(ui.pixels_per_point());
            let position = rect.min
                + vec2(
                    if rtl {
                        rect.width() - right.x - f32::from(margin.right) - title.size().x * scale
                    } else {
                        left.x + f32::from(margin.left)
                    },
                    (outer - box_height) * 0.5 - lift,
                );
            let position = if platform {
                position + label_style.galley_offset(ui, &title) * scale
            } else {
                position
            };
            paint_title(ui, id, &painter, position, title, label, scale);
        }
        let focus = decoration_progress(
            ui,
            id.with("focus"),
            enabled && !awaiting_tap && response.has_focus(),
        );
        let width = 2. * focus;
        if width > 0. && width < rect.size().min_elem() {
            let color = crate::nav::mix_oklab(background, accent, focus);
            // SquircleBorder masks the stroke to the same outer contour
            // as the fill. Its circular fallback uses an inset centreline.
            let mut stroke = egui::epaint::PathStroke::new(width, color);
            let path = if corners.enabled() && self.radius > 0. {
                stroke = stroke.inside();
                corners.points(rect, self.radius)
            } else {
                let inset = width * 0.5;
                corners.points(rect.shrink(inset), (self.radius - inset).max(0.))
            };
            if path.len() >= 3 && color.a() > 0 {
                painter.set(border, Shape::closed_line(path, stroke));
            }
        }
        response
    }
}

#[cfg(all(test, feature = "accesskit"))]
mod accesskit_tests;
#[cfg(test)]
mod rtl_tests;
#[cfg(test)]
mod tests;
