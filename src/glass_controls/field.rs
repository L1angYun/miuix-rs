// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
//
// Rust adaptation of GlassTextField.kt and basic/TextField.kt.

use super::{available_width, outline};
use crate::{
    Colors, GlassSurface, Palette, Symbol, geometry::squircle_shape, motion::spring,
    typography::TextStyle,
};
use egui::{
    Align, Color32, Event, FontId, Id, ImeEvent, Key, Layout, Margin, Modifiers, Rect, Response,
    RichText, ScrollArea, Shape, Stroke, TextBuffer, TextEdit, TextureId, Ui, UiBuilder, Vec2,
    Widget, pos2, scroll_area::ScrollBarVisibility, text_edit::TextEditState, vec2,
};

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
    action: Option<Box<dyn FnOnce() + 'a>>,
    password: bool,
    read_only: bool,
    limit: usize,
    reject_limit: Option<usize>,
    accept: Option<fn(&str) -> bool>,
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
            action: None,
            password: false,
            read_only: false,
            limit: usize::MAX,
            reject_limit: None,
            accept: None,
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

    /// Handle plain Enter without surrendering focus or inserting a newline.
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

fn rewrite(ui: &Ui, transform: &Transform<'_>) -> Option<Vec<Event>> {
    let mut events = ui.input(|i| i.events.clone());
    let mut changed = false;
    events.retain_mut(|event| {
        let s = match event {
            Event::Text(s) | Event::Paste(s) | Event::Ime(ImeEvent::Commit(s))
                if !matches!(s.as_str(), "" | "\n" | "\r") =>
            {
                s
            }
            _ => return true,
        };
        changed = true;
        *s = transform(s);
        if !s.is_empty() {
            return true;
        }
        if matches!(event, Event::Ime(_)) {
            *event = Event::Ime(ImeEvent::Disabled);
            return true;
        }
        false
    });
    changed.then(|| ui.input_mut(|i| std::mem::replace(&mut i.events, events)))
}

// The IME may deliver preedit, confirmation, and Enter in different frames.
fn keyboard_action(ui: &Ui, id: Id) -> bool {
    let key = id.with("composition");
    if !ui.memory(|m| m.has_focus(id)) {
        ui.data_mut(|d| d.remove::<bool>(key));
        return false;
    }
    let mut preedit = ui.data(|d| d.get_temp::<bool>(key).unwrap_or(false));
    let mut composing = preedit;
    ui.input(|i| {
        for event in &i.events {
            match event {
                Event::Ime(ImeEvent::Preedit(s)) => preedit = !s.is_empty(),
                Event::Ime(ImeEvent::Commit(_) | ImeEvent::Disabled) => preedit = false,
                _ => {}
            }
            composing |= preedit || matches!(event, Event::Ime(ImeEvent::Commit(_)));
        }
    });
    ui.data_mut(|d| d.insert_temp(key, preedit));
    let submit = ui.input(|i| {
        i.events.iter().any(|e| {
            matches!(
                e,
                Event::Key {
                    key: Key::Enter,
                    pressed: true,
                    repeat: false,
                    modifiers,
                    ..
                } if modifiers.is_none()
            )
        })
    });
    if submit {
        ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
    }
    submit && !composing
}

fn slot(ui: &mut Ui, id: Id, rect: Rect, trailing: bool, enabled: bool, content: Slot<'_>) -> Vec2 {
    if !rect.is_positive() {
        return Vec2::ZERO;
    }
    let layout = if trailing {
        Layout::right_to_left(Align::Center)
    } else {
        Layout::left_to_right(Align::Center)
    };
    let mut child = ui.new_child(
        UiBuilder::new()
            .id_salt((id, trailing))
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
            .unwrap_or_else(|| TextStyle::new(FONT).font_id(ui));
        let line_height = ui.fonts(|fonts| fonts.row_height(&font));
        let vertical_pad = 2. * f32::from(vertical);
        let min_height = line_height * min_lines as f32 + vertical_pad;
        let id = self
            .id
            .unwrap_or_else(|| ui.next_auto_id().with("glass_edit"));
        let layer = ui.painter().add(Shape::Noop);
        let backdrop = self.texture.map(|_| ui.painter().add(Shape::Noop));
        let suffix = self.suffix.map(|text| {
            ui.painter()
                .layout_no_wrap(text.into(), font.clone(), c.on_surface_variant_actions)
        });
        // Slot content supplies its own padding. Measure actions independently
        // and shrink empty side margins before sacrificing a visible action.
        let custom = self.leading_slot.is_some() || self.trailing_slot.is_some();
        let slot_key = id.with("slot_height");
        let previous = if custom {
            ui.data(|d| d.get_temp::<f32>(slot_key))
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
        let has_left = self.leading.is_some() || self.leading_slot.is_some();
        let reserve = if has_left && room >= ICON * 2. {
            ICON
        } else {
            0.
        };
        let mut right = Vec2::ZERO;
        if let Some(content) = self.trailing_slot {
            let mut end = estimate;
            end.min.x = end.right() - room + reserve;
            right = slot(ui, id, end, true, enabled, content);
        } else if let Some(g) = &suffix {
            if g.size().x <= room {
                right = vec2(
                    (g.size().x.ceil() + f32::from(horizontal)).min(room),
                    g.size().y,
                );
            }
        } else if self.trailing.is_some() && room >= ICON {
            right = Vec2::splat(ICON);
        }
        let remaining = room - right.x;
        let mut left = Vec2::ZERO;
        if let Some(content) = self.leading_slot {
            let mut start = estimate;
            start.max.x = start.left() + remaining;
            left = slot(ui, id, start, false, enabled, content);
        } else if self.leading.is_some() && remaining >= ICON {
            left = Vec2::splat(ICON);
        }
        let sides = i8::from(left.x == 0.) + i8::from(right.x == 0.);
        let pad = horizontal.min(((remaining - left.x) / f32::from(sides.max(1))) as i8);
        let mut margin = Margin {
            left: if left.x == 0. { pad } else { 0 },
            right: if right.x == 0. { pad } else { 0 },
            top: 0,
            bottom: 0,
        };
        let text_width = (width - left.x - right.x - margin.sum().x).max(EDITOR_MIN);
        let map = self.display.as_deref().filter(|_| !self.password);
        let natural = if single || self.text.is_empty() {
            line_height
        } else {
            ui.painter()
                .layout(displayed(self.text, map), font.clone(), ink, text_width)
                .size()
                .y
        };
        let height = natural.clamp(
            min_lines as f32 * line_height,
            max_lines as f32 * line_height,
        );
        let outer = (height + vertical_pad).max(left.y).max(right.y);
        let (_, rect) = ui.allocate_space(vec2(width, outer));
        if custom && (outer - previous).abs() > 0.1 {
            ui.data_mut(|d| d.insert_temp(slot_key, outer));
            // The first measurement may wrap differently after the actions
            // claim their widths. Resolve their centers on the next pass.
            ui.ctx().request_repaint();
        }
        if !enabled {
            ui.memory_mut(|m| m.surrender_focus(id));
        }
        if let Some(texture) = self.texture {
            ui.painter().set(
                layer,
                GlassSurface::new()
                    .backdrop_texture(texture)
                    .corner_radius(self.radius)
                    .shadow(false)
                    .stroke(false)
                    .popup_face(ui.painter(), Palette::of(ui), rect),
            );
        }
        ui.painter().set(
            backdrop.unwrap_or(layer),
            squircle_shape(rect, self.radius, background),
        );
        let painter = ui.painter_at(rect);
        if let Some(galley) = suffix
            && right.x > 0.
        {
            let pos = rect.right_center() - vec2(right.x, galley.size().y * 0.5);
            painter.galley(pos, galley, label);
        }
        for (icon, space, x) in [
            (self.leading, left.x, rect.left() + ICON / 2.),
            (self.trailing, right.x, rect.right() - ICON / 2.),
        ] {
            if let Some(icon) = icon.filter(|_| space > 0.) {
                icon.paint(
                    &painter,
                    Rect::from_center_size(pos2(x, rect.center().y), Vec2::splat(ICON)),
                    label,
                );
            }
        }
        let has_label = !self.placeholder && !self.label.is_empty();
        let floating = has_label && !self.text.is_empty();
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
        if let Some(state) = self.state.as_deref() {
            TextEdit::store_state(ui.ctx(), id, state.clone());
        }
        let can_edit = enabled && !self.read_only;
        let submit = can_edit && self.action.is_some() && keyboard_action(ui, id);
        let events = self
            .transform
            .as_ref()
            .filter(|_| can_edit && ui.memory(|m| m.has_focus(id)))
            .and_then(|transform| rewrite(ui, transform));
        let original = if enabled
            && (self.read_only || self.reject_limit.is_some() || self.accept.is_some())
        {
            crate::input::transform::filter(
                &child,
                id,
                self.text,
                self.read_only,
                self.reject_limit,
                self.accept,
            )
        } else {
            None
        };
        let mut borrowed;
        let buffer: &mut dyn TextBuffer = if self.read_only {
            borrowed = self.text.as_str();
            &mut borrowed
        } else {
            &mut *self.text
        };
        let mut layouter = |ui: &Ui, text: &dyn TextBuffer, width: f32| {
            let text = displayed(text.as_str(), map);
            if single {
                ui.painter().layout_no_wrap(text, font.clone(), ink)
            } else {
                ui.painter().layout(text, font.clone(), ink, width)
            }
        };
        let mut edit = if single {
            TextEdit::singleline(buffer)
        } else {
            TextEdit::multiline(buffer).desired_rows(min_lines)
        }
        .id(id)
        .frame(false)
        .interactive(enabled)
        .password(self.password)
        .font(font.clone())
        .margin(margin)
        .text_color(ink)
        .char_limit(self.limit)
        .desired_width(f32::INFINITY);
        if self.action.is_some() || self.read_only {
            edit = edit.return_key(None);
        }
        if self.placeholder {
            edit = edit.hint_text(
                RichText::new(self.label)
                    .font(TextStyle::new(FONT).medium().font_id(ui))
                    .color(label),
            );
        }
        if map.is_some() {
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
        if let Some(events) = events.or(original) {
            ui.input_mut(|input| input.events = events);
        }
        if let Some(state) = self.state {
            *state = out.state;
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
        if submit && let Some(action) = self.action {
            action();
        }
        if has_label {
            let filled = !self.text.is_empty();
            if floating != filled {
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
                    ui.output_mut(|o| {
                        if let Some(ime) = &mut o.ime {
                            ime.cursor_rect = ime.cursor_rect.translate(delta);
                        }
                    });
                }
            }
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
                    left.x + f32::from(margin.left),
                    (outer - height) * 0.5 - f32::from(vertical) * 0.5 * up,
                );
            painter.galley(position, galley, label);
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
mod tests;
