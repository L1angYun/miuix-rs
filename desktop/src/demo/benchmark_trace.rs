// SPDX-License-Identifier: GPL-3.0-only

//! Deterministic inputs for the two opt-in desktop benchmark traces.

use crate::{Gallery, Result};
use egui::{Context, Event, Id, Key, Modifiers, MouseWheelUnit, PointerButton, RawInput, vec2};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Trace {
    Licenses,
    Search,
}

// Numeric CSV values shared with tools/benchmark.py.
#[repr(u8)]
#[derive(Clone, Copy)]
pub(crate) enum Action {
    Coast,
    Down,
    Up,
    End,
    Home,
    Type,
    Aim,
    Press,
    Clear,
}

impl Trace {
    pub(crate) fn prepare(
        args: &[String],
        count: usize,
        ctx: &Context,
        gallery: &mut Gallery,
    ) -> Result<Option<Self>> {
        let mut names = args.iter().filter_map(|arg| arg.strip_prefix("--trace="));
        let Some(name) = names.next() else {
            return Ok(None);
        };
        if names.next().is_some()
            || args
                .iter()
                .any(|arg| arg == "--scroll" || arg.starts_with("--route="))
        {
            return Err("Specify one benchmark trace without --scroll or --route".into());
        }
        let demo = gallery
            .demo
            .as_mut()
            .ok_or("Traces require the main demo")?;
        match name {
            "licenses-a11y" if demo.page == 4 && demo.settings.sub == 3 && count.is_multiple_of(120) => {
                ctx.options_mut(|options| options.screen_reader = true);
                Ok(Some(Self::Licenses))
            }
            "icon-clear" if demo.page == 1 && demo.settings.glass_top && count.is_multiple_of(12) => {
                // Open through the same action as the app bar before warmup.
                demo.catalog.toggle_search();
                Ok(Some(Self::Search))
            }
            _ => Err("Expected --trace=licenses-a11y --page=7 (120-frame cycles) or --trace=icon-clear --page=1 (12-frame cycles)".into()),
        }
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Licenses => "licenses-a11y",
            Self::Search => "icon-clear",
        }
    }

    pub(crate) fn input(self, ctx: &Context, raw: &mut RawInput, frame: usize) -> Result<Action> {
        let action = match self {
            Self::Licenses => match frame % 120 {
                0..=23 => Action::Down,
                60..=83 => Action::Up,
                step @ (24 | 84) => {
                    let key = if step == 24 { Key::End } else { Key::Home };
                    raw.events.extend([true, false].map(|pressed| Event::Key {
                        key,
                        pressed,
                        physical_key: None,
                        repeat: false,
                        modifiers: Modifiers::NONE,
                    }));
                    if step == 24 {
                        Action::End
                    } else {
                        Action::Home
                    }
                }
                _ => Action::Coast,
            },
            Self::Search => match frame % 12 {
                step @ (0 | 4 | 5 | 6) => {
                    let text = match step {
                        0 => "S",
                        4 => "e",
                        5 => "arch",
                        _ => "__",
                    };
                    raw.events.push(Event::Text(text.into()));
                    Action::Type
                }
                1 | 2 => Action::Down,
                3 => Action::Up,
                step @ 7..=9 => {
                    // Target the previous pass's real clear button at any DPI.
                    let id = Id::new(("miuix_search", "icon.search")).with("clear");
                    let pos = ctx
                        .read_response(id)
                        .filter(|r| r.enabled() && r.interact_rect.is_positive())
                        .ok_or("Icon search clear button is unavailable")?
                        .interact_rect
                        .center();
                    if step == 7 {
                        raw.events.push(Event::PointerMoved(pos));
                        Action::Aim
                    } else {
                        raw.events.push(Event::PointerButton {
                            pos,
                            button: PointerButton::Primary,
                            pressed: step == 8,
                            modifiers: Modifiers::NONE,
                        });
                        if step == 8 {
                            Action::Press
                        } else {
                            Action::Clear
                        }
                    }
                }
                _ => Action::Coast,
            },
        };
        if matches!(action, Action::Down | Action::Up) {
            let center = raw
                .screen_rect
                .ok_or("Missing benchmark viewport")?
                .center();
            raw.events.push(Event::PointerMoved(center));
            raw.events.push(Event::MouseWheel {
                unit: MouseWheelUnit::Point,
                delta: vec2(
                    0.,
                    if matches!(action, Action::Down) {
                        -96.
                    } else {
                        96.
                    },
                ),
                modifiers: Modifiers::NONE,
            });
        }
        Ok(action)
    }

    pub(crate) fn verify(self, ctx: &Context, gallery: &Gallery, frame: usize) -> Result<()> {
        if self == Self::Search {
            let expected = match frame % 12 {
                0..=3 => "S",
                4 => "Se",
                5 => "Search",
                6..=8 => "Search__",
                _ => "",
            };
            let demo = gallery.demo.as_ref().ok_or("Missing benchmark demo")?;
            if !demo.catalog.icon_overlay_active() || demo.catalog.benchmark_query() != expected {
                return Err(format!("Icon search input diverged at frame {frame}").into());
            }
        } else if !ctx.options(|o| o.screen_reader) {
            return Err("Screen reader mode changed during benchmark".into());
        }
        Ok(())
    }
}
