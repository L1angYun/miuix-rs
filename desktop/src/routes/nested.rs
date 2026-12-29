// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of the Apache-2.0 NestedNavTestPage.kt.

use super::*;
use std::fmt::Write;

const BACK_HINT: &str = concat!(
    "System back pops the inner stack below first. At inner ",
    "level 1 it falls through and pops this page. While another ",
    "page covers this one, back never touches the inner stack."
);

pub(super) struct NestedDisplay {
    display: NavDisplay<usize>,
    // A slide paints adjacent depths. Keep just those two labels instead
    // of allocating a vector of strings per layer on every animation frame.
    titles: [(usize, String); 2],
}

impl NestedDisplay {
    pub(super) fn new(id: Id) -> Self {
        // InnerRoute.Level does not opt into swipeDismiss. The outer
        // AppNavHost still owns horizontal gestures over the whole card.
        let mut display = NavDisplay::new(id.with("inner"));
        display.swipe_enabled = false;
        Self {
            display,
            titles: Default::default(),
        }
    }
}

impl Destination {
    pub(super) fn update_inner(&mut self, ctx: &Context, bounds: egui::Rect, input: bool) {
        if let Some(nested) = &mut self.nested {
            nested.display.update(ctx, &mut self.inner, bounds, input);
        }
    }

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
            if !ui.is_rect_visible(viewport) {
                return;
            }
            let nested = self.nested.as_mut().expect("nested route has a display");
            for layer in nested.display.layers() {
                let depth = *layer.key;
                let title = &mut nested.titles[depth % 2];
                if title.0 != depth {
                    let mut label = String::from("Level 1");
                    for n in 2..=depth {
                        write!(label, " / {n}").unwrap();
                    }
                    *title = (depth, label);
                }
                layer.show(ui, viewport, colors.surface_container, |ui| {
                    level(ui, depth, &title.1, &mut self.inner, nav);
                });
            }
            nested.display.shield(ui, viewport);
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
    title: &str,
    inner: &mut NavController<usize>,
    outer: &mut NavController<&'static str>,
) {
    ui.add(SmallTitle::new(title));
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
