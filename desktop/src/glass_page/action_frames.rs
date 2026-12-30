// SPDX-License-Identifier: GPL-3.0-only
//! Replay GlassPage with pointer input and sample the actual transformed
//! backdrop meshes. The recorder never sets selection, visibility or progress.

use super::{Effects, GLASS, GlassPage};
use crate::{
    SnapshotViewport,
    events::Input,
    gallery::Gallery,
    gpu::{Gpu, Result},
};
use egui::{
    CentralPanel, Context, Event, Frame, FullOutput, PointerButton, Pos2, Rect, Shape, Theme, Vec2,
    pos2,
};
use miuix::Palette;
use std::{io::Write, path::Path};

const VIEW: SnapshotViewport = SnapshotViewport::README;

#[derive(Clone, Copy, Debug)]
struct Bounds {
    bar: Rect,
    action: Option<Rect>,
}

impl Bounds {
    fn measure(output: &FullOutput) -> Result<Self> {
        // GlassSurface emits a nested shape while the capsule draws its
        // backdrop directly. Read both after the view's transforms.
        fn visit(shape: &Shape, y: f32, found: &mut Vec<Rect>) {
            match shape {
                Shape::Vec(shapes) => {
                    for shape in shapes {
                        visit(shape, y, found);
                    }
                }
                Shape::Mesh(mesh) if mesh.texture_id == GLASS => {
                    let rect = mesh.calc_bounds();
                    if rect.is_positive() && (rect.center().y - y).abs() < 2. {
                        found.push(rect);
                    }
                }
                _ => {}
            }
        }
        let mut found = Vec::new();
        let y = VIEW.size[1] as f32 / VIEW.density - 48.;
        for item in &output.shapes {
            visit(&item.shape, y, &mut found);
        }
        found.sort_by(|a, b| a.left().total_cmp(&b.left()));
        match found.as_slice() {
            [bar, ..] if found.len() <= 2 && bar.width() > 2. * bar.height() => Ok(Self {
                bar: *bar,
                action: found.get(1).copied(),
            }),
            _ => Err(format!("Unexpected bottom glass meshes: {found:?}").into()),
        }
    }

    fn tab(self, index: usize) -> Pos2 {
        pos2(
            self.bar.left() + (index as f32 + 0.5) * self.bar.width() / 4.,
            self.bar.center().y,
        )
    }

    // Physical bounds include the antialiased fringe.
    fn widths(self) -> (u32, u32) {
        let width = |r: Rect| (r.width() * VIEW.density).round() as u32;
        (width(self.bar), self.action.map_or(0, width))
    }
}

struct Scene {
    ctx: Context,
    input: Input,
    theme: Theme,
    page: GlassPage,
    effects: Effects,
    frame: usize,
    output: FullOutput,
}

impl Scene {
    fn new(dark: bool) -> Self {
        let ctx = Context::default();
        // Installs the gallery's fonts, popup renderer, palette and timing.
        Gallery::new(&ctx, dark);
        Self {
            ctx,
            input: Input::default(),
            theme: if dark { Theme::Dark } else { Theme::Light },
            page: GlassPage::default(),
            effects: Effects::default(),
            frame: 0,
            output: FullOutput::default(),
        }
    }

    fn advance(&mut self, events: Vec<Event>) {
        let mut input = self
            .input
            .take(VIEW.size, VIEW.density, self.frame as f64 / 60.);
        input.events = events;
        input.system_theme = Some(self.theme);
        self.output.append(self.ctx.run(input, |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                ui.painter()
                    .rect_filled(ui.max_rect(), 0., Palette::of(ui).page_surface);
                self.page.show(ui, &mut self.effects);
            });
        }));
        self.frame += 1;
    }

    fn pointer(&mut self, pos: Pos2, pressed: bool) {
        self.advance(vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                pressed,
                button: PointerButton::Primary,
                modifiers: Default::default(),
            },
        ]);
    }

    fn check(&self, selected: usize) -> Result<Bounds> {
        if self.page.navigation != selected
            || self.page.search_button != matches!(selected, 0 | 2)
            || self.page.search
        {
            return Err(format!(
                "frame {} expected tab {selected}, got {}, button {}, search {}",
                self.frame, self.page.navigation, self.page.search_button, self.page.search
            )
            .into());
        }
        Bounds::measure(&self.output)
    }

    fn run(
        &mut self,
        mut save: impl FnMut(&mut Self, &str, Option<Bounds>) -> Result<()>,
    ) -> Result<()> {
        for _ in 0..4 {
            self.advance(vec![]);
        }
        let mut current = self.check(0)?;
        let home = current.widths();
        if home.1 == 0 {
            return Err("Missing initial search button".into());
        }
        save(self, "home", Some(current))?;
        for (target, label) in [(1, "add"), (2, "image")] {
            let pos = current.tab(target);
            self.pointer(pos, true);
            for _ in 0..3 {
                self.advance(vec![]);
            }
            let press = self.check(target - 1)?;
            save(self, &format!("{label}-press"), Some(press))?;
            self.pointer(pos, false);
            let release = self.check(target)?;
            save(self, &format!("{label}-release"), Some(release))?;
            let start = current.widths();
            let mut samples = Vec::new();
            for step in 1..=36 {
                self.advance(if step == 1 {
                    vec![Event::PointerGone]
                } else {
                    vec![]
                });
                current = self.check(target)?;
                if matches!(step, 3 | 5 | 8 | 13 | 36) {
                    samples.push(current.widths());
                    save(self, &format!("{label}-{step:02}"), Some(current))?;
                }
            }
            let end = current.widths();
            let in_flight = samples.iter().any(|&(bar, action)| {
                bar > start.0.min(end.0)
                    && bar < start.0.max(end.0)
                    && action > 0
                    && action < home.1
            });
            if !in_flight
                || (target == 1 && (end.0 <= home.0 || end.1 != 0))
                || (target == 2 && end != home)
            {
                return Err(format!("{label} skipped transition: {start:?} -> {samples:?}").into());
            }
        }
        let button = current.action.ok_or("Search did not return")?.center();
        self.pointer(button, true);
        self.pointer(button, false);
        self.advance(vec![Event::PointerGone]);
        for _ in 0..35 {
            self.advance(vec![]);
        }
        if !self.page.search || self.page.navigation != 2 {
            return Err("Restored action did not open search on Image".into());
        }
        save(self, "search", None)?;
        // Confirm the overlay's editor actually receives text after capture.
        self.advance(vec![Event::Text("Glass".into())]);
        if self.page.query != "Glass" {
            return Err("Search editor did not receive input".into());
        }
        Ok(())
    }
}

pub(crate) fn capture(folder: &Path) -> Result<()> {
    std::fs::create_dir_all(folder)?;
    let mut gpu = pollster::block_on(Gpu::new(None))?;
    let mut log = Vec::new();
    writeln!(log, "theme,stage,frame,bar_px,action_px")?;
    for (theme, dark) in [("light", false), ("dark", true)] {
        let mut sample = Scene::new(dark);
        gpu.generation.install(&sample.ctx);
        sample.run(|scene, stage, bounds| {
            let path = folder.join(format!("{theme}-{stage}.png"));
            gpu.snapshot(
                &path,
                VIEW.size,
                &scene.ctx,
                std::mem::take(&mut scene.output),
            )?;
            write!(log, "{theme},{stage},{},", scene.frame - 1)?;
            if let Some(bounds) = bounds {
                let (bar, action) = bounds.widths();
                writeln!(log, "{bar},{action}")?;
            } else {
                writeln!(log, ",")?;
            }
            Ok(())
        })?;
    }
    std::fs::write(folder.join("frames.csv"), log)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_departing_button_ignores_taps_until_it_returns() {
        let mut scene = Scene::new(false);
        for _ in 0..4 {
            scene.advance(vec![]);
        }
        let home = scene.check(0).unwrap();
        let pos = home.action.unwrap().center();
        let add = home.tab(1);
        scene.pointer(add, true);
        scene.pointer(add, false);
        scene.advance(vec![Event::PointerGone]);
        scene.advance(vec![]);
        let exiting = scene.check(1).unwrap().action.unwrap();
        assert!(exiting.contains(pos) && exiting.width() < home.action.unwrap().width());
        scene.pointer(pos, true);
        scene.pointer(pos, false);
        scene.check(1).unwrap();
        for _ in 0..36 {
            scene.advance(vec![]);
        }
        let expanded = scene.check(1).unwrap();
        assert!(expanded.action.is_none());
        let first = expanded.tab(0);
        scene.pointer(first, true);
        scene.pointer(first, false);
        for _ in 0..36 {
            scene.advance(vec![]);
        }
        assert_eq!(scene.check(0).unwrap().widths(), home.widths());
        scene.pointer(pos, true);
        scene.pointer(pos, false);
        assert!(scene.page.search);
    }

    #[test]
    fn both_themes_animate_two_widths_and_restore_an_editable_search() {
        for dark in [false, true] {
            let mut stages = Vec::new();
            Scene::new(dark)
                .run(|scene, stage, bounds| {
                    assert!(!scene.output.shapes.is_empty());
                    stages.push((stage.to_owned(), bounds.map(Bounds::widths)));
                    scene.output = FullOutput::default();
                    Ok(())
                })
                .unwrap();
            assert_eq!(stages.len(), 16);
            assert_eq!(stages[0].1, stages[14].1);
            assert_eq!(stages[7].1.unwrap().1, 0);
            assert_eq!(stages[15], ("search".to_owned(), None));
        }
    }
}
