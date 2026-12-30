// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::{GlassDropdownPopup, GlassSecondaryPopup, list_popup::ListPopup};
use egui::{
    CentralPanel, Color32, ColorImage, RawInput, Rect, Sense, TextureHandle, TextureId,
    TextureOptions, Ui, pos2, vec2,
};

#[derive(Clone, Copy, Debug)]
enum Menu {
    List,
    Dropdown,
    Secondary,
}

fn page(ctx: &Context) -> TextureHandle {
    ctx.load_texture(
        "popup page",
        ColorImage::filled([2; 2], Color32::WHITE),
        TextureOptions::LINEAR,
    )
}

fn mount(ctx: &Context, menu: Menu, salt: u32, texture: TextureId) {
    CentralPanel::default().show(ctx, |ui| {
        let rect = Rect::from_min_size(pos2(36., 42.), vec2(160., 52.));
        let anchor = ui.interact(rect, Id::new(("menu", salt)), Sense::click());
        let mut open = true;
        let content = |ui: &mut Ui| {
            let (_, rect) = ui.allocate_space(vec2(24., 24.));
            let uv = Rect::from_min_max(pos2(0., 0.), pos2(1., 1.));
            ui.painter().image(texture, rect, uv, Color32::WHITE);
        };
        let result = match menu {
            Menu::List => ListPopup::new(&anchor).open(&mut open).show(content),
            Menu::Dropdown => GlassDropdownPopup::new(&anchor)
                .open(open)
                .show_content(content),
            Menu::Secondary => GlassSecondaryPopup::new(salt, rect).show(ctx, &mut open, content),
        };
        assert!(result.is_some(), "{menu:?} did not open");
    });
}

fn retained(ctx: &Context, texture: TextureId) -> bool {
    ctx.tex_manager().read().meta(texture).is_some()
}

#[test]
fn changing_anchor_or_leaving_the_page_drops_recorded_textures_and_allows_reopening() {
    for menu in [Menu::List, Menu::Dropdown, Menu::Secondary] {
        let ctx = Context::default();
        ctx.style_mut(|style| style.animation_time = 0.);
        let mut previous = None;
        for salt in [1, 2, 1] {
            let image = page(&ctx);
            let texture = image.id();
            for _ in 0..3 {
                let _ = ctx.run(RawInput::default(), |ctx| mount(ctx, menu, salt, texture));
                if let Some(old) = previous {
                    assert!(
                        !retained(&ctx, old),
                        "{menu:?} retained the previous anchor"
                    );
                }
            }
            drop(image);
            assert!(retained(&ctx, texture), "{menu:?} lost a live recording");
            previous = Some(texture);
        }
        let _ = ctx.run(RawInput::default(), |_| {});
        assert!(
            !retained(&ctx, previous.unwrap()),
            "{menu:?} leaked its last page"
        );
    }
}

#[test]
fn a_discarded_pass_can_skip_or_be_the_only_pass_to_mount_the_menu() {
    let ctx = Context::default();
    ctx.style_mut(|style| style.animation_time = 0.);
    let image = page(&ctx);
    let id = image.id();
    for _ in 0..3 {
        let _ = ctx.run(RawInput::default(), |ctx| {
            mount(ctx, Menu::Secondary, 1, id)
        });
    }
    drop(image);
    for mounted_pass in [0, 1] {
        let out = ctx.run(RawInput::default(), |ctx| {
            assert!(retained(ctx, id));
            if ctx.current_pass_index() == mounted_pass {
                mount(ctx, Menu::Secondary, 1, id);
            }
            if ctx.current_pass_index() == 0 {
                ctx.request_discard("measure page");
            }
        });
        assert_eq!(out.platform_output.num_completed_passes, 2);
        assert!(retained(&ctx, id));
    }
    let _ = ctx.run(RawInput::default(), |_| {});
    assert!(!retained(&ctx, id));
}

#[test]
fn identical_list_anchors_keep_independent_hit_transforms_in_each_viewport() {
    let ctx = Context::default();
    ctx.style_mut(|style| style.animation_time = 0.);
    let child = ViewportId::from_hash_of("second");
    let draw = |viewport_id, back| {
        let mut input = RawInput {
            viewport_id,
            ..Default::default()
        };
        input.viewports.entry(child).or_default().parent = Some(ViewportId::ROOT);
        let mut layer = None;
        let _ = ctx.run(input, |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let anchor = ui.button("Open");
                let mut open = true;
                let menu = ListPopup::new(&anchor)
                    .open(&mut open)
                    .back_progress(back)
                    .show(|ui| ui.label("Row"))
                    .unwrap();
                layer = Some(menu.inner.layer_id);
            });
        });
        layer.unwrap()
    };
    draw(ViewportId::ROOT, 0.);
    let other = draw(child, 0.25);
    let preview = ctx.layer_transform_to_global(other).unwrap();
    let root = draw(ViewportId::ROOT, 0.5);
    assert_ne!(root, other);
    assert_eq!(ctx.layer_transform_to_global(other), Some(preview));
    let _ = ctx.run(RawInput::default(), |_| {});
    assert!(ctx.layer_transform_to_global(other).is_none());
    assert!(ctx.layer_transform_to_global(root).is_none());
}

#[test]
fn native_requests_reuse_the_pass_entry_and_only_the_final_pass_counts() {
    let ctx = Context::default();
    let key = Id::new(("miuix.window.popup", ViewportId::ROOT));
    let slots = || {
        ctx.data_mut(|data| {
            let entries = &data.get_temp_mut_or_default::<Registry>(Id::NULL).entries;
            (entries.len(), entries.capacity())
        })
    };
    for requested in [0, 1] {
        let output = ctx.run(RawInput::default(), |ctx| {
            if ctx.current_pass_index() == requested {
                crate::menus::request_window(ctx);
                crate::menus::request_window(ctx);
            }
            if ctx.current_pass_index() == 0 {
                ctx.request_discard("measure popup");
            }
        });
        assert_eq!(output.platform_output.num_completed_passes, 2);
        assert_eq!(slots().0, 1);
        assert!(ctx.data(|data| data.get_temp::<u64>(key)).is_none());
        assert_eq!(crate::take_window_popup(&ctx), requested == 1);
        assert!(!crate::take_window_popup(&ctx));
        let (len, capacity) = slots();
        assert_eq!(len, 0);
        assert!(capacity > 0);
        let _ = ctx.run(RawInput::default(), |_| {});
        assert_eq!(slots(), (0, capacity));
    }
}

#[test]
fn window_and_overlay_switches_are_local_to_the_rendered_viewport() {
    use crate::{take_window_popup, take_window_popup_for};

    let ctx = Context::default();
    ctx.style_mut(|style| style.animation_time = 0.);
    let child = ViewportId::from_hash_of("second");
    let draw = |viewport_id, window| {
        let mut input = RawInput {
            viewport_id,
            ..Default::default()
        };
        input.viewports.entry(child).or_default().parent = Some(ViewportId::ROOT);
        let _ = ctx.run(input, |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let anchor = ui.button("Menu");
                let mut open = true;
                ListPopup::new(&anchor)
                    .window(window)
                    .open(&mut open)
                    .show(|ui| ui.label("Row"))
                    .unwrap();
                assert!(open);
            });
        });
    };
    draw(ViewportId::ROOT, true);
    draw(child, true);
    assert!(take_window_popup_for(&ctx, child));
    assert!(take_window_popup(&ctx));
    assert!(!take_window_popup_for(&ctx, child));

    draw(ViewportId::ROOT, false);
    draw(child, true);
    assert!(!take_window_popup(&ctx));
    assert!(take_window_popup_for(&ctx, child));

    draw(child, false);
    draw(ViewportId::ROOT, true);
    assert!(!take_window_popup_for(&ctx, child));
    assert!(take_window_popup(&ctx));
}

#[test]
fn removing_a_viewport_releases_only_its_own_recording_and_scroll_state() {
    let ctx = Context::default();
    ctx.style_mut(|style| style.animation_time = 0.);
    let child = ViewportId::from_hash_of("second");
    let _ = ctx.run(RawInput::default(), |_| {});
    let input = |viewport_id| {
        let mut raw = RawInput {
            viewport_id,
            ..Default::default()
        };
        raw.viewports.entry(child).or_default().parent = Some(ViewportId::ROOT);
        raw
    };
    let draw = |viewport| {
        let image = page(&ctx);
        let id = image.id();
        for _ in 0..3 {
            let _ = ctx.run(input(viewport), |ctx| mount(ctx, Menu::List, 1, id));
        }
        let registry = ctx.data(|d| d.get_temp::<Registry>(Id::NULL)).unwrap();
        let entry = registry
            .entries
            .iter()
            .find(|e| e.viewport == viewport)
            .unwrap();
        (id, entry.scrolls[0].unwrap())
    };
    let (other, other_scroll) = draw(child);
    let (root, root_scroll) = draw(ViewportId::ROOT);
    assert!(retained(&ctx, other) && retained(&ctx, root));
    assert_ne!(root_scroll, other_scroll);
    let scroll = |id| egui::scroll_area::State::load(&ctx, id).is_some();
    assert!(scroll(other_scroll) && scroll(root_scroll));
    let _ = ctx.run(RawInput::default(), |ctx| mount(ctx, Menu::List, 1, root));
    assert!(!retained(&ctx, other) && !scroll(other_scroll));
    assert!(retained(&ctx, root) && scroll(root_scroll));
    let _ = ctx.run(RawInput::default(), |_| {});
    assert!(!retained(&ctx, root) && !scroll(root_scroll));
}
