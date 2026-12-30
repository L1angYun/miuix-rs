// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from the Apache-2.0 GlassDropdownPreference.kt and
// GlassDropdownEntries.kt in compose-miuix-ui/miuix.

//! Preference rows with caller-owned selections and an animated glass menu.
//!
//! ```
//! use miuix::GlassDropdownPreference;
//! fn settings(ui: &mut egui::Ui, theme: &mut usize) {
//!     ui.add(GlassDropdownPreference::new("Theme", theme, &["System", "Light", "Dark"])
//!         .summary("Choose the application appearance"));
//! }
//! ```

use crate::{
    DropdownEntry, DropdownItem, DropdownResponse, GlassDropdownPopup, GlassSurface, Palette,
    Preference, Symbol,
    glass_popup::MenuOptions,
    list_popup::{store_popup_state, viewport_key},
    typography::{TextStyles, platform_dp},
};
use egui::{
    Margin, Popup, Rect, Response, Sense, TextureId, Ui, Vec2, Widget, WidgetInfo, WidgetType,
};
use std::borrow::Cow;

type Slot<'a> = Box<dyn FnOnce(&mut Ui) + 'a>;
type Row<'a> = Box<dyn FnOnce(&mut Ui, &mut dyn FnMut(&mut Ui)) -> Response + 'a>;

#[derive(Clone, Copy)]
enum Choices<'a> {
    Labels(&'a [&'a str]),
    Entry(DropdownEntry<'a>),
    Groups(&'a [DropdownEntry<'a>]),
}

impl<'a> Choices<'a> {
    fn has_items(self) -> bool {
        match self {
            Self::Labels(labels) => !labels.is_empty(),
            Self::Entry(entry) => !entry.items.is_empty(),
            Self::Groups(groups) => groups.iter().any(|g| !g.items.is_empty()),
        }
    }

    fn value(self, index: Option<usize>) -> Cow<'a, str> {
        match self {
            Self::Labels(labels) => index
                .and_then(|i| labels.get(i).copied())
                .unwrap_or_default()
                .into(),
            Self::Entry(entry) => {
                let selected = match index {
                    Some(i) => entry.items.get(i),
                    None => entry.items.iter().find(|item| item.selected),
                };
                Cow::Borrowed(selected.map_or("", |item| item.text))
            }
            Self::Groups(groups) => {
                let mut labels = groups
                    .iter()
                    .flat_map(|g| g.items)
                    .filter(|item| item.selected && !item.text.trim().is_empty())
                    .map(|item| item.text);
                let mut value = Cow::Borrowed(labels.next().unwrap_or_default());
                for label in labels {
                    let text = value.to_mut();
                    text.push('\n');
                    text.push_str(label);
                }
                value
            }
        }
    }

    // Keep indexed rows borrowed as well. The popup probes a bounded prefix
    // and traverses the full iterator only while accepting input.
    fn popup(self, index: Option<usize>, popup: GlassDropdownPopup<'_>) -> Option<(usize, usize)> {
        match self {
            Self::Groups(groups) => popup.show(groups),
            Self::Entry(entry) if index.is_none() => popup.show(&[entry]),
            Self::Entry(entry) => popup.show_items(
                1,
                entry.items.iter().enumerate().map(|(i, item)| {
                    (
                        0,
                        i,
                        item.enabled(entry.enabled && item.enabled)
                            .selected(index == Some(i)),
                    )
                }),
            ),
            Self::Labels(labels) => popup.show_items(
                1,
                labels
                    .iter()
                    .enumerate()
                    .map(|(i, label)| (0, i, DropdownItem::new(label).selected(index == Some(i)))),
            ),
        }
    }
}

/// A clickable preference with a trailing selection and glass dropdown.
///
/// Empty lists disable the row. For independently selected groups, handle
/// [`DropdownResponse::activated`] and supply updated item flags each frame.
#[must_use = "call show or add the preference to a Ui"]
pub struct GlassDropdownPreference<'a> {
    title: &'a str,
    summary: Option<&'a str>,
    icon: Option<Symbol>,
    choices: Choices<'a>,
    selected: Option<&'a mut usize>,
    enabled: bool,
    show_value: bool,
    collapse: bool,
    root_scaffold: bool,
    surface: GlassSurface,
    width: Option<f32>,
    row: Option<Row<'a>>,
    margin: Margin,
    start: Option<(f32, Slot<'a>)>,
    bottom: Option<Slot<'a>>,
    on_expanded_change: Option<Box<dyn FnOnce(bool) + 'a>>,
    options: MenuOptions<'a>,
    icons: &'a [crate::DropdownIcon<'a>],
}

impl<'a> GlassDropdownPreference<'a> {
    /// Bind a list of labels to a caller-owned index.
    pub fn new(title: &'a str, selected: &'a mut usize, labels: &'a [&'a str]) -> Self {
        Self::build(title, Some(selected), Choices::Labels(labels))
    }

    /// Bind an index to options with optional icons and summaries.
    pub fn from_items(
        title: &'a str,
        selected: &'a mut usize,
        items: &'a [DropdownItem<'a>],
    ) -> Self {
        Self::build(
            title,
            Some(selected),
            Choices::Entry(DropdownEntry::new(items)),
        )
    }

    /// Use the entry's selection flags and report activations through `show`.
    pub fn from_entry(title: &'a str, entry: DropdownEntry<'a>) -> Self {
        Self::build(title, None, Choices::Entry(entry))
    }

    /// Preserve original group indices, including positions occupied by empty groups.
    pub fn from_entries(title: &'a str, entries: &'a [DropdownEntry<'a>]) -> Self {
        Self::build(title, None, Choices::Groups(entries))
    }

    fn build(title: &'a str, selected: Option<&'a mut usize>, choices: Choices<'a>) -> Self {
        Self {
            title,
            summary: None,
            icon: None,
            choices,
            selected,
            enabled: true,
            show_value: true,
            collapse: !matches!(choices, Choices::Groups(groups) if groups.len() > 1),
            root_scaffold: true,
            surface: GlassSurface::new(),
            width: None,
            row: None,
            margin: Margin::same(16),
            start: None,
            bottom: None,
            on_expanded_change: None,
            options: MenuOptions::default(),
            icons: &[],
        }
    }

    crate::glass_popup::menu_options!();
    crate::menus::row_icon_options!(icons);

    pub fn summary(mut self, summary: &'a str) -> Self {
        self.summary = Some(summary);
        self
    }

    /// Supply a custom clickable row in place of the standard title,
    /// summary and leading slot. Call the trailing renderer once within
    /// the row so the glass popup can follow and fade the live value.
    pub fn row(
        mut self,
        draw: impl FnOnce(&mut Ui, &mut dyn FnMut(&mut Ui)) -> Response + 'a,
    ) -> Self {
        self.row = Some(Box::new(draw));
        self
    }

    /// Add a leading symbol to the preference row.
    pub fn icon(mut self, icon: Symbol) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn show_value(mut self, show: bool) -> Self {
        self.show_value = show;
        self
    }

    /// Defaults to closing after selection for at most one supplied group.
    pub fn collapse_on_selection(mut self, collapse: bool) -> Self {
        self.collapse = collapse;
        self
    }

    /// Set to false to keep the popup and its dismiss area in the nearest Scaffold.
    pub fn render_in_root_scaffold(mut self, root: bool) -> Self {
        self.root_scaffold = root;
        self
    }

    /// Configure the glass material, including its optional backdrop.
    pub fn surface(mut self, surface: GlassSurface) -> Self {
        self.surface = surface;
        self
    }

    /// Override the default popup width, subject to the glass popup limits.
    pub fn width(mut self, width: f32) -> Self {
        if width.is_finite() {
            self.width = Some(width);
        }
        self
    }

    /// Set the backdrop without changing the other surface settings.
    pub fn backdrop_texture(mut self, texture: TextureId) -> Self {
        self.surface = self.surface.backdrop_texture(texture);
        self
    }

    /// Padding shared by the standard row's header, actions and bottom content.
    pub fn inside_margin(mut self, margin: Margin) -> Self {
        self.margin = margin;
        self
    }

    /// Use a custom leading slot in place of the symbol. The slot measures
    /// its content up to `width` points and mirrors with the reading direction.
    pub fn start_action(mut self, width: f32, content: impl FnOnce(&mut Ui) + 'a) -> Self {
        self.start = Some((width.max(0.), Box::new(content)));
        self
    }

    /// Place an optional control below the header, inside the standard row.
    pub fn bottom_action(mut self, content: impl FnOnce(&mut Ui) + 'a) -> Self {
        self.bottom = Some(Box::new(content));
        self
    }

    /// Notify the caller once per opening or dismissal.
    pub fn on_expanded_change(mut self, callback: impl FnOnce(bool) + 'a) -> Self {
        self.on_expanded_change = Some(Box::new(callback));
        self
    }

    pub fn show(self, ui: &mut Ui) -> DropdownResponse {
        let selected = self.selected.as_deref().copied();
        let enabled = self.enabled && self.choices.has_items();
        let value = if self.show_value {
            self.choices.value(selected)
        } else {
            Cow::Borrowed("")
        };
        let mounted_id = viewport_key(ui.ctx(), ui.auto_id_with("glass.preference.mounted"));
        let mounted = ui
            .data_mut(|d| d.remove_temp::<bool>(mounted_id))
            .unwrap_or(false);
        let held = self.options.open == Some(true)
            || (mounted && (self.options.open.is_none() || ui.ctx().style().animation_time > 0.));
        let mut bottom = self.bottom;
        let row = ui
            .add_enabled_ui(enabled, |ui| {
                let paint_value = |ui: &mut Ui| {
                    let start = ui
                        .ctx()
                        .graphics_mut(|g| g.entry(ui.layer_id()).next_idx().0);
                    let rect = end_action(ui, &value);
                    let end = ui
                        .ctx()
                        .graphics_mut(|g| g.entry(ui.layer_id()).next_idx().0);
                    (
                        rect,
                        crate::glass_popup::clipped_anchor(rect, ui.clip_rect()),
                        start..end,
                    )
                };
                if let Some(draw) = self.row {
                    let mut anchor = None;
                    let response = draw(ui, &mut |ui| anchor = Some(paint_value(ui)));
                    return egui::InnerResponse {
                        inner: anchor.unwrap_or((response.rect, Rect::NOTHING, 0..0)),
                        response,
                    };
                }
                let mut preference = Preference::new(self.title)
                    .inside_margin(self.margin)
                    .hold_down_state(held)
                    .clickable();
                if let Some(summary) = self.summary {
                    preference = preference.summary(summary);
                }
                if let Some((width, start)) = self.start {
                    preference = preference.start_action(move |ui| {
                        let width = platform_dp(ui, width).min(ui.available_width());
                        let mut slot = ui.available_rect_before_wrap();
                        if ui.layout().prefer_right_to_left() {
                            slot.min.x = slot.right() - width;
                        } else {
                            slot.max.x = slot.left() + width;
                        }
                        let mut leading = ui.new_child(egui::UiBuilder::new().max_rect(slot));
                        let mut clip = leading.clip_rect();
                        clip.min.x = slot.left();
                        clip.max.x = slot.right();
                        leading.shrink_clip_rect(clip);
                        start(&mut leading);
                        let mut used = leading.min_rect();
                        used.min.x = used.left().max(slot.left());
                        used.max.x = used.right().min(slot.right());
                        if used.width() > 0. {
                            ui.expand_to_include_rect(used);
                        }
                    });
                } else if let Some(icon) = self.icon {
                    preference = preference.start_action(move |ui| {
                        let p = Palette::of(ui);
                        let tint = if crate::nav::paint_enabled(ui) {
                            p.on_surface
                        } else {
                            p.disabled_text
                        };
                        let size = Vec2::splat(platform_dp(ui, 24.));
                        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                        icon.paint(ui.painter(), rect, tint);
                    });
                }
                if let Some(action) = bottom.take() {
                    preference = preference.bottom_action(action);
                }
                preference.show_with_custom_role(ui, paint_value)
            })
            .inner;
        // A caller-supplied row owns its own layout and click targets.
        if let Some(bottom) = bottom {
            ui.add_enabled_ui(enabled, bottom);
        }
        let mut response = row.response;
        response.widget_info(|| {
            WidgetInfo::labeled(WidgetType::ComboBox, response.enabled(), self.title)
        });

        // The row owns the action, but the panel follows the live value
        // bounds when a scroll or a change of selection repositions them.
        let ctx = ui.ctx();
        let id = Popup::default_response_id(&response);
        let was_open = Popup::is_id_open(ctx, id);
        let enabled = enabled && response.enabled();
        let (value_rect, visible_value, commands) = row.inner;
        let bounds = ctx
            .layer_transform_to_global(response.layer_id)
            .map_or(visible_value, |transform| transform * visible_value);
        let mut popup = GlassDropdownPopup::new(&response)
            .row_icons(self.icons)
            .surface(self.surface)
            .value_anchor(bounds)
            .right_to_left(crate::controls::reading_rtl(ui))
            .collapse_on_selection(self.collapse);
        popup.options = self.options;
        popup.options.preference = true;
        popup.options.text_styles = Some(TextStyles::of(ui));
        if !self.root_scaffold
            && let Some(host) = crate::menus::scaffold_bounds(ui)
        {
            popup = popup.window_bounds(host);
        }
        if !enabled {
            popup = popup.open(false);
        }
        if let Some(width) = self.width {
            popup = popup.width(width);
        }
        let activated = self.choices.popup(selected, popup);
        let expanded = enabled && Popup::is_id_open(ctx, id);
        if !was_open && expanded && response.clicked() {
            crate::perform_haptic_feedback(
                ctx,
                response.id,
                crate::HapticFeedbackType::ContextClick,
            );
        }
        let preview = GlassDropdownPopup::anchor_progress(ctx, id);
        // The row is held from expansion through dismissal. Only its value
        // waits for the popup's first transition sample before fading.
        let hold = expanded || preview.is_some();
        // A window or its row can disappear without a closing pass. Keep
        // live anchor state on the same lifecycle as the popup recording.
        if hold {
            store_popup_state(ctx, mounted_id, true, [None; 2]);
        }
        if mounted != hold {
            ctx.request_repaint();
        }
        let alpha = value_alpha(ui, id, preview);
        if alpha < 1. && !commands.is_empty() && !ctx.will_discard() {
            // GlassPopupAnchorValue applies a 4dp blur to the value and
            // chevron as they fade. The rest of the preference stays sharp.
            let mut value_shapes = Vec::new();
            ctx.graphics_mut(|graphics| {
                let list = graphics.entry(response.layer_id);
                for idx in commands {
                    let idx = egui::layers::ShapeIdx(idx);
                    if alpha <= 0. {
                        list.reset_shape(idx);
                    } else {
                        list.mutate_shape(idx, |entry| {
                            let shape = std::mem::replace(&mut entry.shape, egui::Shape::Noop);
                            value_shapes.push((entry.clip_rect, shape));
                        });
                    }
                }
            });
            if !value_shapes.is_empty() {
                // Recorded commands already carry their parent's opacity.
                let painter = ctx
                    .layer_painter(response.layer_id)
                    .with_clip_rect(ui.clip_rect());
                let radius_px = 4. * ui.pixels_per_point() * (1. - alpha);
                crate::glass_popup::paint_layer(
                    &painter,
                    None,
                    value_rect,
                    alpha,
                    radius_px,
                    |p| {
                        for (clip, shape) in value_shapes {
                            p.with_clip_rect(clip).add(shape);
                        }
                    },
                );
            }
        }
        if was_open
            && !expanded
            && enabled
            && (activated.is_some() || ctx.input(|i| i.key_pressed(egui::Key::Escape)))
        {
            response.request_focus();
        }
        if let Some((_, index)) = activated {
            let changed = match self.selected {
                Some(current) => std::mem::replace(current, index) != index,
                None => true,
            };
            if changed {
                response.mark_changed();
            }
            ctx.request_repaint();
        }
        let key = viewport_key(ctx, id.with("glass.preference.expanded"));
        let previous = ctx
            .data_mut(|d| d.remove_temp::<bool>(key))
            .unwrap_or(false);
        if expanded {
            store_popup_state(ctx, key, true, [None; 2]);
        }
        if previous != expanded
            && let Some(notify) = self.on_expanded_change
        {
            notify(expanded);
        }
        DropdownResponse {
            response,
            activated,
            expanded,
        }
    }
}

impl Widget for GlassDropdownPreference<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        self.show(ui).response
    }
}

#[derive(Clone, Copy, Default)]
struct ValueFade {
    alpha: f32,
    velocity: f32,
    preview: f32,
    frame: u64,
}

fn value_alpha(ui: &Ui, id: egui::Id, preview: Option<f32>) -> f32 {
    let target = f32::from(preview.is_none());
    let key = viewport_key(ui.ctx(), id.with("miuix.glass.value"));
    let frame = ui.ctx().cumulative_frame_nr();
    let previous = ui.data_mut(|d| d.remove_temp::<ValueFade>(key));
    if previous.is_none() && preview.is_none() {
        return 1.;
    }
    let mut fade = previous.unwrap_or(ValueFade {
        alpha: 1.,
        velocity: 0.,
        preview: 0.,
        frame,
    });
    if let Some(progress) = preview {
        fade.preview = progress;
    }
    if ui.style().animation_time <= 0. {
        fade.alpha = target;
        fade.velocity = 0.;
    } else if frame != fade.frame {
        fade.frame = frame;
        crate::glass_popup::spring(
            &mut fade.alpha,
            &mut fade.velocity,
            ui.input(|i| i.stable_dt),
            target,
            0.95,
            0.35,
        );
    }
    let moving = fade.alpha != target || fade.velocity != 0.;
    if moving {
        ui.ctx().request_repaint();
    }
    if moving || preview.is_some() {
        store_popup_state(ui.ctx(), key, fade, [None; 2]);
    }
    fade.alpha.max(fade.preview).clamp(0., 1.)
}

fn end_action(ui: &mut Ui, value: &str) -> Rect {
    crate::preferences::end_actions::dropdown(ui, value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_value_tracks_its_own_clip_and_a_missing_value_uses_the_row_end() {
        use egui::{
            Align, CentralPanel, Context, Id, Layout, Pos2, RawInput, UiBuilder, pos2, vec2,
        };
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        for (with_value, right) in [(true, 490.), (false, 280.)] {
            let mut id = Id::NULL;
            let mut index = 0;
            let row = Rect::from_min_max(pos2(right - 160., 120.), pos2(right, 168.));
            let clip = row.with_max_x(right - 8.);
            for _ in 0..2 {
                let raw = RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(640., 480.))),
                    ..Default::default()
                };
                let _ = ctx.run(raw, |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        let out = GlassDropdownPreference::new("Sort", &mut index, &["Title"])
                            .open(true)
                            .width(200.)
                            .row(|ui, draw| {
                                let mut slot = ui.new_child(
                                    UiBuilder::new()
                                        .max_rect(row)
                                        .layout(Layout::right_to_left(Align::Center)),
                                );
                                slot.set_clip_rect(clip);
                                if with_value {
                                    draw(&mut slot);
                                }
                                slot.interact(row, Id::new("custom preference"), Sense::click())
                            })
                            .show(ui);
                        id = Popup::default_response_id(&out.response);
                    });
                });
            }
            let panel = ctx.viewport(|vp| vp.prev_pass.widgets.get(id).unwrap().rect);
            assert_eq!(panel.right(), clip.right());
        }
    }

    #[test]
    fn a_single_value_keeps_the_original_label_borrowed() {
        let items = [DropdownItem::new("Name").selected(true)];
        let entries = [DropdownEntry::new(&items)];
        for (choices, selected) in [
            (Choices::Labels(&["Name"]), Some(0)),
            (Choices::Entry(entries[0]), Some(0)),
            (Choices::Groups(&entries), None),
        ] {
            assert!(matches!(choices.value(selected), Cow::Borrowed("Name")));
        }
    }

    #[test]
    fn grouped_values_skip_empty_groups_and_blank_labels() {
        let first = [DropdownItem::new("A").selected(true)];
        let last = [
            DropdownItem::new("  ").selected(true),
            DropdownItem::new("B").selected(true).enabled(false),
        ];
        let groups = [
            DropdownEntry::new(&[]),
            DropdownEntry::new(&first).enabled(false),
            DropdownEntry::new(&last),
        ];
        let choices = Choices::Groups(&groups);
        assert_eq!(choices.value(None), "A\nB");
        assert!(choices.has_items());
        assert!(!Choices::Groups(&[DropdownEntry::new(&[])]).has_items());
        assert!(!GlassDropdownPreference::from_entries("Test", &groups).collapse);
    }

    #[test]
    fn bound_index_overrides_item_flags_without_clamping() {
        let items = [
            DropdownItem::new("A").selected(true),
            DropdownItem::new("B"),
        ];
        let choices = Choices::Entry(DropdownEntry::new(&items));
        assert_eq!(choices.value(None), "A");
        assert_eq!(choices.value(Some(1)), "B");
        assert_eq!(choices.value(Some(9)), "");
        assert_eq!(Choices::Labels(&["A", "B"]).value(Some(1)), "B");
    }

    #[test]
    fn only_opening_the_preference_by_user_action_emits_a_context_click() {
        use egui::{CentralPanel, Context, Event, Modifiers, PointerButton, RawInput};
        let ctx = Context::default();
        ctx.style_mut(|style| style.animation_time = 0.);
        let mut index = 0;
        let mut draw = |events| {
            let mut row = None;
            let _ = ctx.run(
                RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().show(ctx, |ui| {
                        row = Some(
                            GlassDropdownPreference::new("Mode", &mut index, &["A", "B"]).show(ui),
                        );
                    });
                },
            );
            (row.unwrap(), crate::take_haptic_events(&ctx))
        };
        let (row, requests) = draw(vec![]);
        assert!(requests.is_empty());
        let pos = row.response.rect.center();
        let button = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        assert!(
            draw(vec![Event::PointerMoved(pos), button(true)])
                .1
                .is_empty()
        );
        let (opened, requests) = draw(vec![button(false)]);
        assert!(opened.expanded);
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].source, row.response.id);
        assert_eq!(requests[0].kind, crate::HapticFeedbackType::ContextClick);
        assert!(draw(vec![]).1.is_empty());
        let (closed, requests) = draw(vec![Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }]);
        assert!(!closed.expanded);
        assert!(requests.is_empty());
    }

    #[test]
    fn recreating_a_child_viewport_resets_the_glass_preference_anchor() {
        use egui::{Context, Id, Pos2, RawInput, UiBuilder, ViewportId, vec2};
        let ctx = Context::default();
        ctx.set_embed_viewports(false);
        ctx.style_mut(|s| s.animation_time = 0.);
        let child = ViewportId::from_hash_of("settings");
        let input = |viewport_id| {
            let mut raw = RawInput {
                viewport_id,
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(440., 600.))),
                ..Default::default()
            };
            raw.viewports.entry(child).or_default().parent = Some(ViewportId::ROOT);
            raw
        };
        let create = || {
            let _ = ctx.run(input(ViewportId::ROOT), |ctx| {
                ctx.show_viewport_deferred(child, Default::default(), |_, _| {});
            });
        };
        let render = |open| {
            let mut events = Vec::new();
            let mut keys = None;
            let mut index = 0;
            let _ = ctx.run(input(child), |ctx| {
                let mut ui = Ui::new(ctx.clone(), Id::new("panel"), UiBuilder::new());
                let mounted = viewport_key(ctx, ui.auto_id_with("glass.preference.mounted"));
                let row = GlassDropdownPreference::new("Theme", &mut index, &["Day", "Night"])
                    .open(open)
                    .on_expanded_change(|v| events.push(v))
                    .show(&mut ui);
                assert_eq!(row.expanded, open);
                let id = Popup::default_response_id(&row.response);
                keys = Some((mounted, viewport_key(ctx, id.with("miuix.glass.value"))));
            });
            (events, keys.unwrap())
        };

        create();
        assert_eq!(render(true).0, [true]);
        let (events, (mounted, value)) = render(true);
        assert!(events.is_empty());
        assert_eq!(ctx.data(|d| d.get_temp::<bool>(mounted)), Some(true));
        assert!(ctx.data(|d| d.get_temp::<ValueFade>(value).is_some()));

        // Close the whole window without giving its menu a dismissal frame.
        let _ = ctx.run(RawInput::default(), |_| {});
        assert_eq!(ctx.cumulative_pass_nr_for(child), 0);
        assert!(ctx.data(|d| d.get_temp::<bool>(mounted).is_none()));
        assert!(ctx.data(|d| d.get_temp::<ValueFade>(value).is_none()));
        create();
        assert!(render(false).0.is_empty());
        assert_eq!(render(true).0, [true]);
    }

    #[test]
    fn disabling_an_open_preference_dismisses_and_notifies_only_once() {
        let ctx = egui::Context::default();
        let mut state = Vec::new();
        let mut selected = 1;
        let mut id = egui::Id::NULL;
        for (open, enabled) in [
            (false, true),
            (true, true),
            (true, true),
            (false, false),
            (false, false),
        ] {
            if open {
                Popup::open_id(&ctx, id);
            }
            let _ = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let row = GlassDropdownPreference::new("Mode", &mut selected, &["A", "B"])
                        .enabled(enabled)
                        .on_expanded_change(|expanded| state.push(expanded))
                        .show(ui);
                    id = Popup::default_response_id(&row.response);
                    assert_eq!(row.expanded, open);
                    assert!(row.activated.is_none());
                });
            });
            assert!(crate::take_haptic_events(&ctx).is_empty());
        }
        assert_eq!(state, [true, false]);
        assert_eq!(selected, 1);
        assert!(!Popup::is_id_open(&ctx, id));
    }

    #[test]
    fn empty_and_disabled_rows_cannot_open_or_change_selection() {
        let ctx = egui::Context::default();
        let mut index = 7;
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let empty = GlassDropdownPreference::new("Empty", &mut index, &[]).show(ui);
                assert!(!empty.response.enabled() && !empty.expanded);
                let disabled = GlassDropdownPreference::new("Disabled", &mut index, &["A"])
                    .summary("Unavailable")
                    .icon(Symbol::Ok)
                    .enabled(false)
                    .show(ui);
                assert!(!disabled.response.enabled() && !disabled.expanded);
                assert_eq!(disabled.activated, None);
                assert!(!disabled.response.changed());
            });
        });
        assert_eq!(index, 7);
    }
}
