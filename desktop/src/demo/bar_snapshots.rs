// SPDX-License-Identifier: GPL-3.0-only
//! Exercise the demo bars, pager and GPU path at 60 Hz or an explicit replay clock.
//! Paging uses pointer events. Visibility tests change the same settings
//! as the switches and selectors on the Settings page.

use super::Demo;
use crate::{
    SnapshotViewport,
    events::Input,
    gallery::Gallery,
    gpu::{Gpu, Result},
};
use egui::{Context, Event, FullOutput, PointerButton, Theme, pos2};
use std::path::Path;
mod replay;
pub(crate) mod section;
pub(crate) use replay::{replay, replay_controls, replay_touch, replay_wheel_clock};

struct Scene {
    ctx: Context,
    gallery: Gallery,
    input: Input,
    theme: Theme,
    frame: usize,
    output: FullOutput,
}

impl Scene {
    fn new(dark: bool, kind: &str) -> Result<Self> {
        Self::with_insets(dark, kind, true)
    }

    fn with_insets(dark: bool, kind: &str, readme: bool) -> Result<Self> {
        let ctx = Context::default();
        let mut gallery = Gallery::new(&ctx, dark);
        let mut demo = Demo::new(0, dark, readme);
        demo.navigation(kind, false)?;
        gallery.demo = Some(demo);
        Ok(Self {
            ctx,
            gallery,
            input: Input::default(),
            theme: if dark { Theme::Dark } else { Theme::Light },
            frame: 0,
            output: FullOutput::default(),
        })
    }

    fn advance(&mut self, events: Vec<Event>) {
        self.advance_at(events, self.frame as f64 / 60.);
    }

    fn advance_at(&mut self, events: Vec<Event>, time: f64) {
        let SnapshotViewport { size, density } = SnapshotViewport::README;
        let mut input = self.input.take(size, density, time);
        input.system_theme = Some(self.theme);
        input.events = events;
        self.output
            .append(self.ctx.run(input, |ctx| self.gallery.show(ctx)));
        self.frame += 1;
    }

    fn at(&self, target: usize, settled: bool) -> Result<()> {
        let demo = self.gallery.demo.as_ref().unwrap();
        let pos = demo.pager.position();
        if demo.page != target || (settled && (pos - target as f32).abs() > 0.001) {
            return Err(format!(
                "frame {} expected page {target}, selected {} pager {pos}",
                self.frame, demo.page
            )
            .into());
        }
        Ok(())
    }

    fn pointer(&mut self, index: usize, pressed: bool) {
        let SnapshotViewport {
            size: [w, h],
            density,
        } = SnapshotViewport::README;
        let s = &self.gallery.demo.as_ref().unwrap().settings;
        let w = w as f32 / density;
        let h = h as f32 / density;
        let (pitch, bottom) = if s.floating {
            let stride = if s.glass { (w - 48.) / 5. } else { 60. };
            (stride, h - 50. / density - 27.)
        } else {
            (w / 5., h - 32.)
        };
        let pos = pos2(0.5 * w + (index as f32 - 2.) * pitch, bottom);
        let event = Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Default::default(),
        };
        self.advance(vec![Event::PointerMoved(pos), event]);
    }

    fn run(&mut self, mut save: impl FnMut(&mut Self, &str) -> Result<()>) -> Result<()> {
        for _ in 0..4 {
            self.advance(vec![]);
        }
        self.at(0, true)?;
        save(self, "idle")?;
        self.pointer(1, true);
        for _ in 0..5 {
            self.advance(vec![]);
        }
        self.at(0, true)?;
        save(self, "press")?;
        self.pointer(1, false);
        self.at(1, false)?;
        save(self, "release")?;
        for i in 1..=60 {
            self.advance(if i == 1 {
                vec![Event::PointerGone]
            } else {
                vec![]
            });
            if i == 5 || i == 12 {
                let pos = self.gallery.demo.as_ref().unwrap().pager.position();
                if !(pos > 0. && pos < 1.) {
                    return Err(format!("Pager skipped in-flight frame {i} at {pos}").into());
                }
                save(self, if i == 5 { "early" } else { "middle" })?;
            }
        }
        self.at(1, true)?;
        save(self, "settled")?;
        self.pointer(0, true);
        self.pointer(0, false);
        for i in 1..=60 {
            self.advance(if i == 1 {
                vec![Event::PointerGone]
            } else {
                vec![]
            });
        }
        self.at(0, true)?;
        save(self, "restored")
    }
}

impl Scene {
    /// Capture actual Settings changes through the same scaffold used for
    /// clicks. Every column returns to its initial style and selection.
    fn visibility(
        &mut self,
        kind: &str,
        mut save: impl FnMut(&mut Self, &str) -> Result<()>,
    ) -> Result<()> {
        let mut advance = |scene: &mut Scene, frames: usize, stage: &str| -> Result<()> {
            for _ in 0..frames {
                scene.advance(vec![]);
            }
            scene.at(0, true)?;
            save(scene, stage)
        };
        advance(self, 4, "idle")?;
        self.gallery.demo.as_mut().unwrap().settings.nav = false;
        advance(self, 4, "closing")?;
        advance(self, 3, "fading")?;
        advance(self, 30, "hidden")?;
        self.gallery.demo.as_mut().unwrap().settings.nav = true;
        advance(self, 7, "opening")?;
        advance(self, 30, "shown")?;
        let other = if kind == "docked" { "glass" } else { "docked" };
        self.gallery
            .demo
            .as_mut()
            .unwrap()
            .navigation(other, false)?;
        advance(self, 7, "changing")?;
        advance(self, 30, "changed")?;
        self.gallery
            .demo
            .as_mut()
            .unwrap()
            .navigation(kind, false)?;
        advance(self, 7, "returning")?;
        advance(self, 30, "restored")
    }
}

pub(crate) fn capture(folder: &Path, visibility: bool) -> Result<()> {
    std::fs::create_dir_all(folder)?;
    let mut gpu = pollster::block_on(Gpu::new(None))?;
    for (theme, dark) in [("light", false), ("dark", true)] {
        for kind in ["glass", "original", "docked"] {
            let mut scene = Scene::new(dark, kind)?;
            gpu.generation.install(&scene.ctx);
            let save = |scene: &mut Scene, stage: &str| {
                gpu.snapshot(
                    &folder.join(format!("{theme}-{kind}-{stage}.png")),
                    SnapshotViewport::README.size,
                    &scene.ctx,
                    std::mem::take(&mut scene.output),
                )
            };
            if visibility {
                scene.visibility(kind, save)?;
            } else {
                scene.run(save)?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_bars_switch_by_click_reach_intermediate_frames_and_return_home() {
        for kind in ["glass", "original", "docked"] {
            let mut scene = Scene::new(false, kind).unwrap();
            let mut checkpoints = vec![];
            scene
                .run(|scene, stage| {
                    checkpoints.push(stage.to_owned());
                    assert!(!scene.output.shapes.is_empty());
                    scene.output = FullOutput::default();
                    Ok(())
                })
                .unwrap_or_else(|err| panic!("{kind}: {err}"));
            assert_eq!(
                checkpoints,
                [
                    "idle", "press", "release", "early", "middle", "settled", "restored"
                ]
            );
        }
    }
}
