// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

use super::Settings;
use egui::{
    CentralPanel, Color32, Context, Event, Frame, FullOutput, Key, Modifiers, OutputCommand,
    PointerButton, Pos2, RawInput, Rect, ScrollArea, Shape, Vec2, pos2, vec2,
};

struct Page {
    ctx: Context,
    settings: Settings,
    output: FullOutput,
    size: Vec2,
    offset: f32,
    range: f32,
    viewport_top: f32,
    density: f32,
}

impl Page {
    fn new(size: Vec2) -> Self {
        let ctx = Context::default();
        miuix::Palette::LIGHT.apply(&ctx);
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut settings = Settings::new(false);
        settings.set_about_inset(44.);
        settings.sub = 2;
        let mut page = Self {
            settings,
            ctx,
            size,
            output: FullOutput::default(),
            offset: 0.,
            range: 0.,
            viewport_top: 0.,
            density: 1.,
        };
        page.settle();
        page
    }

    fn frame(&mut self, events: Vec<Event>) {
        let mut raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            time: Some(self.ctx.cumulative_frame_nr() as f64 / 20.),
            events,
            ..Default::default()
        };
        raw.viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .native_pixels_per_point = Some(self.density);
        self.output = self.ctx.run(raw, |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                let mut bounds = ui.max_rect();
                bounds.min.y += self.viewport_top;
                let mut host = ui.new_child(egui::UiBuilder::new().max_rect(bounds));
                host.shrink_clip_rect(bounds);
                let list = ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .vertical_scroll_offset(self.offset)
                    .show(&mut host, |ui| self.settings.show(ui));
                self.range = list.content_size.y - list.inner_rect.height();
                self.offset = list.state.offset.y;
            });
        });
    }

    fn settle(&mut self) {
        for _ in 0..4 {
            self.frame(vec![]);
        }
    }

    fn label(&self, value: &str) -> Option<&egui::epaint::TextShape> {
        self.output.shapes.iter().find_map(|clip| {
            if let Shape::Text(t) = &clip.shape
                && t.galley.text() == value
                && clip.clip_rect.intersects(t.visual_bounding_rect())
            {
                Some(t)
            } else {
                None
            }
        })
    }

    fn center(&self, value: &str) -> Pos2 {
        self.label(value)
            .unwrap_or_else(|| panic!("missing {value}"))
            .visual_bounding_rect()
            .center()
    }

    fn logo(&self) -> Option<Rect> {
        let texture = self
            .ctx
            .data(|d| d.get_temp::<egui::TextureHandle>(egui::Id::new("about.launcher")))?
            .id();
        self.output
            .shapes
            .iter()
            .find_map(|clip| match &clip.shape {
                Shape::Mesh(m) if m.texture_id == texture => Some(m.calc_bounds()),
                _ => None,
            })
    }

    fn click(&mut self, at: Pos2) {
        self.frame(vec![Event::PointerMoved(at)]);
        for pressed in [true, false] {
            self.frame(vec![Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
        }
    }

    fn key(&mut self, key: Key) {
        for pressed in [true, false] {
            self.frame(vec![Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Modifiers::NONE,
            }]);
        }
        self.settle();
    }
}

#[test]
fn about_tall_window_uses_measured_spacer_and_fixed_staggered_logo() {
    let mut page = Page::new(vec2(420., 1440.));
    let logo = page.logo().unwrap();
    let first = page.center("View Source");
    let version = concat!("v", env!("CARGO_PKG_VERSION"));
    let name = page.center("Miuix for Rust");
    assert!(logo.center().y < name.y && name.y < page.center(version).y);
    assert!((logo.center().x - name.x).abs() < 2.);
    assert!(page.range > 350. && page.range < 410., "{}", page.range);
    assert!(page.label("About").is_none());
    let range = page.range;
    page.offset = range * 0.25;
    page.settle();
    assert_eq!(page.logo(), Some(logo));
    assert!(page.label(version).is_none());
    assert!(page.label("Miuix for Rust").is_some());
    page.offset = range * 0.46;
    page.settle();
    assert!(page.label("About").is_some());
    assert!(page.label("Miuix for Rust").is_none());
    assert!(page.logo().unwrap().width() < logo.width());
    page.offset = range;
    page.settle();
    assert!(
        page.logo().is_none(),
        "unexpected mesh {:?} at offset {range}, current range {}, first row {:?}",
        page.logo(),
        page.range,
        page.center("View Source")
    );
    // AdaptiveTopAppBar(expandable = false) places actions halfway through
    // the 52 dp row. Its 4 dp bottom padding sits entirely below that row.
    let first_center = 44. + 52. + 4. + 56. * 0.5;
    assert!((page.center("View Source").y - first_center).abs() < 1.);
    assert!((first.y - page.center("View Source").y - range).abs() < 1.);
    page.offset = 0.;
    page.settings.set_about_inset(0.);
    page.settle();
    assert!((logo.center().y - page.logo().unwrap().center().y - 44.).abs() < 0.1);
    assert!((page.range - range).abs() < 0.1);
}

#[test]
fn about_inset_scroll_view_follows_its_own_offset_at_fractional_density() {
    let mut page = Page::new(vec2(720., 1563.) / 1.75);
    page.density = 1.75;
    page.settle();
    let logo = page.logo().unwrap();
    let name = page.center("Miuix for Rust");
    let range = page.range;
    page.viewport_top = 24.;
    page.settle();
    assert!((page.range - range).abs() < 0.1);
    assert!((page.logo().unwrap().center().y - logo.center().y - page.viewport_top).abs() < 0.1);
    assert!((page.center("Miuix for Rust").y - name.y - page.viewport_top).abs() < 0.1);
    page.offset = range * 0.44;
    page.settle();
    assert!(page.label("About").is_none());
    page.offset = range * 0.46;
    page.settle();
    assert!(page.label("About").is_some());
    page.offset = range;
    page.settle();
    let bar = page.center("About");
    assert!((bar.y - (page.viewport_top + 44. + 26.)).abs() < 2.);
    assert!(page.logo().is_none());
    assert!(page.center("View Source").y > bar.y + 52.);
}

#[test]
fn about_wrapped_name_and_header_wheel_do_not_open_the_sheet() {
    let mut page = Page::new(vec2(200., 900.));
    let name = page.label("Miuix for Rust").unwrap();
    assert!(name.galley.rows.len() > 1);
    assert!(
        name.visual_bounding_rect().bottom()
            < page.center(concat!("v", env!("CARGO_PKG_VERSION"))).y
    );
    let pointer = page.logo().unwrap().center();
    page.frame(vec![
        Event::PointerMoved(pointer),
        Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(0., -240.),
            modifiers: Modifiers::NONE,
        },
    ]);
    page.settle();
    assert!(page.offset > 0.);
    assert!(!page.settings.about_state.sheet);
}

#[test]
fn about_logo_opens_effect_controls_and_back_closes_only_the_sheet() {
    let mut page = Page::new(vec2(420., 860.));
    page.click(page.logo().unwrap().center());
    page.settle();
    assert!(page.settings.about_state.sheet);
    page.center("Background Effect");
    page.click(page.center("Dynamic Background"));
    page.settle();
    assert!(!page.settings.about_state.dynamic);
    page.click(page.center("Full Screen Background"));
    page.settle();
    assert!(!page.settings.about_state.full);
    page.click(page.center("Effect Variant"));
    page.settle();
    page.click(page.center("OS2"));
    page.settle();
    assert_eq!(page.settings.about_state.variant, 0);
    page.key(Key::BrowserBack);
    assert!(!page.settings.about_state.sheet);
    assert_eq!(page.settings.sub, 2);
    page.click(page.center("Third Party Licenses"));
    assert_eq!(page.settings.sub, 3);
    page.settle();
    page.settings.back();
    page.settle();
    assert_eq!(page.settings.sub, 2);
    assert_eq!(page.settings.about_state.variant, 0);
    assert!(!page.settings.about_state.dynamic);
}

#[test]
fn about_back_dismisses_the_variant_picker_before_the_sheet() {
    let mut page = Page::new(vec2(420., 860.));
    page.click(page.logo().unwrap().center());
    page.settle();
    for mouse in [false, true] {
        page.click(page.center("Effect Variant"));
        page.settle();
        assert!(egui::Popup::is_any_open(&page.ctx));
        if mouse {
            for pressed in [true, false] {
                page.frame(vec![Event::PointerButton {
                    pos: pos2(24., 12.),
                    button: PointerButton::Extra1,
                    pressed,
                    modifiers: Modifiers::NONE,
                }]);
            }
            page.settle();
        } else {
            page.key(Key::BrowserBack);
        }
        assert!(!egui::Popup::is_any_open(&page.ctx));
        assert!(page.settings.about_state.sheet);
        assert_eq!(page.settings.about_state.variant, 1);
    }
}

#[test]
fn holding_back_after_dismissing_the_picker_keeps_the_effect_sheet_open() {
    let mut page = Page::new(vec2(420., 860.));
    page.click(page.logo().unwrap().center());
    page.settle();
    page.click(page.center("Effect Variant"));
    page.settle();
    assert!(egui::Popup::is_any_open(&page.ctx));
    let back = |pressed| Event::Key {
        key: Key::BrowserBack,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    page.frame(vec![back(true)]);
    assert!(!egui::Popup::is_any_open(&page.ctx));
    // egui marks further presses as repeats until a release arrives.
    page.frame(vec![back(true)]);
    assert!(page.settings.about_state.sheet);
    page.frame(vec![back(false)]);
    page.key(Key::BrowserBack);
    assert!(!page.settings.about_state.sheet);
    assert_eq!(page.settings.sub, 2);
}

#[test]
fn about_links_use_the_rust_project_and_gpl_viewer() {
    let mut page = Page::new(vec2(410., 860.));
    for (name, url) in [
        ("View Source", super::REPOSITORY),
        ("Join Group", "https://t.me/YuKongA13579"),
    ] {
        page.click(page.center(name));
        assert!(matches!(page.output.platform_output.commands.as_slice(),
            [OutputCommand::OpenUrl(target)] if target.url == url));
    }
    page.center("GPL-3.0-only");
    page.click(page.center("License"));
    page.settle();
    page.center("GNU GPL v3.0");
    page.key(Key::BrowserBack);
    assert!(!page.settings.license);
    assert_eq!(page.settings.sub, 2);
    page.click(pos2(36., 135.));
    page.settle();
    assert!(page.settings.about_state.sheet);
    page.key(Key::Escape);
    assert!(!page.settings.about_state.sheet);
}

#[test]
fn about_title_uses_the_live_background_and_themed_fallback() {
    let mut page = Page::new(vec2(410., 860.));
    let ink = |page: &Page| -> Vec<Color32> {
        page.label("Miuix for Rust")
            .unwrap()
            .galley
            .rows
            .iter()
            .flat_map(|r| r.visuals.mesh.vertices.iter().map(|v| v.color))
            .collect()
    };
    let original = ink(&page);
    assert!(original.windows(2).any(|p| p[0] != p[1]));
    page.settings.about_state.variant = 0;
    page.settle();
    assert_ne!(ink(&page), original);
    page.settings.blur = false;
    page.settle();
    assert!(
        ink(&page)
            .iter()
            .all(|c| *c == miuix::Palette::LIGHT.on_background)
    );
}
