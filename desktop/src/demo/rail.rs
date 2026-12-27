// SPDX-License-Identifier: GPL-3.0-only
//! The ordinary rail reserves a column. The glass version stays above the
//! entire navigation stack, including a component pushed from its menu.
use super::*;
use crate::routes::Routes;
use egui::{Id, LayerId, Order, Ui, UiBuilder};
use miuix::GlassNavigationRail;

#[derive(Clone, Copy)]
pub(super) struct Layout {
    pub screen: Rect,
    pub wide: bool,
    pub glass: bool,
    pub progress: f32,
    pub obstruction: Option<f32>,
    pub start: f32,
}

fn id() -> Id {
    Id::new("demo.glass-sidebar")
}

impl Demo {
    pub(super) fn rail_layout(&mut self, ctx: &Context) -> Layout {
        let screen = ctx.available_rect();
        let wide = screen.width() >= 840.
            || (screen.width() >= 600. && screen.height() < 1.2 * screen.width());
        let default = screen.width() >= 1200.;
        if self.expand_by_default != Some(default) {
            self.expanded = default;
            self.expand_by_default = Some(default);
        }
        let s = &mut self.settings;
        s.wide = wide;
        let glass = wide && s.nav && s.glass_rail;
        let progress = if glass {
            GlassNavigationRail::layout_progress(ctx, id(), self.expanded)
        } else {
            1.
        };
        let obstruction = if glass && !self.expanded {
            GlassNavigationRail::collapsed_start(ctx, id())
        } else {
            None
        };
        let start = if glass {
            let d = ctx.pixels_per_point();
            (GlassNavigationRail::expanded_inset() * progress * d).round() / d
        } else {
            0.
        };
        if wide && s.nav && !glass {
            let expanded = self.expanded;
            let bar =
                NavigationRail::new(&mut self.page, &LABELS).expanded_state(&mut self.expanded);
            let response = destinations(bar, s.badges).show_side_panel(ctx, "sidebar");
            if response.changed() || (response.clicked() && expanded == self.expanded) {
                self.routes.return_to_main();
                s.sub = 0;
                self.pager.request_page(self.page);
                ctx.request_repaint();
            }
        }
        Layout {
            screen,
            wide,
            glass,
            progress,
            obstruction,
            start,
        }
    }

    pub(super) fn glass_sidebar(&mut self, ctx: &Context, layout: Layout, routes: &mut Routes) {
        if !layout.glass {
            return;
        }
        // Keep the overlay stationary across a swipe or expansion of either
        // route. Menus and dialogs retain their foreground layer.
        let layer = LayerId::new(Order::Middle, id().with("overlay"));
        ctx.move_to_top(layer);
        let mut ui = Ui::new(
            ctx.clone(),
            layer.id,
            UiBuilder::new().max_rect(layout.screen).layer_id(layer),
        );
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let s = &mut self.settings;
        let mut selected = match routes.current_route() {
            "Home" if s.sub == 0 => self.page,
            "Preferences" => 5,
            "Glass Component" => 6,
            _ => usize::MAX,
        };
        let labels = [
            "Home",
            "Icon",
            "Color",
            "TextStyle",
            "Settings",
            "Preferences",
            "Glass",
        ];
        let icons = [
            ICONS[0],
            ICONS[1],
            ICONS[2],
            ICONS[3],
            ICONS[4],
            Symbol::Custom,
            Symbol::Wallpaper,
        ];
        let mut rail = GlassNavigationRail::new(&mut selected, &labels, &icons)
            .id(id())
            .overlay(true)
            .expanded(&mut self.expanded)
            .secondary_start(5);
        if s.badges {
            rail = rail.badge(1, Badge::new("8")).badge(3, Badge::dot());
        }
        if s.blur {
            rail = rail.backdrop_texture(BACKDROP);
        }
        if !ui.add(rail).changed() {
            return;
        }
        match selected {
            0..=4 => {
                routes.return_to_main();
                s.sub = 0;
                self.page = selected;
                self.pager.request_page(selected);
            }
            5 | 6 => {
                routes.return_to_main();
                s.sub = 0;
                routes
                    .open(if selected == 5 {
                        "Preferences"
                    } else {
                        "Glass Component"
                    })
                    .expect("known sidebar route");
            }
            _ => return,
        }
        ctx.request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, PointerButton, Pos2, RawInput};

    fn frame(ctx: &Context, demo: &mut Demo, size: Vec2, events: Vec<Event>) -> egui::FullOutput {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            events,
            ..Default::default()
        };
        ctx.run(input, |ctx| demo.show(ctx))
    }
    fn click(ctx: &Context, demo: &mut Demo, p: Pos2) {
        let size = vec2(1280., 800.);
        for pressed in [true, false] {
            frame(
                ctx,
                demo,
                size,
                vec![
                    Event::PointerMoved(p),
                    Event::PointerButton {
                        pos: p,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
        }
        for _ in 0..4 {
            frame(ctx, demo, size, vec![]);
        }
    }
    #[test]
    fn secondary_routes_and_root_share_one_persistent_sidebar() {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut demo = Demo::new(0, false, false);
        for _ in 0..3 {
            frame(&ctx, &mut demo, vec2(1280., 800.), vec![]);
        }
        for (y, dest) in [
            (345., "Preferences"),
            (391., "Glass Component"),
            (345., "Preferences"),
            (143., "Home"),
        ] {
            click(&ctx, &mut demo, pos2(106., y));
            assert_eq!(demo.routes.current_route(), dest, "at y={y}");
        }
        assert_eq!(demo.page, 1);
        assert_eq!(demo.pager.position(), 1.);
        assert_eq!(demo.settings.sub, 0);
    }

    #[test]
    fn sidebar_selection_is_empty_on_about_and_reselecting_settings_goes_back() {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut demo = Demo::new(6, false, false);
        for _ in 0..3 {
            frame(&ctx, &mut demo, vec2(1280., 800.), vec![]);
        }
        assert_eq!(demo.settings.sub, 2);
        assert!(demo.routes.home_active());
        click(&ctx, &mut demo, pos2(106., 281.));
        assert_eq!(demo.settings.sub, 0);
        assert_eq!(demo.page, 4);
        assert!(demo.routes.home_active());
    }

    #[test]
    fn adaptive_overlay_reserves_only_the_expanded_leading_edge() {
        let ctx = Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        let mut demo = Demo::new(0, false, false);
        for (size, wide, gutter, obstruction) in [
            (vec2(420., 860.), false, 0., false),
            (vec2(600., 720.), false, 0., false),
            (vec2(600., 719.), true, 0., true),
            (vec2(840., 1130.), true, 0., true),
            (vec2(1280., 800.), true, 262., false),
            (vec2(820., 600.), true, 0., true),
            (vec2(540., 640.), false, 0., false),
        ] {
            for _ in 0..3 {
                frame(&ctx, &mut demo, size, vec![]);
            }
            assert_eq!(demo.settings.wide, wide, "{size:?}");
            assert_eq!(demo.routes.start_inset, gutter, "{size:?}");
            assert_eq!(
                demo.routes.title_obstruction.is_some(),
                obstruction,
                "{size:?}"
            );
        }
    }
}
