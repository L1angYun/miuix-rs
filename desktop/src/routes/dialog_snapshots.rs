// SPDX-License-Identifier: GPL-3.0-only
//! Window dropdown dialogs. Only the long-list case uses a separate fixture.
//! The grouped case drives the actual Preferences route, including its scroll area.

use crate::{
    demo::Demo,
    events::Input,
    gallery::Gallery,
    gpu::{Gpu, Result},
};
use egui::{
    CentralPanel, Context, Event, Frame, FullOutput, MouseWheelUnit, PointerButton, Pos2, Shape,
    Theme, vec2,
};
use miuix::{Card, DropdownEntry, DropdownItem, SmallTitle, SpinnerPreference};
use std::path::Path;

const TRIGGER: &str = "WindowDropdownDialog";
const LONG_TITLE: &str =
    "Choose the default folder for downloaded photos and videos from shared albums";
const COUNT: usize = 24;

#[derive(Clone, Copy)]
struct View {
    name: &'static str,
    size: [u32; 2],
    scale: f32,
}

const VIEWS: [View; 3] = [
    View {
        name: "phone",
        size: [735, 1470],
        scale: 1.75,
    },
    View {
        name: "landscape",
        size: [840, 480],
        scale: 1.,
    },
    View {
        name: "wide",
        size: [1024, 720],
        scale: 1.,
    },
];

fn long_list(ctx: &Context, selected: &mut usize) {
    let labels = (1..=COUNT)
        .map(|n| format!("Album {n:02}"))
        .collect::<Vec<_>>();
    let items = labels
        .iter()
        .enumerate()
        .map(|(i, text)| {
            DropdownItem::new(text)
                .enabled(i != 1)
                .selected(i == *selected)
        })
        .collect::<Vec<_>>();
    let entries = [DropdownEntry::new(&items)];
    CentralPanel::default()
        .frame(
            Frame::NONE
                .inner_margin(16)
                .fill(ctx.style().visuals.panel_fill),
        )
        .show(ctx, |ui| {
            ui.add(SmallTitle::new("Dropdown Dialog"));
            Card::new().show(ui, |ui| {
                let out = SpinnerPreference::from_entries(TRIGGER, &entries)
                    .summary(&labels[*selected])
                    .show_value(false)
                    .window(true)
                    .dialog("Done")
                    .dialog_title(LONG_TITLE)
                    .collapse_on_selection(false)
                    .show(ui);
                if let Some((0, index)) = out.activated {
                    *selected = index;
                }
            });
        });
}

struct Sample {
    ctx: Context,
    gallery: Gallery,
    view: View,
    input: Input,
    output: FullOutput,
    theme: Theme,
    time: f64,
    window: bool,
    long: bool,
    selected: usize,
}

impl Sample {
    fn new(view: View, theme: Theme, long: bool) -> Result<Self> {
        let ctx = Context::default();
        let dark = theme == Theme::Dark;
        let mut gallery = Gallery::new(&ctx, dark);
        if !long {
            let mut demo = Demo::new(0, dark, false);
            demo.routes.open("Preferences")?;
            gallery.demo = Some(demo);
        }
        let mut sample = Self {
            ctx,
            gallery,
            view,
            theme,
            long,
            selected: 0,
            input: Input::default(),
            output: FullOutput::default(),
            time: 0.,
            window: false,
        };
        sample.frame(0., vec![]);
        if let Some(demo) = sample.gallery.demo.as_mut() {
            let routes = &mut demo.routes;
            let id = routes.display.current_id().ok_or("No Preferences route")?;
            routes
                .pages
                .get_mut(&id)
                .ok_or("No Preferences page")?
                .examples
                .preferences_end = true;
        }
        sample.wait(4);
        Ok(sample)
    }

    fn frame(&mut self, dt: f64, events: Vec<Event>) {
        self.time += dt;
        let mut input = self.input.take(self.view.size, self.view.scale, self.time);
        input.system_theme = Some(self.theme);
        input.events = events;
        let output = self.ctx.run(input, |ctx| {
            if self.long {
                long_list(ctx, &mut self.selected);
            } else {
                self.gallery.show(ctx);
            }
        });
        self.window = miuix::take_window_popup(&self.ctx);
        self.output.append(output);
    }

    fn wait(&mut self, frames: usize) {
        for _ in 0..frames {
            self.frame(1. / 30., vec![]);
        }
    }

    fn label(&self, name: &str) -> Result<Pos2> {
        self.output
            .shapes
            .iter()
            .rev()
            .find_map(|s| {
                let Shape::Text(text) = &s.shape else {
                    return None;
                };
                let pos = text.visual_bounding_rect().center();
                (text.galley.text() == name
                    && s.clip_rect.contains(pos)
                    && self.ctx.screen_rect().contains(pos))
                .then_some(pos)
            })
            .ok_or_else(|| {
                format!(
                    "{} at {:.3}s: missing visible label {name:?}",
                    self.view.name, self.time
                )
                .into()
            })
    }

    fn click(&mut self, pos: Pos2) {
        let button = |pressed| Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Default::default(),
        };
        // A pointer teleport and press in the same pass can feed the full
        // travel distance to the scroll area's drag recognizer.
        self.frame(0.016, vec![Event::PointerMoved(pos)]);
        self.frame(0.025, vec![button(true)]);
        self.frame(0.035, vec![button(false)]);
    }

    fn scroll(&mut self, pos: Pos2, y: f32) {
        self.frame(
            0.02,
            vec![
                Event::PointerMoved(pos),
                Event::MouseWheel {
                    unit: MouseWheelUnit::Point,
                    delta: vec2(0., y),
                    modifiers: Default::default(),
                },
            ],
        );
        self.wait(14);
    }

    fn expect_window(&self, expected: bool) -> Result<()> {
        if self.window != expected {
            return Err(format!(
                "{} at {:.3}s: expected window request {expected}",
                self.view.name, self.time
            )
            .into());
        }
        Ok(())
    }

    fn choose(&mut self) -> Result<()> {
        let (label, pos) = if self.long {
            let disabled = self.label("Album 02")?;
            self.click(disabled);
            self.expect_window(true)?;
            if self.selected != 0 {
                return Err("Disabled dialog row changed the selection".into());
            }
            self.scroll(disabled, -2200.);
            ("Album 24", self.label("Album 24")?)
        } else {
            self.click(self.label("Date")?);
            self.expect_window(true)?;
            if self.label("Descending").is_err() {
                self.scroll(self.label("Date")?, -300.);
            }
            ("Descending", self.label("Descending")?)
        };
        self.click(pos);
        if self.long && self.selected != COUNT - 1 {
            return Err("Last album did not receive its click".into());
        }
        self.expect_window(true)?;
        self.frame(1. / 30., vec![Event::PointerGone]);
        self.wait(6);
        let selected = self.label(label)?;
        if selected.distance(pos) > 3. {
            return Err(format!("Target {label} shifted from {pos:?} to {selected:?}").into());
        }
        Ok(())
    }

    fn open(&mut self) -> Result<()> {
        self.expect_window(false)?;
        let screen = self.ctx.screen_rect();
        // In landscape the trigger can be painted underneath the pinned
        // header. Bring it into the list's interactive area before clicking.
        if !self.long && !self.label(TRIGGER).is_ok_and(|p| p.y >= screen.top() + 64.) {
            self.scroll(screen.center(), screen.height() * 0.5);
        }
        self.click(self.label(TRIGGER)?);
        self.expect_window(true)
    }

    fn capture(&mut self, gpu: &mut Gpu, folder: &Path, prefix: &str) -> Result<()> {
        let save = |sample: &mut Self, gpu: &mut Gpu, phase: &str| -> Result<()> {
            sample.expect_window(phase != "restored")?;
            let path = folder.join(format!("{prefix}-{phase}.png"));
            gpu.snapshot(
                &path,
                sample.view.size,
                &sample.ctx,
                std::mem::take(&mut sample.output),
            )
        };
        self.open()?;
        self.frame(1. / 30., vec![Event::PointerGone]);
        save(self, gpu, "enter")?;
        self.wait(3);
        save(self, gpu, "mid")?;
        self.wait(18);

        let done = self.label("Done")?;
        let screen = self.ctx.screen_rect();
        if (done.x - screen.center().x).abs() > 3. {
            return Err(format!("{prefix}: Done is off center at {done:?}").into());
        }
        if !self.long && self.view.name == "wide" {
            let title = self.label("Sort and order")?;
            let middle = (title.y + done.y) * 0.5;
            if (middle - screen.center().y).abs() > 24. {
                return Err(format!("{prefix}: wide dialog is off center at y={middle}").into());
            }
        }
        save(self, gpu, "open")?;
        self.wait(1);
        self.choose()?;
        let done = self.label("Done")?;
        save(self, gpu, "selected")?;
        self.click(done);
        self.frame(1. / 30., vec![Event::PointerGone]);
        self.wait(1);
        save(self, gpu, "exit")?;
        self.wait(20);
        self.expect_window(false)?;
        self.label(TRIGGER)?;
        let summary = if self.long {
            "Album 24"
        } else {
            "Date · Descending · select, then Done"
        };
        self.label(summary)?;
        if self.label("Done").is_ok() {
            return Err(format!("{prefix}: Done remained visible after dismissal").into());
        }
        save(self, gpu, "restored")
    }
}

pub(crate) fn capture(folder: &Path) -> Result<()> {
    std::fs::create_dir_all(folder)?;
    let mut gpu = pollster::block_on(Gpu::new(None))?;
    for (name, theme) in [("light", Theme::Light), ("dark", Theme::Dark)] {
        for view in VIEWS {
            for (kind, long) in [("grouped", false), ("long", true)] {
                let prefix = format!("{name}-{}-{kind}", view.name);
                let mut sample = Sample::new(view, theme, long)?;
                sample
                    .capture(&mut gpu, folder, &prefix)
                    .map_err(|err| format!("{prefix}: {err}"))?;
            }
        }
    }
    Ok(())
}

#[test]
fn preferences_scroll_exposes_the_window_dialog_trigger_in_each_viewport() -> Result<()> {
    for view in VIEWS {
        let mut sample = Sample::new(view, Theme::Light, false)?;
        sample.open()?;
        sample.wait(22);
        sample.choose()?;
        sample.click(sample.label("Done")?);
        sample.wait(22);
        sample.expect_window(false)?;
        sample.label("Date · Descending · select, then Done")?;
    }
    Ok(())
}
