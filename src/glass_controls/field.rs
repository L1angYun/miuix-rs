// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
//
// Rust adaptation of GlassTextField.kt and basic/TextField.kt.

use super::{available_width, outline};
use crate::{GlassSurface, Palette, Symbol, geometry::fill_squircle, motion::spring};
use egui::{
    Align, Color32, FontId, Layout, Margin, Rect, Response, RichText, Stroke, TextBuffer, TextEdit,
    TextureId, Ui, UiBuilder, Vec2, Widget, pos2, vec2,
};

const FONT: f32 = 17.;
const FLOATING: f32 = 10.;
const ICON: f32 = 24.;
const ICON_SPACE: i8 = 32;

/// A Miuix glass text field. An empty field can display a placeholder with
/// [`Self::hint`] or a label that rises above the value with [`Self::label`].
/// The default grows vertically as the user types. The response preserves the
/// editor ID, focus, selection and change notifications of [`TextEdit`].
#[must_use = "Add the text field with ui.add(...)"]
pub struct GlassTextField<'a> {
    text: &'a mut String,
    label: &'a str,
    placeholder: bool,
    texture: Option<TextureId>,
    width: Option<f32>,
    radius: f32,
    margin: [i8; 2],
    single: bool,
    password: bool,
    read_only: bool,
    limit: usize,
    reject_limit: Option<usize>,
    accept: Option<fn(&str) -> bool>,
    suffix: Option<&'a str>,
    leading: Option<Symbol>,
    trailing: Option<Symbol>,
    background: Option<Color32>,
    label_color: Option<Color32>,
    border: Option<Color32>,
}

impl<'a> GlassTextField<'a> {
    pub fn new(text: &'a mut String) -> Self {
        Self {
            text,
            label: "",
            placeholder: false,
            texture: None,
            width: None,
            radius: 16.,
            margin: [16, 16],
            single: false,
            password: false,
            read_only: false,
            limit: usize::MAX,
            reject_limit: None,
            accept: None,
            suffix: None,
            leading: None,
            trailing: None,
            background: None,
            label_color: None,
            border: None,
        }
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
        self
    }

    pub fn leading_icon(mut self, icon: Symbol) -> Self {
        self.leading = Some(icon);
        self
    }

    pub fn trailing_icon(mut self, icon: Symbol) -> Self {
        self.suffix = None;
        self.trailing = Some(icon);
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

impl Widget for GlassTextField<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let p = Palette::of(ui);
        let enabled = ui.is_enabled();
        let tone = p.on_background.to_opaque();
        let background = self
            .background
            .unwrap_or_else(|| tone.gamma_multiply_u8(if p.dark { 26 } else { 24 }));
        let label = if enabled {
            self.label_color
                .unwrap_or_else(|| tone.gamma_multiply(if p.dark { 0.5 } else { 0.45 }))
        } else {
            p.disabled_text
        };
        let ink = if enabled {
            p.on_background
        } else {
            p.disabled_text
        };
        let accent = self.border.unwrap_or(p.primary);
        let width = available_width(ui, self.width);
        let single = self.single || self.password;
        let [horizontal, vertical] = self.margin;
        // Preserve the editor's 24-point minimum when the containing UI shrinks.
        let room = (width - 24.).max(0.);
        let suffix = self.suffix.map(|text| {
            let tint = if enabled {
                crate::Colors::of(ui).on_surface_variant_actions
            } else {
                p.disabled_text
            };
            ui.painter()
                .layout_no_wrap(text.into(), FontId::proportional(FONT), tint)
        });
        let right_space = suffix.as_ref().map_or(
            if self.trailing.is_some() {
                ICON_SPACE
            } else {
                0
            },
            |g| (g.size().x.ceil() + f32::from(horizontal)).min(127.) as i8,
        );
        let required = f32::from(right_space)
            + if self.leading.is_some() {
                f32::from(ICON_SPACE)
            } else {
                0.
            };
        let show_icons = room >= required + 8.
            && suffix
                .as_ref()
                .is_none_or(|g| g.size().x + f32::from(horizontal) <= 127.);
        let left = if self.leading.is_some() && show_icons {
            ICON_SPACE
        } else {
            0
        };
        let right = if show_icons { right_space } else { 0 };
        let pad = horizontal.min(((room - f32::from(left) - f32::from(right)) * 0.5).max(0.) as i8);
        let mut margin = Margin {
            left: left.saturating_add(pad),
            right: right.saturating_add(pad),
            top: vertical,
            bottom: vertical,
        };
        let font = FontId::proportional(FONT);
        let line_height = ui.fonts(|fonts| fonts.row_height(&font));
        let text_width = (width - margin.sum().x).max(24.);
        // Match TextEdit's own layout job so multiline edits can grow without
        // reserving a fixed number of rows. Never submit clear passwords to it.
        let height = if single || self.text.is_empty() {
            line_height
        } else {
            ui.painter()
                .layout(self.text.clone(), font.clone(), ink, text_width)
                .size()
                .y
                .max(line_height)
        };
        let (id, rect) = ui.allocate_space(vec2(width, height + margin.sum().y));
        let edit_id = id.with("glass_edit");
        if !enabled {
            ui.memory_mut(|m| m.surrender_focus(edit_id));
        }
        if let Some(texture) = self.texture {
            GlassSurface::new()
                .backdrop_texture(texture)
                .corner_radius(self.radius)
                .shadow(false)
                .stroke(false)
                .paint(ui, rect);
        }
        // With no texture the translucent tone composites directly over the
        // enclosing glass dialog or sheet, as in GlassTextFieldDefaults.
        let painter = ui.painter_at(rect);
        fill_squircle(&painter, rect, self.radius, background);
        if show_icons {
            if let Some(galley) = suffix {
                let pos = rect.right_center()
                    - vec2(galley.size().x + f32::from(pad), galley.size().y * 0.5);
                painter.galley(pos, galley, label);
            }
            let dx = f32::from(pad) + ICON / 2.;
            for (icon, x) in [
                (self.leading, rect.left() + dx),
                (self.trailing, rect.right() - dx),
            ] {
                if let Some(icon) = icon {
                    icon.paint(
                        &painter,
                        Rect::from_center_size(pos2(x, rect.center().y), Vec2::splat(ICON)),
                        label,
                    );
                }
            }
        }

        let floating = !self.placeholder && !self.label.is_empty() && !self.text.is_empty();
        if floating {
            let offset = vertical / 2;
            margin.top = vertical.saturating_add(offset);
            margin.bottom = vertical - (margin.top - vertical);
        }
        let mut child = ui.new_child(
            UiBuilder::new()
                .max_rect(rect)
                .layout(Layout::top_down(Align::Min)),
        );
        child.set_clip_rect(painter.clip_rect());
        let visuals = child.visuals_mut();
        visuals.selection.bg_fill = accent.gamma_multiply(0.22);
        visuals.selection.stroke.color = accent;
        visuals.text_cursor.stroke.color = accent;
        let original = if enabled
            && (self.read_only || self.reject_limit.is_some() || self.accept.is_some())
        {
            crate::input::transform::filter(
                &child,
                edit_id,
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
        let mut edit = if single {
            TextEdit::singleline(buffer)
        } else {
            TextEdit::multiline(buffer).desired_rows(1)
        }
        .id(edit_id)
        .frame(false)
        .interactive(enabled)
        .password(self.password)
        .font(font.clone())
        .margin(margin)
        .text_color(ink)
        .char_limit(self.limit)
        .desired_width(f32::INFINITY);
        if self.placeholder {
            edit = edit.hint_text(RichText::new(self.label).font(font).color(label));
        }
        let mut response = child.add(edit);
        if let Some(events) = original {
            ui.input_mut(|input| input.events = events);
        }
        if self.read_only {
            // egui counts attempted edits on an immutable buffer as changes.
            response.flags.remove(egui::response::Flags::CHANGED);
        }
        response.rect = rect;
        response.interact_rect = painter.clip_rect();
        if response.changed() {
            ui.ctx().request_repaint();
        }
        if !self.placeholder && !self.label.is_empty() {
            let up = spring(ui, id.with("label"), f32::from(!self.text.is_empty())).clamp(0., 1.);
            let size = egui::lerp(FONT..=FLOATING, up);
            let mut job = egui::text::LayoutJob::simple_singleline(
                self.label.into(),
                FontId::proportional(size),
                label,
            );
            job.wrap = egui::text::TextWrapping::truncate_at_width(text_width);
            let galley = painter.layout_job(job);
            let position = rect.min
                + vec2(
                    f32::from(margin.left),
                    f32::from(vertical) * (1. - 0.5 * up),
                );
            painter.galley(position, galley, label);
        }
        let focus = spring(
            ui,
            id.with("focus"),
            f32::from(enabled && response.has_focus()),
        )
        .clamp(0., 1.);
        if focus > 0. && enabled {
            outline(
                &painter,
                rect,
                self.radius,
                Stroke::new(2. * focus, background.lerp_to_gamma(accent, focus)),
            );
        }
        response
    }
}
