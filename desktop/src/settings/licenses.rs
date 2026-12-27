// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of LicensePage.kt (Apache-2.0).

use std::sync::LazyLock;

use egui::{Align, Frame, Id, Key, Margin, Modifiers, Rect, Response, ScrollArea, Ui, vec2};
use miuix::{ArrowPreference, Button, Card, Dialog, Palette, SmallTitle, Text};

#[cfg(test)]
mod tests;

const NOTICE: &str = include_str!("../../../NOTICE");
const APACHE: &str = include_str!("../../../licenses/Apache-2.0.txt");
const SCOPE: &str = "Windows x64 (MSVC), default features. License fields are shown as \
    declared in Cargo. Build dependencies include procedural macros. Select a crate to \
    copy its crates.io link.";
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
                if let Some(lib) = rows(ui, libraries, upstream.rect.height() + GAP) {
                    let Library { name, version, .. } = lib;
                    // Registry links are outside the desktop host's URL allowlist.
                    ui.ctx()
                        .copy_text(format!("https://crates.io/crates/{name}/{version}"));
                    message = Some(format!("Copied link to {name} {version}"));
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

fn rows<'a>(ui: &mut Ui, libraries: &'a [Library], step: f32) -> Option<&'a Library> {
    // The settings shell owns the scroll area. Measure its uniform two-line
    // cards once, leaving two extra rows on either side for keyboard focus.
    let top = ui.cursor().top();
    let clip = ui.clip_rect().expand(2. * step);
    let start = (((clip.top() - top) / step).floor() as usize).min(libraries.len());
    let end = (((clip.bottom() - top) / step).ceil() as usize).clamp(start, libraries.len());
    ui.add_space(step * start as f32);
    ui.skip_ahead_auto_ids(start);
    let mut clicked = None;
    for lib in &libraries[start..end] {
        let response = ui
            .push_id((lib.name, lib.version), |ui| {
                card(ui, lib.name, &format!("{}, {}", lib.version, lib.license))
            })
            .inner;
        if response.clicked() {
            clicked = Some(lib);
        }
        ui.add_space(GAP);
    }
    ui.add_space(step * (libraries.len() - end) as f32);
    ui.skip_ahead_auto_ids(libraries.len() - end);
    clicked
}

fn scroll_keys(ui: &Ui, rect: Rect) {
    let pressed = |key| ui.input_mut(|i| i.consume_key(Modifiers::NONE, key));
    let page = ui.clip_rect().height() * 0.8;
    if pressed(Key::Home) {
        ui.scroll_to_rect(rect, Some(Align::Min));
    } else if pressed(Key::End) {
        ui.scroll_to_rect(rect, Some(Align::Max));
    } else if pressed(Key::PageUp) {
        ui.scroll_with_delta(vec2(0., page));
    } else if pressed(Key::PageDown) {
        ui.scroll_with_delta(vec2(0., -page));
    }
}

fn notice(ui: &Ui, id: Id, mut open: bool, reset_scroll: bool) {
    if open && ui.input(|i| i.pointer.button_pressed(egui::PointerButton::Extra1)) {
        open = false;
    }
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
