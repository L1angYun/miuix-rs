// SPDX-License-Identifier: GPL-3.0-only
//! A replay-only equivalent of LazyColumn's IndexForKey / ScrollToIndex.
//! Observe the real catalog layout. Never focus an editor or set its value.

use crate::gpu::Result;
use std::cell::Cell;

#[derive(Clone, Copy)]
enum Target {
    Measure(&'static str, Option<f32>),
    Positioned(f32),
}

thread_local! {
    // The gallery and its replay both run synchronously on one thread.
    // An ordinary frame does not allocate or write anything here.
    static HOME: Cell<Option<Target>> = const { Cell::new(None) };
}

pub(crate) fn observe(name: &str, ui: &egui::Ui, gap: f32) {
    if let Some(Target::Measure(key, _)) = HOME.get()
        && key == name
    {
        // The content frame starts at SearchBar, after the top bar's
        // content padding. The previous lazy item owns the inter-item gap.
        let distance = ui.next_widget_position().y + gap - ui.min_rect().top();
        HOME.set(Some(Target::Measure(key, Some(distance))));
    }
}

pub(crate) fn offset() -> Option<f32> {
    match HOME.get() {
        Some(Target::Positioned(y)) => Some(y),
        _ => None,
    }
}

pub(super) struct HomeSection;

impl HomeSection {
    pub(super) fn measure(key: &'static str) -> Self {
        assert!(HOME.get().is_none(), "Nested Home replay");
        HOME.set(Some(Target::Measure(key, None)));
        Self
    }

    pub(super) fn scroll(&self) -> Result<()> {
        let Some(Target::Measure(_, Some(y))) = HOME.get() else {
            return Err("Missing Home section during replay".into());
        };
        if !y.is_finite() || y < 0. {
            return Err("Invalid Home section bounds".into());
        }
        HOME.set(Some(Target::Positioned(y)));
        Ok(())
    }
}

impl Drop for HomeSection {
    fn drop(&mut self) {
        HOME.set(None);
    }
}
