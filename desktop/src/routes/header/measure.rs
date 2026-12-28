// SPDX-License-Identifier: GPL-3.0-only
//! Keep the scroll range while a header stays on screen. The actual title is
//! still laid out by TopAppBar, including its current controls and alignment.

use egui::{
    Id, Ui,
    cache::CacheTrait,
    epaint::{TextureAtlas, mutex::Mutex},
};
use miuix::typography::{TextStyle, TextStyles, uses_platform_metrics};
use std::sync::{Arc, Weak};

#[derive(PartialEq)]
struct Inputs {
    content: Id,
    width: f32,
    scale: f32,
    inset: f32,
    title: f32,
    large: f32,
    subtitle: Option<TextStyle>,
    platform: bool,
}

struct Entry {
    inputs: Inputs,
    heights: (f32, f32),
    used: bool,
}

// A single viewport normally has just one entry, or two during a page slide.
// Don't retain a Galley, title text or font data after leaving a page.
#[derive(Default)]
struct Measurements {
    atlas: Weak<Mutex<TextureAtlas>>,
    entries: Vec<Entry>,
}

impl CacheTrait for Measurements {
    fn update(&mut self) {
        self.entries
            .retain_mut(|entry| std::mem::take(&mut entry.used));
    }

    fn len(&self) -> usize {
        self.entries.len()
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

pub(super) fn cached(
    ui: &Ui,
    title: &str,
    subtitle: &str,
    inset: f32,
    glass: bool,
    wide: bool,
    measure: impl FnOnce() -> (f32, f32),
) -> (f32, f32) {
    let styles = TextStyles::of(ui);
    let inputs = Inputs {
        content: Id::new((
            title,
            subtitle,
            glass,
            wide,
            ui.layout().prefer_right_to_left(),
        )),
        width: ui.available_width(),
        scale: ui.pixels_per_point(),
        inset,
        title: styles.title3.font_size,
        large: styles.title1.font_size,
        subtitle: (!subtitle.is_empty()).then_some(styles.body2),
        platform: uses_platform_metrics(ui),
    };
    let atlas = ui.fonts(|fonts| fonts.texture_atlas());
    let hit = ui.memory_mut(|memory| {
        let cache = memory.caches.cache::<Measurements>();
        // set_fonts replaces the atlas even if the family names are unchanged.
        if !std::ptr::eq(cache.atlas.as_ptr(), Arc::as_ptr(&atlas)) {
            cache.atlas = Arc::downgrade(&atlas);
            cache.entries.clear();
        }
        let entry = cache.entries.iter_mut().find(|e| e.inputs == inputs)?;
        entry.used = true;
        Some(entry.heights)
    });
    if let Some(heights) = hit {
        return heights;
    }
    // Measuring text also accesses Context memory, so do it outside the lock.
    let heights = measure();
    ui.memory_mut(|memory| {
        memory.caches.cache::<Measurements>().entries.push(Entry {
            inputs,
            heights,
            used: true,
        });
    });
    heights
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{CentralPanel, Context, RawInput};
    use std::cell::Cell;

    #[test]
    fn dimensions_survive_scroll_but_follow_width_text_scale_fonts_and_eviction() {
        let ctx = Context::default();
        let calls = Cell::new(0);
        let sample = |width, scale, title: &str, size| {
            let mut input = RawInput::default();
            input
                .viewports
                .get_mut(&input.viewport_id)
                .unwrap()
                .native_pixels_per_point = Some(scale);
            let _ = ctx.run(input, |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let styles = TextStyles {
                        title1: TextStyle::new(size),
                        ..Default::default()
                    };
                    styles.scope(ui, |ui| {
                        ui.set_width(width);
                        for _ in 0..2 {
                            let result = cached(ui, title, "", 8., true, false, || {
                                calls.set(calls.get() + 1);
                                (64., size)
                            });
                            assert_eq!(result, (64., size));
                        }
                    });
                });
            });
            calls.get()
        };
        assert_eq!(sample(420., 1., "Title", 32.), 1);
        assert_eq!(sample(420., 1., "Title", 32.), 1);
        assert_eq!(sample(230., 1., "Title", 32.), 2);
        assert_eq!(sample(230., 1., "Long heading", 32.), 3);
        assert_eq!(sample(230., 1., "Long heading", 44.), 4);
        assert_eq!(sample(230., 1.75, "Long heading", 44.), 5);
        let mut fonts = egui::FontDefinitions::default();
        fonts.families.insert(
            miuix::typography::FontWeight::Normal.family(),
            fonts.families[&egui::FontFamily::Proportional].clone(),
        );
        ctx.set_fonts(fonts);
        assert_eq!(sample(230., 1.75, "Long heading", 44.), 6);
        miuix::typography::set_platform_metrics(&ctx, true);
        assert_eq!(sample(230., 1.75, "Long heading", 44.), 7);
        let _ = ctx.run(Default::default(), |_| {});
        ctx.memory_mut(|memory| assert_eq!(memory.caches.cache::<Measurements>().len(), 0));
    }
}
