// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of the Apache-2.0 NestedNavTestPage.kt.

use super::*;

const BACK_HINT: &str = concat!(
    "System back pops the inner stack below first. At inner ",
    "level 1 it falls through and pops this page. While another ",
    "page covers this one, back never touches the inner stack."
);

impl Destination {
    pub(super) fn show_nested(
        &mut self,
        ui: &mut Ui,
        colors: Palette,
        nav: &mut NavController<&'static str>,
    ) {
        navigation::section(ui, "Back semantics", |ui| {
            navigation::row(ui, "One back stream, nested", BACK_HINT, false, None);
        });
        navigation::section(ui, "Inner stack", |ui| {
            let (viewport, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), 420.), Sense::hover());
            // The outer transition shield blocks pointer gestures, not
            // keyboard Back for a logically active nested dispatcher.
            self.inner_display.update(
                ui.ctx(),
                &mut self.inner,
                viewport.intersect(ui.clip_rect()),
                self.inner_owns_system_back,
            );
            for layer in self.inner_display.layers() {
                layer.show(ui, viewport, colors.surface_container, |ui| {
                    level(ui, *layer.key, &mut self.inner, nav);
                });
            }
            self.inner_display.shield(ui, viewport);
        });
    }
}

pub(super) fn push_inner(stack: &mut NavController<usize>, depth: usize) -> bool {
    let next = depth + 1;
    if stack.current() != Some(&depth) || stack.back_stack.contains(&next) {
        return false;
    }
    stack.push(next);
    true
}

fn level(
    ui: &mut Ui,
    depth: usize,
    inner: &mut NavController<usize>,
    outer: &mut NavController<&'static str>,
) {
    let title = (1..=depth)
        .map(|n| n.to_string())
        .collect::<Vec<_>>()
        .join(" / ");
    ui.add(SmallTitle::new(&format!("Level {title}")));
    if navigation::row(
        ui,
        "Push inner level",
        "System back pops it before this page",
        false,
        Some(&[]),
    )
    .clicked()
        && push_inner(inner, depth)
    {
        ui.ctx().request_repaint();
    }
    if depth > 1
        && ui.add(ArrowPreference::new("Pop inner level")).clicked()
        && inner.back_stack.len() > 1
        && inner.current() == Some(&depth)
        && inner.pop()
    {
        ui.ctx().request_repaint();
    }
    if navigation::row(
        ui,
        "Push an outer page on top",
        "Back then pops the outer page, not this stack",
        false,
        Some(&[]),
    )
    .clicked()
    {
        outer.push("Navigation test");
        ui.ctx().request_repaint();
    }
}
