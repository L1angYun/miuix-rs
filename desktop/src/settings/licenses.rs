// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of LicensePage.kt (Apache-2.0).

use std::sync::LazyLock;

use egui::emath::GuiRounding;
use egui::{Align, Frame, Id, Key, Margin, Modifiers, Rect, Response, ScrollArea, Ui, vec2};
use miuix::typography::{TextStyles, uses_platform_metrics};
use miuix::{ArrowPreference, Button, Card, Dialog, Palette, SmallTitle, Text};

#[cfg(test)]
mod tests;

const NOTICE: &str = include_str!("../../../NOTICE");
const APACHE: &str = include_str!("../../../licenses/Apache-2.0.txt");
const SCOPE: &str = "Windows x64 (MSVC), default features. License fields are shown as \
    declared in Cargo. Build dependencies include procedural macros. Select a crate to \
    open its page on crates.io. Hold Shift to copy the link.";
const REGISTRY: &str = "https://crates.io/crates/";
const GAP: f32 = 12.;

struct Library {
    name: &'static str,
    version: &'static str,
    license: &'static str,
}

// Generated offline by tools/generate-licenses.py, never by build.rs.
static LIBRARIES: LazyLock<[Vec<Library>; 3]> = LazyLock::new(|| {
    let mut groups = [Vec::new(), Vec::new(), Vec::new()];
    for line in include_str!("licenses/windows.tsv").lines() {
        let mut fields = line.split('\t');
        let index = match fields.next() {
            Some("normal") => 0,
            Some("both") => 1,
            Some("build") => 2,
            _ => panic!("unknown dependency role"),
        };
        groups[index].push(Library {
            name: fields.next().unwrap(),
            version: fields.next().unwrap(),
            license: fields.next().unwrap(),
        });
    }
    groups
});

// Only exact, versioned entries from the embedded inventory may be opened.
// This runs on an explicit URL command, never on the per-row painting path.
pub(crate) fn listed_crate_url(url: &str) -> bool {
    let Some((name, version)) = url
        .strip_prefix(REGISTRY)
        .and_then(|path| path.split_once('/'))
    else {
        return false;
    };
    LIBRARIES
        .iter()
        .flatten()
        .any(|lib| lib.name == name && lib.version == version)
}

pub(super) fn show(ui: &mut Ui) -> Option<String> {
    let id = ui.id().with("miuix.notice");
    let was_open = ui.data(|d| d.get_temp::<bool>(id).unwrap_or_default());
    let mut open = was_open;
    let list = Frame::NONE
        .inner_margin(Margin::symmetric(12, 0))
        .show(ui, |ui| {
            let mut message = None;
            ui.add_space(GAP);
            let revision = NOTICE
                .lines()
                .find_map(|s| s.strip_prefix("Reference revision "))
                .and_then(|s| s.get(..7))
                .map_or(String::new(), |rev| format!("{rev}, "));
            let upstream = card(ui, "Miuix", &format!("{revision}Apache-2.0 · NOTICE"));
            open |= upstream.clicked();
            ui.add_space(GAP);
            Frame::NONE
                .inner_margin(Margin::symmetric(16, 0))
                .show(ui, |ui| {
                    ui.add(
                        Text::new(SCOPE)
                            .font_size(14.)
                            .color(Palette::of(ui).foreground_variant),
                    );
                });
            ui.add_space(4.);
            let sections = ["Normal only", "Normal and build", "Build only"];
            for (title, libraries) in sections.into_iter().zip(LIBRARIES.iter()) {
                ui.add(SmallTitle::new(&format!("{title} ({})", libraries.len())).inset(16.));
                if let Some((lib, copy)) = rows(ui, libraries, upstream.rect.height() + GAP) {
                    let Library { name, version, .. } = lib;
                    let url = format!("{REGISTRY}{name}/{version}");
                    if copy {
                        ui.ctx().copy_text(url);
                        message = Some(format!("Copied link to {name} {version}"));
                    } else {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                    }
                }
            }
            message
        });
    if !open && ui.memory(|m| m.top_modal_layer().is_none()) {
        scroll_keys(ui, list.response.rect);
    }
    notice(ui, id, open, !was_open);
    list.inner
}

fn card(ui: &mut Ui, name: &str, summary: &str) -> Response {
    let response = Card::new()
        .show(ui, |ui| ui.add(ArrowPreference::new(name).summary(summary)))
        .inner;
    if response.gained_focus() {
        response.scroll_to_me(Some(Align::Center));
    }
    response
}

// The NOTICE row is only an estimate. A crate's name and its Cargo license
// expression can each wrap. Retain those extra lines after the row leaves
// the viewport so the subsequent cards don't jump under the pointer.
#[derive(Clone, Default)]
struct RowOffsets {
    layout: Option<(f32, f32, bool, TextStyles, f32)>,
    tops: Vec<f32>,
}

// The user can release Shift after a click but before the next redraw.
// Read the activation event first so that a copy never launches the browser.
fn copy_requested(response: &Response) -> bool {
    use egui::{Event, PointerButton};
    let pointer = response.clicked_by(PointerButton::Primary);
    let max_dist = response.ctx.options(|o| o.input_options.max_click_dist);
    response.ctx.input(|input| {
        // egui keeps the last click in a batch. A later drag release is
        // still in events, but it did not activate the row. Likewise a
        // repeated key must not override a fresh press in the same batch.
        let mut origin = None;
        let mut dragged = false;
        let mut copy = input.modifiers.shift;
        for event in &input.events {
            match event {
                Event::PointerButton {
                    button: PointerButton::Primary,
                    pressed,
                    pos,
                    modifiers,
                } if pointer => {
                    if *pressed {
                        origin = Some(*pos);
                        dragged = false;
                    } else if !dragged {
                        copy = modifiers.shift;
                    }
                }
                Event::PointerMoved(pos) if pointer => {
                    dragged |= origin.is_some_and(|start| start.distance(*pos) > max_dist);
                }
                Event::Key {
                    key: Key::Enter | Key::Space,
                    pressed: true,
                    repeat: false,
                    modifiers,
                    ..
                } if !pointer => copy = modifiers.shift,
                _ => {}
            }
        }
        copy
    })
}

fn rows<'a>(ui: &mut Ui, libraries: &'a [Library], step: f32) -> Option<(&'a Library, bool)> {
    let count = libraries.len();
    let step = step.round_ui();
    let layout = (
        ui.available_width(),
        ui.pixels_per_point(),
        uses_platform_metrics(ui),
        TextStyles::of(ui),
        step,
    );
    let id = ui.next_auto_id();
    let mut cache = ui
        .data_mut(|d| d.remove_temp::<RowOffsets>(id))
        .unwrap_or_default();
    if cache.layout != Some(layout) || cache.tops.len() != count + 1 {
        cache.layout = Some(layout);
        cache.tops.clear();
        cache.tops.extend((0..=count).map(|i| i as f32 * step));
    }
    let tops = &mut cache.tops;
    let origin = ui.cursor().top();
    let clip = ui.clip_rect().expand(2. * step);
    let start = tops
        .partition_point(|&y| y <= clip.top() - origin)
        .saturating_sub(1);
    ui.add_space(tops[start]);
    // Keep one push_id per row, including the clipped groups before this one.
    ui.skip_ahead_auto_ids(start);
    let mut clicked = None;
    let mut end = start;
    let mut delta = 0.;
    while end < count && ui.cursor().top() < clip.bottom() {
        let top = ui.cursor().top();
        let lib = &libraries[end];
        let response = ui
            .push_id((lib.name, lib.version), |ui| {
                card(ui, lib.name, &format!("{}, {}", lib.version, lib.license))
            })
            .inner;
        if response.clicked() {
            clicked = Some((lib, copy_requested(&response)));
        }
        ui.add_space(GAP);
        let bottom = tops[end] + (ui.cursor().top() - top).round_ui();
        end += 1;
        delta = bottom - tops[end];
        tops[end] = bottom;
    }
    if delta != 0. {
        for y in &mut tops[end + 1..] {
            *y += delta;
        }
    }
    ui.add_space(tops[count] - tops[end]);
    ui.skip_ahead_auto_ids(count - end);
    ui.data_mut(|d| d.insert_temp(id, cache));
    clicked
}

fn scroll_keys(ui: &Ui, rect: Rect) {
    if !ui.is_enabled() {
        return;
    }
    let pressed = |key| ui.input_mut(|i| i.consume_key(Modifiers::NONE, key));
    let page = ui.clip_rect().height() * 0.8;
    // End can cross previously unseen multiline cards. Follow changes to
    // the estimated extent only during that jump, never after new input.
    let id = ui.id().with("license-end");
    let pass = ui.ctx().cumulative_pass_nr();
    let pending = ui
        .data_mut(|d| d.remove_temp::<(u64, f32)>(id))
        .filter(|&(next, _)| next == pass)
        .filter(|_| {
            ui.input(|i| {
                !i.pointer.any_down()
                    && i.raw_scroll_delta.y == 0.
                    && !i
                        .events
                        .iter()
                        .any(|e| matches!(e, egui::Event::Key { pressed: true, .. }))
            })
        });
    if pressed(Key::Home) {
        // PrimaryHeader puts the expanded app bar's padding inside the
        // scroll area, before the license list. Keep that padding on Home.
        let content = ui
            .stack()
            .iter()
            .find(|node| node.kind() == Some(egui::UiKind::ScrollArea))
            .map_or(rect, |node| node.max_rect);
        ui.scroll_to_rect(content, Some(Align::Min));
    } else if pressed(Key::End) || pending.is_some() {
        if pending.is_none_or(|(_, h)| h != rect.height()) {
            ui.scroll_to_rect(rect, Some(Align::Max));
        }
        if rect.bottom() > ui.clip_rect().bottom() {
            ui.data_mut(|d| d.insert_temp(id, (pass + 1, rect.height())));
        }
    } else if pressed(Key::PageUp) {
        ui.scroll_with_delta(vec2(0., page));
    } else if pressed(Key::PageDown) {
        ui.scroll_with_delta(vec2(0., -page));
    }
}

fn notice(ui: &Ui, id: Id, mut open: bool, reset_scroll: bool) {
    Dialog::new("Miuix · Apache-2.0")
        .id(id)
        .scrollable(false)
        .min_body_height(132.)
        .show_open(ui.ctx(), &mut open, |ui| {
            let height = (ui.available_height() - 64.).clamp(72., 520.);
            let mut scroll = ScrollArea::vertical();
            if reset_scroll {
                scroll = scroll.vertical_scroll_offset(0.);
            }
            scroll
                .min_scrolled_height(0.)
                .max_height(height)
                .show(ui, |ui| {
                    for text in [NOTICE, APACHE] {
                        ui.add(egui::Label::new(text).wrap().selectable(true));
                    }
                    scroll_keys(ui, ui.min_rect());
                });
            ui.add_space(GAP);
            if ui
                .add(Button::new("Close").width(ui.available_width()))
                .clicked()
            {
                ui.close();
            }
        });
    ui.data_mut(|d| d.insert_temp(id, open));
}
