// SPDX-License-Identifier: GPL-3.0-only
//! Drive the Preferences page through the same input, paint, and GPU paths as
//! the desktop application. A native window request is checked on each sample.

use crate::{
    demo::Demo,
    events::Input,
    gallery::Gallery,
    gpu::{Gpu, Result},
};
use egui::{Context, Event, FullOutput, Id, PointerButton, Popup, Pos2, Theme, pos2};
use miuix::typography::MeshLabels;
use std::path::Path;

const SIZE: [u32; 2] = [735, 1470];
const DENSITY: f32 = 1.75;

struct Sample {
    ctx: Context,
    gallery: Gallery,
    input: Input,
    output: FullOutput,
    labels: MeshLabels,
    theme: Theme,
    time: f64,
    window: bool,
}

impl Sample {
    fn new(ctx: Context, dark: bool) -> Result<Self> {
        let mut gallery = Gallery::new(&ctx, dark);
        let mut demo = Demo::new(0, dark, false);
        demo.routes.open("Preferences")?;
        gallery.demo = Some(demo);
        let mut sample = Self {
            ctx,
            gallery,
            input: Input::default(),
            output: FullOutput::default(),
            labels: MeshLabels::default(),
            theme: if dark { Theme::Dark } else { Theme::Light },
            time: 0.,
            window: false,
        };
        sample.frame(0., vec![]);
        let routes = &mut sample.gallery.demo.as_mut().unwrap().routes;
        let id = routes
            .display
            .current_id()
            .ok_or("Missing Preferences route")?;
        routes
            .pages
            .get_mut(&id)
            .ok_or("Missing Preferences page")?
            .examples
            .get_or_insert_default()
            .preferences_end = true;
        for _ in 0..4 {
            sample.frame(0.04, vec![]);
        }
        Ok(sample)
    }

    fn frame(&mut self, dt: f64, events: Vec<Event>) {
        self.time += dt;
        let mut raw = self.input.take(SIZE, DENSITY, self.time);
        raw.system_theme = Some(self.theme);
        raw.events = events;
        let (output, labels) =
            MeshLabels::capture(|| self.ctx.run(raw, |ctx| self.gallery.show(ctx)));
        self.labels = labels;
        self.window = miuix::take_window_popup(&self.ctx);
        self.output.append(output);
    }

    fn click(&mut self, pos: Pos2) {
        let button = |pressed| Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Default::default(),
        };
        self.frame(0.03, vec![Event::PointerMoved(pos), button(true)]);
        self.frame(0.04, vec![button(false)]);
    }

    fn label(&self, name: &str) -> Result<Pos2> {
        super::snapshots::targets(&self.output, &self.labels, name)
            .next()
            .ok_or_else(|| format!("Menu label {name:?} missing at {:.3}s", self.time).into())
    }

    fn open(&mut self, title: &str) -> Result<Id> {
        let y = self.label(title)?.y + 10.;
        let pos = pos2(self.ctx.screen_rect().right() - 48., y);
        self.click(pos);
        let trigger = self
            .ctx
            .interaction_snapshot(|i| i.clicked)
            .and_then(|id| self.ctx.read_response(id))
            .ok_or_else(|| format!("Missed More for {title} at {pos:?}"))?;
        let popup = Popup::default_response_id(&trigger);
        if !Popup::is_id_open(&self.ctx, popup) {
            return Err(format!("Click on {title} did not open a popup at {pos:?}").into());
        }
        Ok(popup)
    }

    fn item(&self, menu: Id, index: usize, label: &str) -> Result<Pos2> {
        let row = self
            .ctx
            .read_response(menu.with((0usize, index)))
            .ok_or_else(|| format!("No menu target for {label}"))?;
        if !row.enabled() || !row.rect.contains(self.label(label)?) {
            return Err(format!("Menu label and target differ for {label}").into());
        }
        Ok(row.rect.center())
    }

    fn expect_window(&self, expected: bool) -> Result<()> {
        if self.window != expected {
            return Err(format!("Expected window request {expected} at {:.3}s", self.time).into());
        }
        Ok(())
    }
}

pub(crate) fn capture(folder: &Path) -> Result<()> {
    std::fs::create_dir_all(folder)?;
    let mut gpu = pollster::block_on(Gpu::new(None))?;
    for (theme, dark) in [("light", false), ("dark", true)] {
        for (host, window) in [("Overlay", false), ("Window", true)] {
            for (kind, cascading) in [("Icon", false), ("Cascading", true)] {
                let mut sample = Sample::new(gpu.context(), dark)?;
                let title = format!("{host} {kind} Menu");
                let prefix = format!("{theme}-{host}-{kind}").to_lowercase();
                let mut save = |sample: &mut Sample, phase: &str| -> Result<()> {
                    let file = folder.join(format!("{prefix}-{phase}.png"));
                    gpu.snapshot(&file, SIZE, &sample.ctx, std::mem::take(&mut sample.output))
                };
                sample.expect_window(false)?;
                let popup = sample.open(&title)?;
                sample.frame(0.095, vec![Event::PointerGone]);
                sample.expect_window(window)?;
                save(&mut sample, "enter")?;
                sample.frame(0.65, vec![]);
                sample.expect_window(window)?;
                let list = if cascading {
                    let sort = sample.item(popup, 0, "Sort by")?;
                    save(&mut sample, "primary")?;
                    sample.click(sort);
                    sample.frame(0.11, vec![Event::PointerGone]);
                    sample.expect_window(window)?;
                    save(&mut sample, "morph")?;
                    sample.frame(0.75, vec![]);
                    sample.expect_window(window)?;
                    popup.with("children")
                } else {
                    popup
                };
                let newest = sample.item(list, 1, "Newest")?;
                sample.label("Size (disabled)")?;
                save(&mut sample, if cascading { "secondary" } else { "primary" })?;
                sample.click(newest);
                if Popup::is_any_open(&sample.ctx) {
                    return Err(format!("{title} did not close on selection").into());
                }
                sample.frame(0.05, vec![Event::PointerGone]);
                sample.expect_window(window)?;
                save(&mut sample, "exit")?;
                sample.frame(0.4, vec![]);
                sample.expect_window(false)?;
                sample.label(&title)?;
                if cascading && window {
                    save(&mut sample, "restored")?;
                }
            }
        }
    }
    Ok(())
}

#[test]
fn preferences_end_collapses_the_route_title_and_home_expands_it_again() -> Result<()> {
    use egui::Key;
    use miuix::GlassTopAppBar;

    let title = |sample: &Sample| -> Result<Pos2> {
        let pos = sample.label("Preferences")?;
        assert_eq!(
            super::snapshots::targets(&sample.output, &sample.labels, "Preferences").count(),
            1,
            "both title layers remained visible at {:.3}s",
            sample.time
        );
        Ok(pos)
    };
    let mut sample = Sample::new(Context::default(), false)?;
    sample.frame(0.65, vec![]);
    sample.label("Window Cascading Menu")?;
    let compact = title(&sample)?;
    let row = GlassTopAppBar::MIN_TOP_INSET + GlassTopAppBar::BUTTON_SIZE;
    assert!(
        compact.y < row,
        "large title over the menu rows at {compact:?}"
    );

    // The one-shot menu request and the user's End key must reach the
    // same position. Home restores both the first row and the large title.
    for key in [Key::Home, Key::End] {
        let events = [true, false].map(|pressed| Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
        sample.frame(0.03, events.into());
        // The first layout after the jump flips compact visibility. Its
        // next frame establishes the spring origin before time can elapse.
        sample.frame(0.04, vec![]);
        sample.frame(0.04, vec![]);
        sample.frame(0.65, vec![]);
        let title = title(&sample)?;
        if key == Key::Home {
            assert!(title.y > row && title.y < sample.label("SwitchPreference")?.y);
        } else {
            sample.label("Window Cascading Menu")?;
            assert!((title.y - compact.y).abs() < 1.);
        }
    }
    Ok(())
}

#[test]
fn preferences_scroll_exposes_both_hosts_and_both_menu_triggers() -> Result<()> {
    for (host, window) in [("Overlay", false), ("Window", true)] {
        for kind in ["Icon", "Cascading"] {
            let mut sample = Sample::new(Context::default(), false)?;
            sample.open(&format!("{host} {kind} Menu"))?;
            sample.frame(0.095, vec![Event::PointerGone]);
            sample.expect_window(window)?;
        }
    }
    Ok(())
}
