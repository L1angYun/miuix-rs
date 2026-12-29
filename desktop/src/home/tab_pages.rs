// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// TabRowSection.kt keeps the plain row independent of the paged card.
use super::{Card, GAP, Home, Sense, TABS, TabRow, Ui, vec2};

impl Home {
    pub(super) fn tabs(&mut self, ui: &mut Ui) {
        let row = TabRow::new(&mut self.tab, &TABS[..3]).plain();
        let scrolls = row.is_scrollable(ui);
        let plain = ui.add(row);
        if scrolls && plain.interact_rect.is_positive() {
            self.horizontal_children.push(plain.interact_rect);
        }
        ui.add_space(GAP);
        Card::new().padding(16).show(ui, |ui| {
            let count = TABS.len();
            let mut selected = self.pager.position().round() as usize;
            // TabRowSection binds to pagerState.currentPage, not the
            // requested destination. Do not flash the target on click.
            let row = TabRow::new(&mut selected, &TABS)
                .controlled(true)
                .on_select(|target| self.pager.request_page(target));
            let scrolls = row.is_scrollable(ui);
            let hit = ui.add(row);
            if scrolls && hit.interact_rect.is_positive() {
                self.horizontal_children.push(hit.interact_rect);
            }
            ui.add_space(GAP);
            let style = miuix::typography::TextStyles::default().main;
            let (view, hit) = ui.allocate_exact_size(
                vec2(ui.available_width(), style.line_height_for(ui)),
                Sense::hover(),
            );
            let visible = hit.interact_rect;
            let interactive = ui.is_enabled() && visible.is_positive();
            if interactive {
                self.horizontal_children.push(visible);
            }
            self.pager
                .set_layout_direction(ui.layout().prefer_right_to_left(), false);
            self.page = self.pager.update(
                ui.ctx(),
                self.page,
                count,
                view,
                interactive.then_some(miuix::PagerGesture::CrossAxis),
                false,
            );
            // Keep the row aligned with currentPage even when a flick and
            // release arrived together and reduced motion snaps immediately.
            if self.pager.position().round() as usize != selected {
                ui.ctx().request_repaint();
            }
            if !visible.is_positive() {
                return;
            }
            let color = miuix::Colors::of(ui).on_background;
            let painter = ui.painter_at(view);
            for (page, offset) in self.pager.visible_pages(count) {
                let rect = view.translate(vec2(view.width() * offset, 0.));
                if !rect.intersects(visible) {
                    continue;
                }
                let text = format!("Content of {}", TABS[page]);
                let info = ui.interact(rect.intersect(visible), hit.id.with(page), Sense::hover());
                info.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::Label, interactive, &text)
                });
                let galley = style.layout_galley(ui, &text, color, view.width());
                let at = rect.min + style.galley_offset(ui, &galley);
                miuix::typography::paint_galley(&painter, at, galley, color);
            }
        });
    }
}
