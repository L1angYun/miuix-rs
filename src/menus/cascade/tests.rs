// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::{
    Symbol,
    menus::{DropdownEntry, DropdownItem, IconCascadingDropdownMenu, take_window_popup},
};
use egui::{CentralPanel, Event, Frame, PointerButton, Pos2, RawInput, pos2};

const PARENT: Index = (2, 1);
const LEAF: Index = (2, 2);

#[derive(Default)]
struct BoundMenu {
    open: bool,
    controlled: bool,
    events: std::cell::RefCell<Vec<Option<Activation>>>,
    surfaces: std::cell::Cell<usize>,
    requests: usize,
    finished: usize,
}

struct Scene {
    ctx: Context,
    time: f64,
    id: Id,
    collapse: bool,
    window: bool,
    enabled: bool,
    parent_enabled: bool,
    date_enabled: bool,
    child_count: usize,
    styles: Option<crate::typography::TextStyles>,
    back: f32,
    behind: Option<Rect>,
    behind_clicks: usize,
    bound: Option<BoundMenu>,
}

impl Scene {
    fn new() -> Self {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        Self {
            ctx,
            time: 0.,
            id: Id::NULL,
            collapse: true,
            window: false,
            enabled: true,
            parent_enabled: true,
            date_enabled: true,
            child_count: 3,
            styles: None,
            back: 0.,
            behind: None,
            behind_clicks: 0,
            bound: None,
        }
    }

    fn standalone() -> Self {
        Self {
            bound: Some(BoundMenu::default()),
            ..Self::new()
        }
    }

    fn assert_bound(&self, open: bool, requests: usize, finished: usize) {
        let menu = self.bound.as_ref().unwrap();
        assert_eq!(
            (menu.open, menu.requests, menu.finished),
            (open, requests, finished)
        );
    }

    fn frame(&mut self, events: Vec<Event>) -> CascadingDropdownResponse {
        let children = [
            DropdownItem::new("Disabled").enabled(false),
            DropdownItem::new("Date")
                .selected(true)
                .enabled(self.date_enabled),
            DropdownItem::new("Name"),
        ];
        let actions = [
            DropdownItem::new("Unavailable").enabled(false),
            DropdownItem::new("Sort by")
                .children(&children[..self.child_count])
                .enabled(self.parent_enabled)
                .selected(true),
            DropdownItem::new("Refresh"),
        ];
        let disabled = [DropdownItem::new("Managed")];
        let entries = [
            DropdownEntry::new(&[]),
            DropdownEntry::new(&disabled).enabled(false),
            DropdownEntry::new(&actions),
        ];
        self.time += 1. / 60.;
        let mut result = None;
        let mut clicked = false;
        let _ = self.ctx.run(
            RawInput {
                time: Some(self.time),
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(520., 720.))),
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    ui.add_space(40.);
                    ui.horizontal(|ui| {
                        ui.add_space(300.);
                        let mut show = |ui: &mut Ui| {
                            if let Some(menu) = &mut self.bound {
                                let anchor =
                                    ui.add_enabled(self.enabled, egui::Button::new("Actions"));
                                let popup =
                                    crate::OverlayCascadingListPopup::new(&anchor, &entries);
                                let popup = if menu.controlled {
                                    popup.visible(menu.open).surface(|painter, rect, path| {
                                        assert!(rect.is_positive() && path.len() >= 3);
                                        menu.surfaces.set(menu.surfaces.get() + 1);
                                        painter.add(Shape::convex_polygon(
                                            path.to_vec(),
                                            Color32::RED,
                                            egui::Stroke::NONE,
                                        ));
                                    })
                                } else {
                                    popup.open(&mut menu.open)
                                };
                                return popup
                                    .align(ListPopupAlign::TopEnd)
                                    .margins(vec2(4., 12.))
                                    .min_width(300.)
                                    .enable_window_dim(false)
                                    .window(self.window)
                                    .collapse_on_selection(self.collapse)
                                    .back_progress(self.back)
                                    .on_item_click(|item| menu.events.borrow_mut().push(Some(item)))
                                    .on_dismiss_request(|| {
                                        menu.events.borrow_mut().push(None);
                                        menu.requests += 1;
                                    })
                                    .on_dismiss_finished(|| menu.finished += 1)
                                    .show(ui);
                            }
                            IconCascadingDropdownMenu::new(Symbol::Settings, &entries)
                                .content_description("File actions")
                                .collapse_on_selection(self.collapse)
                                .window(self.window)
                                .enabled(self.enabled)
                                .back_progress(self.back)
                                .show(ui)
                        };
                        result = Some(match self.styles {
                            Some(styles) => styles.scope(ui, show).inner,
                            None => show(ui),
                        });
                    });
                    if let Some(rect) = self.behind {
                        let behind = ui.put(
                            rect,
                            egui::Button::new("Behind the menu").min_size(rect.size()),
                        );
                        assert!(behind.interact_rect.contains(rect.center()));
                        clicked |= behind.clicked();
                    }
                });
            },
        );
        let result = result.unwrap();
        self.behind_clicks += usize::from(clicked);
        self.id = Popup::default_response_id(&result.response);
        result
    }

    fn click(&mut self, pos: Pos2) -> CascadingDropdownResponse {
        let button = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let down = self.frame(vec![Event::PointerMoved(pos), button(true)]);
        assert_eq!(down.activated, None, "a press must wait for release");
        self.frame(vec![button(false)])
    }

    fn click_row(&mut self, id: Id) -> CascadingDropdownResponse {
        let hit = self.ctx.read_response(id).expect("row must be registered");
        assert!(hit.interact_rect.is_positive());
        self.click(hit.interact_rect.center())
    }

    fn child_id(&self, index: usize) -> Id {
        self.id.with("children").with((0_usize, index))
    }

    fn key_event(key: Key, pressed: bool) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        }
    }

    fn fast_key(&mut self, key: Key) -> CascadingDropdownResponse {
        self.frame(vec![
            Self::key_event(key, true),
            Self::key_event(key, false),
        ])
    }

    fn key(&mut self, key: Key) -> CascadingDropdownResponse {
        let down = self.frame(vec![Self::key_event(key, true)]);
        let up = self.frame(vec![Self::key_event(key, false)]);
        assert_eq!(up.activated, None, "key release must not fire twice");
        down
    }

    fn settle(&mut self) {
        // The first Area pass measures without accepting pointer input.
        self.time += 1.;
        self.frame(vec![]);
        self.frame(vec![]);
    }

    fn open(&mut self) {
        let trigger = self.frame(vec![]).response.rect.center();
        let primary = self.click(trigger);
        assert!(primary.expanded);
        assert_eq!(primary.submenu, None);
        self.settle();
    }

    fn expand(&mut self) {
        self.open();
        let expanded = self.click_row(self.id.with(PARENT));
        assert!(expanded.expanded);
        assert_eq!(expanded.activated, None);
        assert_eq!(expanded.submenu, Some(PARENT));
        self.settle();
    }
}

#[test]
fn standalone_button_anchors_both_panels_and_host_back_pops_one_at_a_time() {
    let mut s = Scene::standalone();
    s.expand();
    s.assert_bound(true, 0, 0);
    let anchor = s.frame(vec![]).response;
    let state = s
        .ctx
        .data(|d| d.get_temp::<State>(s.id.with("cascade")))
        .unwrap();
    let rect = state.primary.unwrap().rect;
    assert_eq!(rect.width(), 300.);
    assert!((rect.right() - (anchor.rect.right() - 4.)).abs() < 0.01);
    assert!((rect.top() - (anchor.rect.bottom() + 12.)).abs() < 0.01);
    assert!(state.child.unwrap().rect.width() >= rect.width());

    s.back = 0.6;
    assert_eq!(s.frame(vec![]).submenu, Some(PARENT));
    assert!(CascadingListPopup::back(&anchor));
    s.back = 0.;
    let primary = s.frame(vec![]);
    assert!(primary.expanded && primary.submenu.is_none());
    assert_eq!(s.ctx.memory(|m| m.focused()), Some(s.id.with(PARENT)));
    s.assert_bound(true, 0, 0);
    assert!(CascadingListPopup::back(&anchor));
    assert!(!s.frame(vec![]).expanded);
    s.assert_bound(false, 1, 1);
    assert_eq!(s.ctx.memory(|m| m.focused()), Some(anchor.id));
    assert!(!CascadingListPopup::back(&anchor));
}

#[test]
fn controlled_visibility_keeps_the_popup_live_until_the_caller_accepts_dismissal() {
    let mut s = Scene::standalone();
    let menu = s.bound.as_mut().unwrap();
    menu.controlled = true;
    menu.open = true;
    assert!(s.frame(vec![]).expanded);
    s.settle();
    assert_eq!(s.click_row(s.id.with(PARENT)).submenu, Some(PARENT));
    s.settle();
    s.bound.as_ref().unwrap().surfaces.set(0);
    s.frame(vec![]);
    assert!(s.bound.as_ref().unwrap().surfaces.get() >= 2);
    let chosen = s.click_row(s.child_id(2));
    assert!(chosen.expanded && chosen.submenu.is_none());
    assert_eq!(chosen.activated, Some((2, 1, Some(2))));
    assert_eq!(
        s.bound.as_ref().unwrap().events.take(),
        [chosen.activated, None]
    );
    s.assert_bound(true, 1, 0);
    assert!(s.key(Key::Escape).expanded);
    s.assert_bound(true, 2, 0);
    s.bound.as_mut().unwrap().open = false;
    assert!(!s.frame(vec![]).expanded);
    s.assert_bound(false, 2, 1);
}

#[test]
fn standalone_reopen_cancels_exit_completion_and_owner_hide_only_finishes() {
    let mut s = Scene::standalone();
    s.ctx.style_mut(|style| style.animation_time = 0.2);
    s.window = true;
    s.expand();
    let chosen = s.click_row(s.child_id(2));
    assert_eq!(chosen.activated, Some((2, 1, Some(2))));
    assert!(!chosen.expanded && chosen.response.changed());
    s.assert_bound(false, 1, 0);
    assert!(take_window_popup(&s.ctx));
    s.bound.as_mut().unwrap().open = true;
    let resumed = s.frame(vec![]);
    assert!(resumed.expanded && resumed.submenu.is_none());
    s.settle();
    s.assert_bound(true, 1, 0);
    s.bound.as_mut().unwrap().open = false;
    assert!(!s.frame(vec![]).expanded);
    s.assert_bound(false, 1, 0);
    s.settle();
    s.assert_bound(false, 1, 1);
    assert!(!take_window_popup(&s.ctx));
    assert!(!present(&chosen.response));
}

#[test]
fn standalone_persistent_choice_and_child_back_keep_the_primary_active() {
    let mut s = Scene::standalone();
    s.collapse = false;
    s.enabled = false;
    s.bound.as_mut().unwrap().open = true;
    assert!(!s.frame(vec![]).expanded);
    s.assert_bound(false, 0, 0);
    s.enabled = true;
    s.bound.as_mut().unwrap().open = true;
    assert!(s.frame(vec![]).expanded);
    s.settle();
    assert_eq!(s.key(Key::Enter).submenu, Some(PARENT));
    s.settle();
    assert_eq!(s.key(Key::Enter).activated, Some((2, 1, Some(1))));
    s.assert_bound(true, 0, 0);
    assert_eq!(s.key(Key::BrowserBack).submenu, None);
    s.assert_bound(true, 0, 0);
    assert!(!s.click(pos2(24., 690.)).expanded);
    s.assert_bound(false, 1, 1);
}

#[test]
fn leaving_the_page_releases_both_cascade_panels_and_scrolls() {
    let mut s = Scene::new();
    s.expand();
    let key = s.id.with("cascade");
    let state = s.ctx.data(|d| d.get_temp::<State>(key)).unwrap();
    let rows = [&state.primary, &state.child]
        .map(|panel| std::sync::Arc::downgrade(&panel.as_ref().unwrap().rows.shapes));
    let scrolls = [state.primary_scroll.unwrap(), state.child_scroll.unwrap()];
    drop(state);
    assert!(rows.iter().all(|rows| rows.upgrade().is_some()));
    let _ = s.ctx.run(RawInput::default(), |_| {});
    assert!(s.ctx.data(|d| d.get_temp::<State>(key)).is_none());
    assert!(rows.iter().all(|rows| rows.upgrade().is_none()));
    for id in scrolls {
        assert!(egui::scroll_area::State::load(&s.ctx, id).is_none());
    }
}

#[test]
fn expanded_child_morph_targets_the_relaid_out_primary_row() {
    use crate::typography::{TextStyle, TextStyles};
    let mut s = Scene::new();
    s.styles = Some(TextStyles::default());
    s.expand();
    let original = s.ctx.read_response(s.id.with(PARENT)).unwrap().rect;
    for (scale, body) in [(1.5, 30.), (1.25, 34.), (1., 32.)] {
        s.ctx.set_pixels_per_point(scale);
        s.styles = Some(TextStyles {
            body1: TextStyle::new(body),
            ..Default::default()
        });
        s.settle();
        let row = s.ctx.read_response(s.id.with(PARENT)).unwrap().rect;
        assert_ne!(row, original);
        let state = s
            .ctx
            .data(|d| d.get_temp::<State>(s.id.with("cascade")))
            .unwrap();
        assert_eq!(state.child_geometry.unwrap().0.anchor, row);
    }
}

#[test]
fn closing_a_submenu_then_its_parent_releases_their_scroll_states() {
    let mut scene = Scene::new();
    scene.expand();
    let state = scene
        .ctx
        .data(|d| d.get_temp::<State>(scene.id.with("cascade")))
        .unwrap();
    let primary = state.primary_scroll.unwrap();
    let child = state.child_scroll.unwrap();
    let stored = |ctx: &Context, id| egui::scroll_area::State::load(ctx, id).is_some();
    assert!(stored(&scene.ctx, primary) && stored(&scene.ctx, child));
    scene.key(Key::Escape);
    assert!(stored(&scene.ctx, primary));
    assert!(!stored(&scene.ctx, child));
    scene.key(Key::Escape);
    assert!(!stored(&scene.ctx, primary));
}

#[test]
fn stationary_primary_and_submenu_stop_requesting_frames() {
    for animate in [false, true] {
        let mut scene = Scene::new();
        if animate {
            scene.ctx.style_mut(|style| style.animation_time = 0.2);
        }
        scene.open();
        for child in [false, true] {
            if child {
                scene.click_row(scene.id.with(PARENT));
            }
            scene.frame(vec![Event::PointerGone]);
            scene.settle();
            for _ in 0..4 {
                let menu = scene.frame(vec![]);
                assert!(menu.expanded);
                assert_eq!(menu.submenu.is_some(), child);
            }
            assert!(
                !scene.ctx.has_requested_repaint(),
                "idle cascade, animated={animate}, child={child}: {:?}",
                scene.ctx.repaint_causes()
            );
        }
    }
}

#[test]
fn choosing_a_child_keeps_original_indices_and_ignores_disabled_options() {
    let mut s = Scene::new();
    s.open();
    for index in [(1_usize, 0_usize), (2, 0)] {
        let blocked = s.click_row(s.id.with(index));
        assert!(blocked.expanded && !blocked.response.changed());
        assert_eq!(blocked.activated, None);
        assert_eq!(blocked.submenu, None);
    }
    assert_eq!(s.click_row(s.id.with(PARENT)).submenu, Some(PARENT));
    s.settle();
    let blocked = s.click_row(s.child_id(0));
    assert_eq!(blocked.submenu, Some(PARENT));
    assert_eq!(blocked.activated, None);
    let chosen = s.click_row(s.child_id(2));
    assert_eq!(chosen.activated, Some((2, 1, Some(2))));
    assert!(chosen.response.changed());
    assert!(!chosen.expanded && chosen.submenu.is_none());
    assert_eq!(s.frame(vec![]).activated, None);
}

#[test]
fn header_returns_to_primary_without_firing_an_action() {
    let mut s = Scene::new();
    s.expand();
    let header = s.id.with("children").with("header");
    let primary = s.click_row(header);
    assert!(primary.expanded && !primary.response.changed());
    assert_eq!(primary.submenu, None);
    assert_eq!(primary.activated, None);
    s.settle();
    let leaf = s.click_row(s.id.with(LEAF));
    assert_eq!(leaf.activated, Some((2, 2, None)));
    assert!(leaf.response.changed() && !leaf.expanded);
}

#[test]
fn outside_taps_and_escape_close_only_the_topmost_panel() {
    for keyboard in [false, true] {
        let mut s = Scene::new();
        s.expand();
        let dismiss = |s: &mut Scene| {
            if keyboard {
                s.key(Key::Escape)
            } else {
                s.click(pos2(24., 690.))
            }
        };
        let first = dismiss(&mut s);
        assert!(first.expanded, "keyboard={keyboard}");
        assert_eq!(first.submenu, None);
        assert_eq!(first.activated, None);
        s.settle();
        let second = dismiss(&mut s);
        assert!(!second.expanded);
        assert_eq!(second.activated, None);
    }
}

#[test]
fn persistent_menu_accepts_multiple_choices_in_either_panel() {
    let mut s = Scene::new();
    s.collapse = false;
    s.expand();
    for i in [1, 2] {
        let choice = s.click_row(s.child_id(i));
        assert!(choice.expanded && choice.response.changed());
        assert_eq!(choice.activated, Some((2, 1, Some(i))));
        assert_eq!(choice.submenu, Some(PARENT));
    }
    s.click_row(s.id.with("children").with("header"));
    s.settle();
    let primary = s.click_row(s.id.with(LEAF));
    assert!(primary.expanded);
    assert_eq!(primary.activated, Some((2, 2, None)));
}

#[test]
fn removing_children_or_disabling_the_parent_drops_the_submenu() {
    for disable in [false, true] {
        let mut s = Scene::new();
        s.expand();
        if disable {
            s.parent_enabled = false;
        } else {
            s.child_count = 0;
        }
        let refreshed = s.frame(vec![]);
        assert!(refreshed.expanded);
        assert_eq!(refreshed.submenu, None);
        assert_eq!(refreshed.activated, None);
        s.enabled = false;
        let closed = s.frame(vec![]);
        assert!(!closed.expanded && !closed.response.enabled());
    }
}

#[test]
fn window_request_is_per_pass_and_consumed_once() {
    for window in [false, true] {
        let mut s = Scene::new();
        s.window = window;
        s.expand();
        assert_eq!(take_window_popup(&s.ctx), window);
        assert!(!take_window_popup(&s.ctx));
        s.frame(vec![]);
        assert_eq!(take_window_popup(&s.ctx), window);
        assert!(s.key(Key::Escape).expanded);
        assert_eq!(take_window_popup(&s.ctx), window);
        assert!(!s.key(Key::Escape).expanded);
        assert!(!take_window_popup(&s.ctx));
    }
}

#[test]
fn keyboard_can_open_navigate_and_choose_a_child() {
    let mut s = Scene::new();
    s.open();
    assert_eq!(s.ctx.memory(|m| m.focused()), Some(s.id.with(PARENT)));
    assert_eq!(s.key(Key::ArrowRight).submenu, Some(PARENT));
    s.settle();
    assert_eq!(s.ctx.memory(|m| m.focused()), Some(s.child_id(1)));
    s.key(Key::ArrowDown);
    assert_eq!(s.ctx.memory(|m| m.focused()), Some(s.child_id(2)));
    let chosen = s.key(Key::Enter);
    assert_eq!(chosen.activated, Some((2, 1, Some(2))));
    assert!(!chosen.expanded);
}

#[test]
fn confirm_opens_one_level_at_a_time_even_after_reopening() {
    for key in [Key::Enter, Key::Space] {
        let mut s = Scene::new();
        s.open();
        let child = s.fast_key(key);
        assert_eq!(child.activated, None);
        assert_eq!(child.submenu, Some(PARENT));
        s.settle();
        let choice = s.fast_key(key);
        assert_eq!(choice.activated, Some((2, 1, Some(1))));
        assert!(!choice.expanded && choice.response.has_focus());
        let reopened = s.fast_key(key);
        assert!(reopened.expanded);
        assert_eq!(reopened.activated, None);
        assert_eq!(reopened.submenu, None);
    }
}

#[test]
fn confirm_does_not_activate_a_newly_focused_header() {
    let mut s = Scene::new();
    s.child_count = 1; // Only the disabled item remains.
    s.open();
    let opened = s.fast_key(Key::Enter);
    assert_eq!(opened.submenu, Some(PARENT));
    assert_eq!(opened.activated, None);
    s.settle();
    let closed = s.fast_key(Key::Enter);
    assert!(closed.expanded && closed.submenu.is_none());
}

#[test]
fn side_button_press_collapses_one_level_and_its_release_never_taps_the_parent_scrim() {
    for window in [false, true] {
        let mut s = Scene::standalone();
        s.window = window;
        s.expand();
        let outside = s.ctx.screen_rect().left_bottom() + vec2(8., -8.);
        let side = |pressed| Event::PointerButton {
            pos: outside,
            button: PointerButton::Extra1,
            modifiers: Modifiers::NONE,
            pressed,
        };
        let collapsed = s.frame(vec![Event::PointerMoved(outside), side(true)]);
        assert!(collapsed.expanded && collapsed.submenu.is_none());
        assert_eq!(s.ctx.memory(|m| m.focused()), Some(s.id.with(PARENT)));
        assert!(s.frame(vec![side(false)]).expanded);
        assert_eq!(s.ctx.memory(|m| m.focused()), Some(s.id.with(PARENT)));
        s.assert_bound(true, 0, 0);
        let closed = s.frame(vec![side(true)]);
        assert!(!closed.expanded && closed.response.has_focus());
        let released = s.frame(vec![side(false)]);
        assert!(!released.expanded && released.response.has_focus());
        s.assert_bound(false, 1, 1);
    }
}

#[test]
fn declined_primary_dismissal_preserves_focus_without_opening_a_submenu() {
    for activate in [Key::Enter, Key::Space, Key::ArrowRight] {
        let mut s = Scene::standalone();
        let menu = s.bound.as_mut().unwrap();
        menu.controlled = true;
        menu.open = true;
        s.settle();
        let target = Some(s.id.with(PARENT));
        assert_eq!(s.ctx.memory(|m| m.focused()), target);
        assert!(s.fast_key(Key::Escape).expanded);
        assert_eq!(s.ctx.memory(|m| m.focused()), target);
        let result = s.frame(vec![
            Scene::key_event(Key::BrowserBack, true),
            Scene::key_event(activate, true),
            Scene::key_event(activate, false),
            Scene::key_event(Key::BrowserBack, false),
        ]);
        assert!(result.expanded && result.submenu.is_none());
        assert!(result.activated.is_none());
        s.assert_bound(true, 2, 0);
        assert_eq!(s.fast_key(activate).submenu, Some(PARENT));
    }
}

#[test]
fn back_and_a_simultaneous_confirmation_do_not_reopen_the_child() {
    for activate in [Key::Enter, Key::Space, Key::ArrowRight] {
        let mut s = Scene::new();
        s.expand();
        let result = s.frame(vec![
            Scene::key_event(Key::Escape, true),
            Scene::key_event(activate, true),
            Scene::key_event(activate, false),
            Scene::key_event(Key::Escape, false),
        ]);
        assert!(result.expanded && result.submenu.is_none());
        assert_eq!(result.activated, None);
        assert_eq!(s.ctx.memory(|m| m.focused()), Some(s.id.with(PARENT)));
        assert_eq!(s.fast_key(activate).submenu, Some(PARENT));
    }
}

#[test]
fn simultaneous_arrow_does_not_discard_or_move_a_confirmed_action() {
    let mut s = Scene::new();
    s.collapse = false;
    s.expand();
    let result = s.frame(vec![
        Scene::key_event(Key::Enter, true),
        Scene::key_event(Key::ArrowDown, true),
        Scene::key_event(Key::ArrowDown, false),
        Scene::key_event(Key::Enter, false),
    ]);
    assert_eq!(result.activated, Some((2, 1, Some(1))));
    assert_eq!(s.ctx.memory(|m| m.focused()), Some(s.child_id(1)));
}

#[test]
fn a_touch_and_confirm_in_one_frame_choose_only_the_touched_row() {
    use egui::{TouchDeviceId, TouchId, TouchPhase};
    for collapse in [false, true] {
        let mut s = Scene::new();
        s.collapse = collapse;
        s.expand();
        s.fast_key(Key::ArrowDown);
        assert_eq!(s.ctx.memory(|m| m.focused()), Some(s.child_id(2)));
        let pos = s
            .ctx
            .read_response(s.child_id(1))
            .unwrap()
            .interact_rect
            .center();
        let touch = |phase| Event::Touch {
            device_id: TouchDeviceId(1),
            id: TouchId(1),
            phase,
            pos,
            force: None,
        };
        let button = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let selected = s.frame(vec![
            touch(TouchPhase::Start),
            Event::PointerMoved(pos),
            button(true),
            Scene::key_event(Key::Enter, true),
            Scene::key_event(Key::Enter, false),
            touch(TouchPhase::End),
            button(false),
            Event::PointerGone,
        ]);
        assert_eq!(selected.activated, Some((2, 1, Some(1))));
        assert_eq!(selected.expanded, !collapse);
    }
}

#[test]
fn briefly_disabling_a_pressed_child_invalidates_the_release_on_both_paths() {
    for collapse in [false, true] {
        let mut s = Scene::new();
        s.collapse = collapse;
        s.expand();
        let pos = s
            .ctx
            .read_response(s.child_id(1))
            .unwrap()
            .interact_rect
            .center();
        let button = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        s.frame(vec![Event::PointerMoved(pos), button(true)]);
        s.date_enabled = false;
        s.frame(vec![]);
        s.date_enabled = true;
        s.frame(vec![]);
        let released = s.frame(vec![button(false)]);
        assert_eq!(released.activated, None);
        assert_eq!(released.submenu, Some(PARENT));
        assert_eq!(s.click(pos).activated, Some((2, 1, Some(1))));
    }
}

#[test]
fn both_cascade_levels_use_the_triggers_local_text_scale() {
    use crate::typography::{TextStyle, TextStyles};
    let heights = |styles| {
        let mut s = Scene::new();
        s.styles = styles;
        s.expand();
        [s.id.with(PARENT), s.child_id(1)].map(|id| s.ctx.read_response(id).unwrap().rect.height())
    };
    let normal = heights(None);
    let large = heights(Some(TextStyles {
        body1: TextStyle::new(30.),
        ..Default::default()
    }));
    assert!(large[0] > normal[0] && large[1] > normal[1]);
}

#[test]
fn frozen_panels_fit_the_same_smaller_host_and_refresh_text_at_new_density() {
    let mut s = Scene::new();
    s.expand();
    let mut frozen = s
        .ctx
        .data(|d| d.get_temp::<State>(s.id.with("cascade")))
        .unwrap();
    let host = Rect::from_min_size(pos2(12., 16.), vec2(120., 144.));
    let old_density = s.ctx.pixels_per_point();
    s.ctx.set_pixels_per_point(1.5);
    let output = s.ctx.run(RawInput::default(), |ctx| {
        let fit = frozen.prepare_exit(ctx, host);
        assert!(fit.scaling > 0. && fit.scaling < 1.);
        let painter = ctx
            .layer_painter(LayerId::new(Order::Foreground, s.id))
            .with_clip_rect(host);
        for panel in [
            frozen.primary.as_ref().unwrap(),
            frozen.child.as_ref().unwrap(),
        ] {
            assert!(host.expand(0.001).contains_rect(fit * panel.layout.rect));
            let motion = PanelMotion {
                progress: 1.,
                alpha: 1.,
                fit,
            };
            panel.paint(&painter, motion, 1., None, None);
        }
    });
    assert_ne!(s.ctx.pixels_per_point(), old_density);
    for label in ["Refresh", "Date"] {
        assert!(
            output.shapes.iter().any(|entry| {
                matches!(&entry.shape, Shape::Text(text)
                if text.galley.text() == label
                && text.galley.pixels_per_point == s.ctx.pixels_per_point()
                && host.contains_rect(entry.clip_rect)
                && entry.clip_rect.contains(text.pos + text.galley.size() * 0.5))
            }),
            "{label} should be visible inside the resized host"
        );
    }
}

#[test]
fn stale_release_cannot_choose_a_removed_child_or_disabled_parent() {
    for disable in [true, false] {
        let mut s = Scene::new();
        s.expand();
        let pos = s
            .ctx
            .read_response(s.child_id(2))
            .unwrap()
            .interact_rect
            .center();
        let press = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        s.frame(vec![Event::PointerMoved(pos), press(true)]);
        if disable {
            s.parent_enabled = false;
        } else {
            s.child_count = 2;
        }
        let release = s.frame(vec![press(false)]);
        assert_eq!(release.activated, None);
        assert!(!release.response.changed());
        assert!(release.expanded);
        assert_eq!(release.submenu, (!disable).then_some(PARENT));
        if !disable {
            s.settle();
            let selection = s.click_row(s.child_id(1));
            assert_eq!(selection.activated, Some((2, 1, Some(1))));
        }
    }
}

#[test]
fn back_preview_routes_a_tap_to_the_visible_scaled_row_and_hides_the_rest() {
    for window in [false, true] {
        let mut s = Scene::new();
        s.window = window;
        s.open();
        let parent = s.ctx.read_response(s.id.with(PARENT)).unwrap().rect;
        let leaf = s.ctx.read_response(s.id.with(LEAF)).unwrap().rect;
        let layout = s
            .ctx
            .data(|d| d.get_temp::<State>(s.id.with("cascade")))
            .unwrap()
            .primary
            .unwrap()
            .layout;
        s.back = 0.25;
        s.frame(vec![]);
        let (transform, reveal) = layout.reveal(1. - s.back);
        let visible = transform * parent.center();
        assert!(reveal.contains(visible));
        assert_eq!(s.click(visible).submenu, Some(PARENT));
        s.back = 0.;
        s.settle();
        assert_eq!(s.key(Key::Escape).submenu, None);
        s.back = 0.6;
        s.behind = Some(leaf);
        s.frame(vec![]);
        s.frame(vec![]);
        assert!(
            !s.ctx
                .read_response(s.id.with(LEAF))
                .unwrap()
                .interact_rect
                .is_positive()
        );
        let hidden = s.click(leaf.center());
        assert!(!hidden.expanded && hidden.activated.is_none());
        assert_eq!(s.behind_clicks, 0);
        s.click(leaf.center());
        assert_eq!(s.behind_clicks, 1);
    }
}

#[test]
fn abandoning_a_predictive_back_preview_removes_its_input_transform() {
    let mut s = Scene::new();
    s.open();
    s.back = 0.5;
    s.frame(vec![]);
    let input = LayerId::new(Order::Foreground, s.id.with("cascade"));
    assert!(s.ctx.layer_transform_to_global(input).is_some());
    let _ = s.ctx.run(RawInput::default(), |_| {});
    assert!(s.ctx.layer_transform_to_global(input).is_none());
}

#[test]
fn window_cascade_excludes_the_caption_but_owns_its_dismissal() {
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let window = Rect::from_min_size(Pos2::ZERO, vec2(440., 640.));
    let pos = pos2(120., 14.);
    let draw = |top, events| {
        let mut dismissed = false;
        let mut click = false;
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(window),
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let caption = Rect::from_min_size(window.min, vec2(window.width(), top));
                    click |= ui
                        .interact(caption, Id::new("caption"), Sense::click())
                        .clicked();
                    let frame = crate::WindowComponentFrame {
                        insets: crate::SafeInsets {
                            top,
                            ..Default::default()
                        },
                        ..Default::default()
                    };
                    frame.scope(ui, |ui| {
                        let trigger = ui.interact(
                            Rect::from_center_size(window.center(), vec2(80., 40.)),
                            Id::new("anchor"),
                            Sense::click(),
                        );
                        let items = [DropdownItem::new("Item"); 16];
                        let entries = [DropdownEntry::new(&items)];
                        let out = CascadingListPopup::new(&trigger, &entries)
                            .window(true)
                            .visible(true)
                            .position_provider(&|p| {
                                assert_eq!(p.bounds, frame.bounds(window));
                                p.default_position()
                            })
                            .on_dismiss_request(|| dismissed = true)
                            .show(ui);
                        assert!(out.activated.is_none());
                    });
                });
            },
        );
        assert!(take_window_popup(&ctx));
        assert!(!click);
        dismissed
    };
    for top in [32., 48., 48.] {
        assert!(!draw(top, vec![]));
    }
    let button = |pressed| Event::PointerButton {
        pos,
        pressed,
        button: PointerButton::Primary,
        modifiers: Modifiers::NONE,
    };
    assert!(!draw(48., vec![Event::PointerMoved(pos), button(true)]));
    assert!(draw(48., vec![button(false)]));
}

#[test]
fn long_cascades_size_both_viewports_from_the_first_eight_children() {
    let ctx = Context::default();
    ctx.style_mut(|style| style.animation_time = 0.);
    let wide = DropdownItem::new("A long final option that wraps below the fold");
    let mut children = [DropdownItem::new("Child"); 7];
    children[6] = wide;
    let mut head = [DropdownItem::new("Short"); 7];
    head[0] = DropdownItem::new("Parent").children(&children);
    let tail = [wide];
    let entries = [DropdownEntry::new(&head), DropdownEntry::new(&tail)];
    let draw = |events| {
        let mut menu = None;
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(520., 920.))),
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let anchor = ui.button("Sort");
                    menu = Some(
                        CascadingListPopup::new(&anchor, &entries)
                            .visible(true)
                            .window(true)
                            .show(ui),
                    );
                });
            },
        );
        menu.unwrap()
    };
    let first = draw(vec![]);
    let id = Popup::default_response_id(&first.response);
    let state = || {
        ctx.data(|d| d.get_temp::<State>(id.with("cascade")))
            .unwrap()
    };
    let viewport = state().primary.unwrap().rect;
    draw(vec![]);
    draw(vec![]);
    assert_eq!(viewport, state().primary.unwrap().rect);
    assert_eq!(viewport.width(), 200.);
    let ninth = ctx.read_response(id.with((1_usize, 0_usize))).unwrap();
    assert_eq!(viewport.bottom(), ninth.rect.top());
    assert!(!ninth.interact_rect.is_positive());
    let expanded = draw(vec![Scene::key_event(Key::ArrowRight, true)]);
    assert_eq!(expanded.submenu, Some((0, 0)));
    let scroll = state().child_scroll.unwrap();
    assert_eq!(
        egui::scroll_area::State::load(&ctx, scroll)
            .unwrap()
            .offset
            .y,
        0.
    );
    draw(vec![Scene::key_event(Key::ArrowRight, false)]);
    draw(vec![]);
    let child = state().child.unwrap().rect;
    assert_eq!(child.width(), 200.);
    let last = id.with("children").with((0_usize, 6_usize));
    let seventh = ctx.read_response(last).unwrap();
    assert_eq!(child.bottom(), seventh.rect.top());
    assert!(!seventh.interact_rect.is_positive());
    // The tail is still present for scrolling and keyboard navigation.
    ctx.memory_mut(|m| m.request_focus(last));
    let chosen = draw(vec![Scene::key_event(Key::Enter, true)]);
    assert_eq!(chosen.activated, Some((0, 0, Some(6))));
}

#[test]
fn wheel_and_keyboard_scroll_the_active_cascade_in_a_compact_window() {
    let ctx = Context::default();
    ctx.style_mut(|style| style.animation_time = 0.);
    let children = [DropdownItem::new("Child"); 12];
    let mut items = [DropdownItem::new("Choice"); 12];
    items[0] = DropdownItem::new("Parent").children(&children);
    let entries = [DropdownEntry::new(&items)];
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(264., 168.));
    let draw = |events| {
        let mut id = Id::NULL;
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let anchor = ui.button("Sort");
                    id = Popup::default_response_id(&anchor);
                    CascadingListPopup::new(&anchor, &entries)
                        .visible(true)
                        .max_height(112.)
                        .window(true)
                        .show(ui);
                });
            },
        );
        id
    };
    let id = draw(vec![]);
    let state = || {
        ctx.data(|d| d.get_temp::<State>(id.with("cascade")))
            .unwrap()
    };
    let wheel = |pos| {
        draw(vec![
            Event::PointerMoved(pos),
            Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(0., -4.),
                modifiers: Modifiers::NONE,
            },
        ]);
    };
    let offset = |id| egui::scroll_area::State::load(&ctx, id).unwrap().offset.y;
    let key = |key| {
        draw(vec![
            Scene::key_event(key, true),
            Scene::key_event(key, false),
        ]);
        draw(vec![]);
    };
    draw(vec![]);
    let primary = state().primary_scroll.unwrap();
    wheel(state().primary.unwrap().rect.center());
    assert_eq!(offset(primary), 4.);
    key(Key::ArrowRight);
    let child = state().child_scroll.unwrap();
    let panel = state().child.unwrap().rect;
    assert!(screen.contains_rect(panel));
    let before = offset(child);
    wheel(panel.center());
    assert_eq!(offset(child), before + 4.);
    assert_eq!(offset(primary), 4.);
    wheel(screen.right_bottom() - vec2(1., 1.));
    assert_eq!(offset(child), before + 4.);
    for (arrow, index) in [(Key::ArrowUp, children.len() - 1), (Key::ArrowDown, 0)] {
        key(arrow);
        let row = id.with("children").with((0usize, index));
        let hit = ctx.read_response(row).unwrap();
        assert!(hit.has_focus() && hit.interact_rect.contains(hit.rect.center()));
    }
}

#[test]
fn rtl_bottom_submenu_keeps_its_focused_child_visible_when_the_host_shrinks() {
    let ctx = Context::default();
    ctx.style_mut(|style| style.animation_time = 0.);
    let mut children = [DropdownItem::new("Child"); 5];
    children[4] = DropdownItem::new("Sort by the last modification date").selected(true);
    let items = [DropdownItem::new("Sort").children(&children)];
    let entries = [DropdownEntry::new(&items)];
    let draw = |height, events| {
        let mut id = Id::NULL;
        let mut tail = None;
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(512., height))),
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let anchor = ui.button("Menu");
                    id = Popup::default_response_id(&anchor);
                    CascadingListPopup::new(&anchor, &entries)
                        .visible(true)
                        .rtl(true)
                        .margins(vec2(12., 12.))
                        .position_provider(&|p| p.bounds.right_bottom() - p.size - vec2(120., 12.))
                        .show(ui);
                    tail = ctx.read_response(id.with("children").with((0usize, 4usize)));
                });
            },
        );
        let state = ctx
            .data(|d| d.get_temp::<State>(id.with("cascade")))
            .unwrap();
        (id, state, tail)
    };
    let key = |key| vec![Scene::key_event(key, true), Scene::key_event(key, false)];
    draw(600., vec![]);
    draw(600., vec![]);
    draw(600., key(Key::ArrowLeft));
    let (_, before, tail) = draw(600., vec![]);
    let tail = tail.unwrap();
    assert!(tail.has_focus() && tail.interact_rect.contains(tail.rect.center()));
    let (_, after, tail) = draw(148., vec![]);
    let old = before.child_geometry.unwrap().0;
    let new = after.child_geometry.unwrap().0;
    assert!(new.secondary.height() < old.secondary.height());
    assert!(new.secondary.width() > new.anchor.width());
    assert_eq!(new.secondary.right_bottom(), new.anchor.right_bottom());
    assert_eq!(new.secondary.bottom(), 136.);
    let tail = tail.unwrap();
    assert!(tail.has_focus() && tail.interact_rect.contains(tail.rect.center()));
    // A deliberate scroll back to the top takes precedence over the
    // existing focus if the host shrinks again.
    let scroll = after.child_scroll.unwrap();
    let mut view = egui::scroll_area::State::load(&ctx, scroll).unwrap();
    assert!(view.offset.y > 0.);
    view.offset.y = 0.;
    view.store(&ctx, scroll);
    assert!(!draw(148., vec![]).2.unwrap().interact_rect.is_positive());
    draw(132., vec![]);
    assert_eq!(
        egui::scroll_area::State::load(&ctx, scroll)
            .unwrap()
            .offset
            .y,
        0.
    );
    let (id, back, _) = draw(132., key(Key::ArrowRight));
    assert!(back.open.is_none() && back.motion.open);
    assert_eq!(ctx.memory(|m| m.focused()), Some(id.with((0usize, 0usize))));
}

#[test]
fn reduced_motion_keeps_both_keyboard_wrap_targets_visible() {
    let ctx = Context::default();
    ctx.style_mut(|style| style.animation_time = 0.);
    let items = [DropdownItem::new("Choice"); 16];
    let entries = [DropdownEntry::new(&items)];
    let draw = |events, index: usize| {
        let mut id = Id::NULL;
        let mut hit = None;
        let _ = ctx.run(
            RawInput {
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let anchor = ui.button("Menu");
                    id = Popup::default_response_id(&anchor);
                    CascadingListPopup::new(&anchor, &entries)
                        .visible(true)
                        .max_height(96.)
                        .show(ui);
                    // egui swaps the widget maps at end_pass. Sample after
                    // layout on every pass so the final one wins, including
                    // when the arrow key discarded the first layout.
                    hit = ctx.read_response(id.with((0usize, index)));
                });
            },
        );
        (id, hit)
    };
    draw(vec![], 0);
    let (id, tail) = draw(vec![], items.len() - 1);
    let first = id.with((0usize, 0usize));
    let last = id.with((0usize, items.len() - 1));
    assert_eq!(ctx.memory(|m| m.focused()), Some(first));
    assert!(!tail.unwrap().interact_rect.is_positive());
    for (key, target, index) in [
        (Key::ArrowUp, last, items.len() - 1),
        (Key::ArrowDown, first, 0),
    ] {
        let (_, hit) = draw(
            vec![Scene::key_event(key, true), Scene::key_event(key, false)],
            index,
        );
        assert_eq!(ctx.memory(|m| m.focused()), Some(target));
        let hit = hit.unwrap();
        assert_eq!(hit.id, target);
        assert!(hit.interact_rect.contains(hit.rect.center()), "{key:?}");
    }
}

#[test]
fn animated_back_preview_can_be_cancelled_before_selection_and_window_fade() {
    let mut s = Scene::new();
    s.ctx.style_mut(|style| style.animation_time = 0.2);
    s.window = true;
    s.expand();
    let child = s.child_id(2);
    let original = s.ctx.read_response(child).unwrap().interact_rect;
    assert!(original.is_positive());
    s.back = 0.8;
    let preview = s.frame(vec![]);
    assert!(preview.expanded && preview.activated.is_none());
    assert_eq!(preview.submenu, Some(PARENT));
    // egui swaps previous and current passes before Context::run returns.
    // Read from a second pass at the same preview fraction.
    s.frame(vec![]);
    let clipped = s.ctx.read_response(child).unwrap().interact_rect;
    assert!(!clipped.is_positive() || clipped.height() < original.height());
    s.back = 0.;
    s.frame(vec![]);
    s.settle();
    let restored = s.ctx.read_response(child).unwrap().interact_rect;
    assert_eq!(restored, original);
    let selected = s.click_row(child);
    assert_eq!(selected.activated, Some((2, 1, Some(2))));
    assert!(!selected.expanded);
    assert!(take_window_popup(&s.ctx), "retain the fading window");
    s.settle();
    assert!(!take_window_popup(&s.ctx));
}

#[test]
fn arrow_left_returns_focus_to_the_trigger_and_down_skips_disabled_children() {
    let mut s = Scene::new();
    s.expand();
    assert_eq!(s.ctx.memory(|m| m.focused()), Some(s.child_id(1)));
    s.key(Key::ArrowUp);
    assert_eq!(s.ctx.memory(|m| m.focused()), Some(s.child_id(2)));
    s.key(Key::ArrowDown);
    assert_eq!(s.ctx.memory(|m| m.focused()), Some(s.child_id(1)));
    let parent = s.key(Key::ArrowLeft);
    assert_eq!(parent.submenu, None);
    assert!(parent.expanded);
    assert_eq!(s.ctx.memory(|m| m.focused()), Some(s.id.with(PARENT)));
}

#[test]
fn a_closed_menu_reopens_on_the_next_press_without_the_previous_submenu() {
    let mut s = Scene::new();
    s.expand();
    let choice = s.click_row(s.child_id(2));
    assert_eq!(choice.activated, Some((2, 1, Some(2))));
    let opened = s.click(choice.response.rect.center());
    assert!(opened.expanded);
    assert_eq!(opened.activated, None);
    assert_eq!(opened.submenu, None);
    s.settle();
    let selected = s.click_row(s.id.with(LEAF));
    assert_eq!(selected.activated, Some((2, 2, None)));
    assert!(!selected.expanded);
}

// Each key goes down and up in a single RawInput. Do not insert an idle
// pass after moving focus: egui changes its focus filter on a later pass.
fn alternate_arrows(s: &mut Scene, ids: [Id; 2], submenu: Option<Index>) {
    assert_eq!(s.ctx.memory(|m| m.focused()), Some(ids[0]));
    for (i, key) in [
        Key::ArrowUp,
        Key::ArrowDown,
        Key::ArrowUp,
        Key::ArrowDown,
        Key::ArrowDown,
        Key::ArrowUp,
    ]
    .into_iter()
    .enumerate()
    {
        let hit = s.fast_key(key);
        assert_eq!(hit.activated, None);
        assert_eq!(hit.submenu, submenu);
        assert!(hit.expanded);
        assert_eq!(
            s.ctx.memory(|m| m.focused()),
            Some(ids[(i + 1) % 2]),
            "frame {i}, {key:?}"
        );
    }
}

#[test]
fn primary_focus_moves_once_per_frame_when_arrow_direction_reverses() {
    let mut s = Scene::new();
    s.open();
    let ids = [s.id.with(PARENT), s.id.with(LEAF)];
    alternate_arrows(&mut s, ids, None);
}

#[test]
fn submenu_focus_moves_once_per_frame_when_arrow_direction_reverses() {
    let mut s = Scene::new();
    s.expand();
    let ids = [s.child_id(1), s.child_id(2)];
    alternate_arrows(&mut s, ids, Some(PARENT));
}

#[test]
fn escape_releases_the_closing_submenu_to_the_first_primary_click() {
    let mut s = Scene::new();
    s.ctx.style_mut(|style| style.animation_time = 0.2);
    s.expand();
    let point = s.ctx.read_response(s.id.with(LEAF)).unwrap().rect.center();
    let escaped = s.fast_key(Key::Escape);
    assert!(escaped.expanded && escaped.submenu.is_none());
    let selected = s.click(point);
    assert_eq!(selected.activated, Some((2, 2, None)));
    assert!(!selected.expanded);
}

#[test]
fn escape_releases_the_closing_submenu_to_the_first_primary_keystroke() {
    let mut s = Scene::new();
    s.ctx.style_mut(|style| style.animation_time = 0.2);
    s.expand();
    let escaped = s.fast_key(Key::Escape);
    assert!(escaped.expanded && escaped.submenu.is_none());
    assert_eq!(s.ctx.memory(|m| m.focused()), Some(s.id.with(PARENT)));
    let moved = s.fast_key(Key::ArrowDown);
    assert!(moved.expanded && moved.submenu.is_none());
    assert_eq!(s.ctx.memory(|m| m.focused()), Some(s.id.with(LEAF)));
    let selected = s.fast_key(Key::Enter);
    assert_eq!(selected.activated, Some((2, 2, None)));
    assert!(!selected.expanded);
}

#[test]
fn the_next_click_reaches_a_button_behind_the_fading_menu() {
    for (close_by_keyboard, animation_time) in [(true, 0.2), (false, 0.), (false, 0.2)] {
        let mut s = Scene::new();
        s.ctx
            .style_mut(|style| style.animation_time = animation_time);
        let row = if close_by_keyboard {
            s.open();
            s.id.with(LEAF)
        } else {
            s.expand();
            s.child_id(2)
        };
        let rect = s.ctx.read_response(row).unwrap().interact_rect;
        assert!(rect.is_positive());
        s.behind = Some(rect);
        s.frame(vec![]);
        let closed = if close_by_keyboard {
            s.fast_key(Key::Escape)
        } else {
            s.click(rect.center())
        };
        assert!(!closed.expanded);
        assert_eq!(s.behind_clicks, 0);
        let next = s.click(rect.center());
        assert!(next.activated.is_none() && !next.expanded);
        assert_eq!(
            s.behind_clicks, 1,
            "close_by_keyboard={close_by_keyboard}, animation_time={animation_time}"
        );
    }
}

#[test]
fn built_in_cascade_uses_the_transformed_origin_and_unscaled_parent_size() {
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let parent = Rect::from_min_max(pos2(130., 50.), pos2(190., 90.));
    let clip = parent.with_max_x(170.).with_max_y(75.);
    let transform = TSTransform::new(vec2(20., 30.), 2.);
    for custom in [false, true] {
        let mut id = Id::NULL;
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(640., 520.))),
            ..Default::default()
        };
        let _ = ctx.run(raw, |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                ui.set_clip_rect(clip);
                ctx.set_transform_layer(ui.layer_id(), transform);
                let trigger = ui.interact(parent, Id::new("scaled cascade"), Sense::click());
                assert_eq!(trigger.interact_rect, clip);
                id = Popup::default_response_id(&trigger);
                let items = [DropdownItem::new("Sort")];
                let entries = [DropdownEntry::new(&items)];
                let inspect = |position: crate::PopupPosition| {
                    assert_eq!(position.anchor, transform * clip);
                    position.default_position()
                };
                let popup = CascadingListPopup::new(&trigger, &entries).visible(true);
                if custom {
                    popup.position_provider(&inspect).show(ui);
                } else {
                    popup.show(ui);
                }
            });
        });
        let state = ctx
            .data(|d| d.get_temp::<State>(id.with("cascade")))
            .unwrap();
        let primary = state.primary.unwrap();
        let expected = if custom {
            pos2(360., 188.)
        } else {
            pos2(340., 178.)
        };
        assert_eq!(primary.rect.right_top(), expected);
        assert_eq!(primary.layout.pivot, expected);
    }
}

#[test]
fn a_custom_cascade_positions_only_the_primary_then_tracks_the_moved_parent_row() {
    use std::cell::Cell;
    let ctx = Context::default();
    ctx.style_mut(|s| s.animation_time = 0.);
    let host = Rect::from_min_max(pos2(20., 20.), pos2(600., 520.));
    let trigger = Rect::from_min_size(pos2(280., 80.), vec2(60., 28.));
    let draw = |text: &str, rtl: bool, events: Vec<Event>| {
        let mut id = Id::NULL;
        let mut row = None;
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(960., 850.))),
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let anchor = ui.interact(trigger, Id::new("custom cascade"), Sense::click());
                    id = Popup::default_response_id(&anchor);
                    let children = [DropdownItem::new("File")];
                    let items = [DropdownItem::new(text).children(&children)];
                    let entries = [DropdownEntry::new(&items)];
                    let called = Cell::new(false);
                    CascadingListPopup::new(&anchor, &entries)
                        .visible(true)
                        .bounds(host)
                        .rtl(rtl)
                        .margin_sides(egui::epaint::MarginF32::symmetric(12., 8.))
                        .position_provider(&|p| {
                            assert!(!called.replace(true), "provider ran for a child");
                            assert_eq!((p.anchor, p.bounds, p.rtl), (trigger, host, rtl));
                            pos2(
                                p.anchor.center().x - p.size.x / 2.,
                                p.anchor.bottom() + p.margins.bottom,
                            )
                        })
                        .show(ui);
                    assert!(called.get());
                    // Context::end_pass swaps the widget maps. Read the new row
                    // here so we compare the child with this same layout pass.
                    row = ctx.read_response(id.with((0_usize, 0_usize)));
                });
            },
        );
        let state = ctx
            .data(|d| d.get_temp::<State>(id.with("cascade")))
            .unwrap();
        (row, state)
    };
    draw("Sort", false, vec![]);
    let (parent, first) = draw("Sort", false, vec![]);
    let original = first.primary.unwrap().rect;
    assert_eq!(original.center().x, trigger.center().x);
    let parent = parent.unwrap();
    ctx.memory_mut(|m| m.request_focus(parent.id));
    draw(
        "Sort",
        false,
        vec![
            Scene::key_event(Key::Enter, true),
            Scene::key_event(Key::Enter, false),
        ],
    );
    let (row, changed) = draw(
        "Sort this list using the selected file's modification time",
        true,
        vec![],
    );
    let primary = changed.primary.unwrap().rect;
    assert!(primary.width() > original.width());
    assert_eq!(primary.center().x, trigger.center().x);
    let child = changed.child_geometry.unwrap().0;
    assert_eq!(child.primary, primary);
    let row = row.unwrap();
    assert_eq!(row.id, parent.id);
    assert_ne!(row.rect, parent.rect);
    assert_eq!(child.anchor, row.rect);
    assert_eq!(child.secondary.right(), child.anchor.right());
    assert!(host.contains_rect(child.secondary));
}

#[test]
fn invalidated_submenu_restores_keyboard_navigation_without_replaying_confirmation() {
    for window in [false, true] {
        for disable in [false, true] {
            for key in [Key::Enter, Key::Space] {
                let mut s = Scene::new();
                s.window = window;
                s.open();
                assert_eq!(s.fast_key(Key::ArrowRight).submenu, Some(PARENT));
                s.settle();
                assert_eq!(s.ctx.memory(|m| m.focused()), Some(s.child_id(1)));
                let target = if disable {
                    s.parent_enabled = false;
                    LEAF
                } else {
                    s.child_count = 0;
                    PARENT
                };
                let refreshed = s.fast_key(key);
                assert!(refreshed.expanded && refreshed.submenu.is_none());
                assert!(refreshed.activated.is_none() && !refreshed.response.changed());
                assert_eq!(s.ctx.memory(|m| m.focused()), Some(s.id.with(target)));
                let chosen = s.fast_key(key);
                assert_eq!(chosen.activated, Some((target.0, target.1, None)));
                assert!(!chosen.expanded);
            }
        }
    }
}

#[test]
fn disabling_a_parent_with_focused_header_keeps_the_bound_popup_live() {
    let mut s = Scene::standalone();
    s.child_count = 1; // Only the disabled child remains.
    s.open();
    assert_eq!(s.fast_key(Key::Enter).submenu, Some(PARENT));
    s.settle();
    assert_eq!(
        s.ctx.memory(|m| m.focused()),
        Some(s.id.with("children").with("header"))
    );
    s.parent_enabled = false;
    let refreshed = s.frame(vec![]);
    assert!(refreshed.expanded && refreshed.submenu.is_none());
    assert_eq!(s.ctx.memory(|m| m.focused()), Some(s.id.with(LEAF)));
    s.assert_bound(true, 0, 0);
    assert!(s.bound.as_ref().unwrap().events.borrow().is_empty());
    assert_eq!(s.fast_key(Key::Enter).activated, Some((2, 2, None)));
    s.assert_bound(false, 1, 1);
}

#[test]
fn invalidated_submenu_does_not_take_focus_back_from_the_owner() {
    let mut s = Scene::standalone();
    s.open();
    assert_eq!(s.fast_key(Key::Enter).submenu, Some(PARENT));
    s.settle();
    let anchor = s.frame(vec![]).response;
    anchor.request_focus();
    s.parent_enabled = false;
    let refreshed = s.frame(vec![]);
    assert!(refreshed.expanded && refreshed.submenu.is_none());
    assert!(refreshed.response.has_focus());
    s.assert_bound(true, 0, 0);
}
