// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from IconPage.kt's page-local SnackbarHost (Apache-2.0).

use std::collections::HashMap;

use egui::Ui;
use miuix::{Snackbar, SnackbarHostState};

#[derive(Default)]
struct Page {
    host: SnackbarHostState,
    shown: bool,
}

/// Keep the outgoing and incoming pages independent during a swipe.
#[derive(Default)]
pub(super) struct PageFeedback {
    pages: HashMap<(usize, usize), Page>,
}

impl super::Demo {
    pub(crate) fn link_feedback(&mut self, message: &str) {
        self.feedback
            .push((self.page, self.settings.sub), message.to_owned());
    }
}

impl PageFeedback {
    fn push(&mut self, key: (usize, usize), message: String) -> &mut Page {
        let slot = self.pages.entry(key).or_default();
        // Repeated copies replace the newest message, including copies
        // of the same name. The old entry retains its own exit motion.
        if let Some(previous) = slot.host.newest() {
            slot.host.dismiss(previous);
        }
        slot.host.enqueue(Snackbar::new(message));
        slot
    }

    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        page: usize,
        sub: usize,
        bottom: f32,
        message: Option<String>,
    ) {
        let key = (page, sub);
        let slot = if let Some(message) = message {
            self.push(key, message)
        } else if let Some(slot) = self.pages.get_mut(&key) {
            slot
        } else {
            return;
        };
        let mut bounds = ui.max_rect();
        bounds.max.y -= bottom.max(0.);
        slot.host.show_in_ui(ui, bounds);
        slot.shown = true;
    }

    /// Drop a page's host once it leaves the pager, even if no other
    /// message was created. Revisiting that page starts with a fresh host.
    pub(super) fn finish_frame(&mut self) {
        self.pages
            .retain(|_, page| std::mem::take(&mut page.shown) && !page.host.is_empty());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{
        CentralPanel, Context, Frame, FullOutput, Id, RawInput, Rect, Shape, UiBuilder, pos2, vec2,
    };

    #[derive(Default)]
    struct Scene {
        ctx: Context,
        feedback: PageFeedback,
        time: f64,
        rows: HashMap<(usize, usize), (Rect, Rect)>,
    }

    impl Scene {
        fn frame(
            &mut self,
            dt: f64,
            bottom: f32,
            pages: &[(usize, usize, f32, Option<&str>)],
        ) -> FullOutput {
            self.time += dt;
            let view = Rect::from_min_size(pos2(80., 30.), vec2(400., 600.));
            self.ctx.clone().run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(560., 660.))),
                    time: Some(self.time),
                    ..Default::default()
                },
                |ctx| {
                    self.rows.clear();
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        for &(page, sub, x, message) in pages {
                            let key = (page, sub);
                            let bounds = view.translate(vec2(x, 0.));
                            let mut panel =
                                ui.new_child(UiBuilder::new().id_salt(key).max_rect(bounds));
                            panel.shrink_clip_rect(bounds.intersect(view));
                            self.feedback.show(
                                &mut panel,
                                page,
                                sub,
                                bottom,
                                message.map(str::to_owned),
                            );
                            if let Some(id) = self.newest(key)
                                && let Some(hit) = ctx.read_response(id.with("message"))
                            {
                                assert_eq!(hit.layer_id, panel.layer_id());
                                self.rows.insert(key, (hit.rect, hit.interact_rect));
                            }
                        }
                        self.feedback.finish_frame();
                    });
                },
            )
        }

        fn newest(&self, key: (usize, usize)) -> Option<Id> {
            self.feedback.pages.get(&key)?.host.newest()
        }
    }

    #[test]
    fn copying_the_same_name_replaces_the_latest_entry_and_restarts_short_timeout() {
        let mut scene = Scene::default();
        scene.ctx.style_mut(|s| s.animation_time = 0.);
        let copy = (1, 0, 0., Some("Copied \"Alarm\""));
        scene.frame(0., 75., &[copy]);
        let first = scene.newest((1, 0)).unwrap();
        scene.frame(3.8, 75., &[copy]);
        let latest = scene.newest((1, 0)).unwrap();
        assert_ne!(first, latest);
        let idle = (1, 0, 0., None);
        scene.frame(0.25, 75., &[idle]);
        assert_eq!(scene.feedback.pages[&(1, 0)].host.oldest(), Some(latest));
        scene.frame(3.74, 75., &[idle]);
        assert_eq!(scene.newest((1, 0)), Some(latest));
        scene.frame(0.02, 75., &[idle]);
        assert!(scene.feedback.pages.is_empty());
    }

    #[test]
    fn adjacent_pages_slide_independently_above_the_actual_navigation_inset() {
        let mut scene = Scene::default();
        scene.ctx.style_mut(|s| s.animation_time = 0.);
        scene.frame(0., 74., &[(1, 0, 0., Some("Copied \"Alarm\""))]);
        let (full, visible) = scene.rows[&(1, 0)];
        assert_eq!(visible, full);
        assert_eq!(full.width(), 376.);
        assert_eq!(full.bottom(), 630. - 74. - 12.);
        scene.frame(
            0.02,
            74.,
            &[(1, 0, -160., None), (2, 0, 240., Some("Copied color"))],
        );
        for (page, x, left, right) in [(1, -160., 80., 308.), (2, 240., 332., 480.)] {
            let (row, hit) = scene.rows[&(page, 0)];
            assert_eq!(row, full.translate(vec2(x, 0.)));
            assert_eq!((hit.left(), hit.right()), (left, right));
        }
        let next = scene.frame(0.02, 0., &[(2, 0, 0., None)]);
        assert!(!next.shapes.iter().any(|s| matches!(&s.shape,
            Shape::Text(t) if t.galley.text().contains("Alarm"))));
        assert_eq!(scene.rows[&(2, 0)].0.bottom(), 630. - 12.);
        assert_eq!(scene.feedback.pages.len(), 1);
        scene.frame(0.02, 74., &[(1, 0, 0., None)]);
        assert!(scene.feedback.pages.is_empty());
        assert!(scene.rows.is_empty());
    }

    #[test]
    fn failed_copy_replaces_the_previous_frame_confirmation_on_the_license_page() {
        let mut scene = Scene::default();
        scene.ctx.style_mut(|s| s.animation_time = 0.);
        let key = (4, 3);
        scene.frame(0., 0., &[(4, 3, 0., Some("Copied link to crate"))]);
        let success = scene.newest(key).unwrap();
        let failure = "Could not copy the link.";
        scene.feedback.push(key, failure.into());
        assert_ne!(scene.newest(key), Some(success));
        let next = scene.frame(0.02, 0., &[(4, 3, 0., None)]);
        assert!(next.shapes.iter().any(|s| matches!(&s.shape,
            Shape::Text(t) if t.galley.text() == failure)));
        scene.frame(0.02, 0., &[(4, 2, 0., None)]);
        assert!(scene.feedback.pages.is_empty());
    }

    #[test]
    fn scale_feedback_belongs_to_theme_settings_even_during_its_exit() {
        let mut scene = Scene::default();
        scene.frame(0., 0., &[(4, 1, 0., Some("Global scale 115%"))]);
        scene.frame(0.5, 0., &[(4, 1, 0., None)]);
        scene.frame(0.02, 0., &[(4, 1, 0., Some("Global scale 125%"))]);
        let transition = scene.frame(0.05, 0., &[(4, 1, 0., None)]);
        assert_eq!(
            transition
                .shapes
                .iter()
                .filter(|s| matches!(&s.shape,
            Shape::Text(t) if t.galley.text().starts_with("Global scale")))
                .count(),
            2
        );
        assert_eq!(
            scene.feedback.pages[&(4, 1)].host.oldest(),
            scene.newest((4, 1))
        );
        let root = scene.frame(0.01, 90., &[(4, 0, 0., None)]);
        assert!(scene.feedback.pages.is_empty());
        assert!(!root.shapes.iter().any(|s| matches!(&s.shape,
            Shape::Text(t) if t.galley.text().starts_with("Global scale"))));
    }
}
