// Copyright 2025-2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from the Apache-2.0 example/shared/.../MainPage.kt.

//! The two Home toolbar actions share their selections across bar styles.
//! The menus own their hit maps, focus, submenu paths, animations and scroll.

use egui::{Align, Layout, Response, Ui, emath::GuiRounding, vec2};
use miuix::{
    DropdownEntry, DropdownItem, GlassIconButton, GlassIconDropdownMenu, IconCascadingDropdownMenu,
    IconDropdownMenu, Palette, Symbol,
};

pub(crate) struct Options {
    sort: usize,
    view: usize,
    filter: usize,
    collapse: bool,
    single: usize,
    multi: [bool; 3],
}

impl Default for Options {
    fn default() -> Self {
        Self {
            sort: 0,
            view: 0,
            filter: 0,
            collapse: true,
            single: 0,
            multi: [false, true, true],
        }
    }
}

fn pair(labels: [&'static str; 2], selected: usize) -> [DropdownItem<'static>; 2] {
    std::array::from_fn(|i| DropdownItem::new(labels[i]).selected(selected == i))
}

#[derive(Clone, Copy)]
enum Style {
    Overlay,
    Glass { blur: bool },
}

fn glass_menu<'a>(
    ui: &Ui,
    symbol: Symbol,
    label: &'static str,
    entries: &'a [DropdownEntry<'a>],
    blur: bool,
) -> GlassIconDropdownMenu<'a> {
    // A nested button inherits the bar's floating material and backdrop.
    // The end slot is packed in the direction opposite to the page.
    let button = GlassIconButton::new(symbol, label)
        .icon_size(28.)
        .content_color(Palette::of(ui).on_surface);
    let menu = GlassIconDropdownMenu::from_button(button, entries)
        .right_to_left(!ui.layout().prefer_right_to_left());
    if blur {
        // The submenu inherits this surface. Capture each panel in draw
        // order so the child samples the dimmed parent, including its rows.
        menu.surface(miuix::GlassSurface::new().backdrop_texture(crate::gpu::OVERLAY_GLASS))
    } else {
        menu
    }
}

impl Options {
    pub(crate) fn glass(&mut self, actions: &mut Ui, blur: bool) -> [Response; 2] {
        let style = Style::Glass { blur };
        let more = self.more(actions, style);
        let tune = self.tune(actions, style);
        [tune, more]
    }

    pub(crate) fn classic(&mut self, actions: &mut Ui) -> [Response; 2] {
        // TopAppBar lays out end actions from the outer edge inwards. Place
        // both buttons in page order so OverlayListPopup resolves End correctly.
        let layout = if actions.layout().prefer_right_to_left() {
            Layout::left_to_right(Align::Center)
        } else {
            Layout::right_to_left(Align::Center)
        };
        let side = 40.0_f32.round_to_pixels(actions.pixels_per_point());
        let gap = 8.;
        actions
            .allocate_ui_with_layout(vec2(2. * side + gap, side), layout, |ui| {
                ui.spacing_mut().item_spacing.x = gap;
                let tune = self.tune(ui, Style::Overlay);
                let more = self.more(ui, Style::Overlay);
                [tune, more]
            })
            .inner
    }

    fn tune(&mut self, ui: &mut Ui, style: Style) -> Response {
        let sort = pair(["Sort by capture date", "Sort by date added"], self.sort);
        let view = pair(["Group by date", "Compact"], self.view);
        let filter = pair(["All items", "Camera album"], self.filter);
        let actions = [
            DropdownItem::new("Collapse On Selection").selected(self.collapse),
            DropdownItem::new("View mode").children(&view),
            DropdownItem::new("Filter").children(&filter),
        ];
        let entries = [DropdownEntry::new(&sort), DropdownEntry::new(&actions)];
        // Compose passes the old collapse flag to the current selection.
        let (trigger, activated) = match style {
            Style::Overlay => {
                let result = IconCascadingDropdownMenu::new(Symbol::Tune, &entries)
                    .content_description("Tune")
                    .collapse_on_selection(self.collapse)
                    .show(ui);
                (result.response, result.activated)
            }
            Style::Glass { blur } => {
                let mut child = None;
                let result = glass_menu(ui, Symbol::Tune, "Tune", &entries, blur)
                    .collapse_on_selection(self.collapse)
                    .on_child_click(|(group, parent, index)| {
                        child = Some((group, parent, Some(index)))
                    })
                    .show(ui);
                let hit = result.activated.map(|(group, index)| (group, index, None));
                (result.response, child.or(hit))
            }
        };
        match activated {
            Some((0, index, None)) => self.sort = index,
            Some((1, 0, None)) => self.collapse = !self.collapse,
            Some((1, 1, Some(index))) => self.view = index,
            Some((1, 2, Some(index))) => self.filter = index,
            _ => {}
        }
        trigger.on_hover_text("Options")
    }

    fn more(&mut self, ui: &mut Ui, style: Style) -> Response {
        let single = pair(["Selection 1", "Selection 2"], self.single);
        let labels = [
            "Multi selection 1",
            "Multi selection 2",
            "Multi selection 3",
        ];
        let multi: [_; 3] =
            std::array::from_fn(|i| DropdownItem::new(labels[i]).selected(self.multi[i]));
        let entries = [DropdownEntry::new(&single), DropdownEntry::new(&multi)];
        let result = match style {
            Style::Overlay => IconDropdownMenu::new(Symbol::More, &entries)
                .content_description("More")
                .collapse_on_selection(false)
                .show(ui),
            Style::Glass { blur } => glass_menu(ui, Symbol::More, "More", &entries, blur)
                .collapse_on_selection(false)
                .show(ui),
        };
        match result.activated {
            Some((0, index)) => self.single = index,
            Some((1, index)) => self.multi[index] = !self.multi[index],
            _ => {}
        }
        result.response.on_hover_text("More")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{
        CentralPanel, Context, Event, Frame, FullOutput, Key, Modifiers, PointerButton, Popup,
        Pos2, RawInput, Rect, Shape, Vec2,
    };
    use miuix::{GlassTopAppBar, TopAppBar};

    struct Scene {
        ctx: Context,
        options: Options,
        glass: bool,
        blur: bool,
        buttons: [Pos2; 2],
        size: Vec2,
    }

    impl Scene {
        fn new(glass: bool) -> Self {
            let ctx = Context::default();
            ctx.style_mut(|s| s.animation_time = 0.);
            let mut scene = Self {
                ctx,
                glass,
                blur: false,
                options: Options::default(),
                buttons: [Pos2::ZERO; 2],
                size: vec2(440., 680.),
            };
            scene.frame(vec![]);
            scene.frame(vec![]);
            scene
        }

        fn frame(&mut self, events: Vec<Event>) -> FullOutput {
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
                events,
                ..Default::default()
            };
            self.ctx.run(raw, |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    if self.glass {
                        let bar = crate::routes::header::glass_material(
                            GlassTopAppBar::new("Home"),
                            self.blur,
                        );
                        bar.show(
                            ui,
                            |_| {},
                            |slot| {
                                self.buttons =
                                    self.options.glass(slot, self.blur).map(|r| r.rect.center());
                            },
                        );
                    } else {
                        TopAppBar::new("Home").show(
                            ui,
                            |_| {},
                            |slot| {
                                self.buttons = self.options.classic(slot).map(|r| r.rect.center());
                            },
                        );
                    }
                });
            })
        }

        fn click(&mut self, pos: Pos2) {
            for pressed in [true, false] {
                self.frame(vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ]);
            }
            self.frame(vec![]);
            self.frame(vec![]);
        }

        fn open(&mut self, more: bool) {
            self.click(self.buttons[usize::from(more)]);
            assert!(Popup::is_any_open(&self.ctx));
        }

        fn label(&mut self, label: &str) -> Pos2 {
            self.frame(vec![])
                .shapes
                .iter()
                .rev()
                .find_map(|entry| {
                    let Shape::Text(text) = &entry.shape else {
                        return None;
                    };
                    let center = text.pos + text.galley.rect.center().to_vec2();
                    (text.galley.text() == label && entry.clip_rect.contains(center))
                        .then_some(center)
                })
                .unwrap_or_else(|| panic!("missing {label} in glass={}", self.glass))
        }

        fn choose(&mut self, label: &str) {
            let at = self.label(label);
            self.click(at);
        }

        fn back(&mut self) {
            self.frame(
                [true, false]
                    .map(|pressed| Event::Key {
                        key: Key::BrowserBack,
                        physical_key: None,
                        modifiers: Modifiers::NONE,
                        repeat: false,
                        pressed,
                    })
                    .into(),
            );
            self.frame(vec![]);
            self.frame(vec![]);
        }
    }

    #[test]
    fn glass_home_samples_each_popup_after_the_previous_content() {
        use crate::gpu::OVERLAY_GLASS;
        use egui::epaint::Primitive;

        fn visit(shape: &Shape, order: &mut Vec<&'static str>) {
            match shape {
                Shape::Vec(parts) => {
                    for part in parts {
                        visit(part, order);
                    }
                }
                Shape::Mesh(mesh) if mesh.texture_id == OVERLAY_GLASS => order.push("panel"),
                Shape::Text(text) => match text.galley.text() {
                    "Sort by capture date" => order.push("tune"),
                    "Compact" => order.push("view"),
                    "Selection 1" => order.push("more"),
                    _ => {}
                },
                _ => {}
            }
        }

        fn draws(scene: &mut Scene) -> Vec<&'static str> {
            let output = scene.frame(vec![]);
            let mut order = Vec::new();
            for item in &output.shapes {
                visit(&item.shape, &mut order);
            }
            // The GPU needs a distinct draw for each capture after batching.
            let jobs = scene.ctx.tessellate(output.shapes, output.pixels_per_point);
            let count = |texture| {
                jobs.iter()
                    .filter(|job| {
                        matches!(&job.primitive, Primitive::Mesh(mesh) if mesh.texture_id == texture)
                    })
                    .count()
            };
            assert_eq!(
                count(OVERLAY_GLASS),
                order.iter().filter(|&&mark| mark == "panel").count()
            );
            if scene.blur && !Popup::is_any_open(&scene.ctx) {
                assert!(count(crate::demo::BACKDROP) > 0);
            }
            order
        }

        let mut scene = Scene::new(true);
        scene.blur = true;
        assert!(draws(&mut scene).is_empty());
        scene.open(false);
        assert_eq!(draws(&mut scene), ["panel", "tune"]);
        scene.choose("View mode");
        assert_eq!(draws(&mut scene), ["panel", "tune", "panel", "view"]);
        scene.back();
        assert_eq!(draws(&mut scene), ["panel", "tune"]);
        scene.back();
        scene.open(true);
        assert_eq!(draws(&mut scene), ["panel", "more"]);
        scene.blur = false;
        assert_eq!(draws(&mut scene), ["more"]);
    }

    #[test]
    fn opening_tune_with_a_pointer_does_not_add_keyboard_focus_to_the_hover() {
        let mut scene = Scene::new(true);
        scene.open(false);
        let first = scene.label("Sort by capture date");
        let focused = |ctx: &Context| {
            ctx.memory(|m| m.focused())
                .and_then(|id| ctx.read_response(id))
                .is_some_and(|r| {
                    r.layer_id.order == egui::Order::Foreground && r.rect.contains(first)
                })
        };
        assert!(!focused(&scene.ctx));
        let press = |key| {
            [true, false]
                .map(|pressed| Event::Key {
                    key,
                    physical_key: None,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                    pressed,
                })
                .into()
        };
        scene.frame(press(Key::ArrowDown));
        scene.frame(vec![]);
        assert!(focused(&scene.ctx));
        scene.frame(press(Key::Escape));
        scene.frame(vec![]);
        assert!(!Popup::is_any_open(&scene.ctx));
        scene.open(false);
        assert!(!focused(&scene.ctx));
    }

    #[test]
    fn more_keeps_independent_selections_until_outside_click() {
        for glass in [false, true] {
            let mut s = Scene::new(glass);
            s.open(true);
            assert_eq!(s.options.multi, [false, true, true]);
            s.choose("Selection 2");
            s.choose("Multi selection 1");
            s.choose("Multi selection 2");
            assert_eq!(s.options.single, 1);
            assert_eq!(s.options.multi, [true, false, true]);
            assert!(Popup::is_any_open(&s.ctx));
            s.click((s.size * 0.85).to_pos2());
            assert!(!Popup::is_any_open(&s.ctx));
        }
    }

    #[test]
    fn tune_preserves_children_and_respects_collapse_setting() {
        for glass in [false, true] {
            let mut s = Scene::new(glass);
            s.open(false);
            s.choose("View mode");
            s.choose("Compact");
            assert_eq!(s.options.view, 1);
            assert!(!Popup::is_any_open(&s.ctx));
            s.open(false);
            s.choose("Collapse On Selection");
            assert!(!s.options.collapse && !Popup::is_any_open(&s.ctx));
            s.open(false);
            s.choose("Sort by date added");
            assert_eq!(s.options.sort, 1);
            s.choose("Filter");
            s.choose("Camera album");
            assert_eq!(s.options.filter, 1);
            assert!(Popup::is_any_open(&s.ctx));
            s.choose("Filter");
            s.choose("Sort by capture date");
            assert_eq!((s.options.view, s.options.sort), (1, 0));
        }
    }

    #[test]
    fn resize_keeps_the_active_menu_at_its_trigger_and_back_pops_one_level() {
        for glass in [false, true] {
            let mut s = Scene::new(glass);
            s.open(false);
            let before = s.label("View mode") - s.buttons[0];
            s.size.x *= 1.5;
            s.frame(vec![]);
            s.frame(vec![]);
            let after = s.label("View mode") - s.buttons[0];
            assert!((after - before).length() <= 1.);
            s.choose("View mode");
            s.back();
            assert!(Popup::is_any_open(&s.ctx));
            s.choose("Filter");
            s.choose("Camera album");
            assert_eq!(s.options.filter, 1);
            assert!(!Popup::is_any_open(&s.ctx));
            s.open(true);
            s.back();
            assert!(!Popup::is_any_open(&s.ctx));
        }
    }
}
