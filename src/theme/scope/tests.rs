// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use crate::{text::content_color, theme::TextStyles};
use egui::{CentralPanel, RawInput, Theme};

fn check_ink(ui: &mut Ui, expected: Color32) {
    assert_eq!(content_color(ui), expected);
    let label = crate::Text::new("Label").layout(ui, egui::Vec2::INFINITY);
    assert_eq!(label.galley.job.sections[0].format.color, expected);
    let mut tint = None;
    ui.add(crate::Icon::from_painter(None, |_, _, color| tint = color));
    assert_eq!(tint, Some(expected));
}

#[test]
fn bare_host_keeps_readable_ink_until_a_surface_paints_a_background() {
    for host in [Palette::DARK, Palette::LIGHT] {
        let ctx = Context::default();
        let _ = ctx.run(Default::default(), |ctx| {
            ctx.set_visuals(if host.dark {
                egui::Visuals::dark()
            } else {
                egui::Visuals::light()
            });
            CentralPanel::default().show(ctx, |ui| {
                assert_eq!(Palette::installed(ui), None);
                check_ink(ui, host.on_background);
                for child in [Colors::fixed(false), Colors::fixed(true)] {
                    child.scope(ui, |ui| {
                        assert_eq!(Colors::installed(ui), Some(child));
                        check_ink(ui, host.on_background);
                        crate::Surface::new().show(ui, |ui| check_ink(ui, child.on_surface));
                        check_ink(ui, host.on_background);
                    });
                }
                check_ink(ui, host.on_background);
            });
        });
    }
}

#[test]
fn only_an_installed_palette_supplies_the_global_surface_override() {
    let host = Palette::DARK;
    assert_ne!(host.on_background, host.on_surface);
    for installed in [false, true] {
        let ctx = Context::default();
        let _ = ctx.run(Default::default(), |ctx| {
            if installed {
                host.apply(ctx);
            } else {
                let mut visuals = egui::Visuals::dark();
                visuals.override_text_color = Some(host.on_surface);
                ctx.set_visuals(visuals);
            }
            CentralPanel::default().show(ctx, |ui| {
                assert_eq!(ui.visuals().override_text_color, Some(host.on_surface));
                assert_eq!(Palette::installed(ui), installed.then_some(host));
                let expected = if installed {
                    host.on_background
                } else {
                    host.on_surface
                };
                check_ink(ui, expected);
                Colors::fixed(false).scope(ui, |ui| check_ink(ui, expected));
                check_ink(ui, expected);
            });
        });
    }
}

#[test]
fn color_only_scope_inherits_explicit_ink_and_controller_content() {
    use crate::{GlassSurface, Surface, with_content_color};

    let ctx = Context::default();
    ctx.set_visuals(egui::Visuals::dark());
    let _ = ctx.run(Default::default(), |ctx| {
        CentralPanel::default().show(ctx, |ui| {
            with_content_color(ui, Color32::RED, |ui| {
                Colors::fixed(false).scope(ui, |ui| check_ink(ui, Color32::RED));
            });
            ui.scope(|ui| {
                ui.visuals_mut().override_text_color = Some(Color32::RED);
                Colors::fixed(true).scope(ui, |ui| check_ink(ui, Color32::RED));
            });
            let mut colors = Colors::fixed(true);
            colors.on_background = Color32::GREEN;
            colors.on_surface = Color32::BLUE;
            colors.on_surface_container = Color32::YELLOW;
            ThemeController {
                mode: ColorSchemeMode::Dark,
                dark: colors,
                ..Default::default()
            }
            .scope(ui, |ui| {
                check_ink(ui, colors.on_background);
                Surface::new().show(ui, |ui| check_ink(ui, colors.on_surface));
                GlassSurface::new().show(ui, |ui| check_ink(ui, colors.on_surface_container));
                Colors::fixed(false).scope(ui, |ui| check_ink(ui, colors.on_background));
            });
            check_ink(ui, Palette::DARK.on_background);
        });
    });
}

#[test]
fn nested_controller_and_color_only_scopes_restore_ink_materials_and_roles() {
    let ctx = Context::default();
    let root = ThemeController {
        mode: ColorSchemeMode::Light,
        ..Default::default()
    };
    root.apply(&ctx);
    let preview = ThemeController {
        mode: ColorSchemeMode::MonetDark,
        key_color: Some(Color32::RED),
        ..Default::default()
    };
    let mut inner = Colors::fixed(false);
    inner.primary = Color32::GREEN;
    let _ = ctx.run(Default::default(), |ctx| {
        CentralPanel::default().show(ctx, |ui| {
            let outer = ui.visuals().clone();
            let styles = TextStyles::of(ui);
            preview.scope(ui, |ui| {
                let dark = preview.resolve(ctx);
                assert_eq!(Colors::of(ui), dark);
                assert_eq!(Palette::of(ui), Palette::from(dark));
                assert_eq!(content_color(ui), dark.on_background);
                assert!(ui.visuals().dark_mode);
                inner.scope(ui, |ui| {
                    ui.vertical(|ui| {
                        assert_eq!(ColorSchemeMode::of(ui), Some(preview.mode));
                        assert!(Colors::of(ui).is_dynamic());
                        assert_eq!(Palette::of(ui).primary, inner.primary);
                        assert_eq!(Colors::of(ui).slider_background, inner.slider_background);
                        assert_eq!(content_color(ui), dark.on_background);
                        assert_eq!(TextStyles::of(ui), styles);
                        assert!(!ui.visuals().dark_mode);
                        assert_eq!(Colors::installed_in(ctx), Some(root.light));
                    });
                });
                assert_eq!(Colors::of(ui), dark);
                assert!(ui.visuals().dark_mode);
            });
            assert_eq!(ColorSchemeMode::of(ui), Some(root.mode));
            assert_eq!(Colors::of(ui), root.light);
            assert_eq!(ui.visuals(), &outer);
        });
    });
}

#[test]
fn system_changes_are_visible_in_the_same_pass_and_explicit_overrides_win() {
    let ctx = Context::default();
    for mode in [ColorSchemeMode::System, ColorSchemeMode::MonetSystem] {
        let controller = ThemeController {
            mode,
            ..Default::default()
        };
        for theme in [Theme::Light, Theme::Dark, Theme::Light] {
            let input = RawInput {
                system_theme: Some(theme),
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                let palette = controller.apply(ctx);
                assert_eq!(palette.dark, theme == Theme::Dark);
                CentralPanel::default().show(ctx, |ui| {
                    let active = Colors::of(ui);
                    assert_eq!(active.dark, palette.dark);
                    assert_eq!(active.is_dynamic(), mode.is_dynamic());
                    assert_eq!(active, Colors::installed_in(ctx).unwrap());
                    let opposite = ThemeController {
                        is_dark: Some(!palette.dark),
                        ..controller
                    };
                    opposite.scope(ui, |ui| {
                        assert_eq!(ColorSchemeMode::of(ui), Some(mode));
                        assert_ne!(Colors::of(ui).dark, active.dark);
                    });
                    assert_eq!(Colors::of(ui), active);
                });
            });
        }
    }
}

#[test]
fn identical_reapplication_keeps_the_shared_style_and_standalone_roles_clear_the_mode() {
    let ctx = Context::default();
    let generated = Colors::platform_dynamic(false);
    let theme = ThemeController {
        mode: ColorSchemeMode::Light,
        light: generated,
        ..Default::default()
    };
    theme.apply(&ctx);
    let style = ctx.style();
    theme.apply(&ctx);
    assert!(std::sync::Arc::ptr_eq(&style, &ctx.style()));
    assert!(!Colors::installed_in(&ctx).unwrap().is_dynamic());
    for _ in 0..4 {
        let _ = ctx.run(Default::default(), |ctx| {
            theme.apply(ctx);
        });
    }
    assert!(!ctx.has_requested_repaint());
    generated.apply(&ctx);
    assert!(ctx.has_requested_repaint());
    let _ = ctx.run(Default::default(), |ctx| {
        CentralPanel::default().show(ctx, |ui| {
            assert_eq!(ColorSchemeMode::of(ui), None);
            assert_eq!(Colors::of(ui), generated);
        });
    });
}

#[test]
fn controller_reuses_effective_spec_and_bounds_seed_storage_per_appearance() {
    use crate::theme::{ThemeColorSpec, ThemePaletteStyle};
    let ctx = Context::default();
    let count = || ctx.data(|d| d.len());
    let initial = count();
    for dark in [false, true] {
        let mut theme = ThemeController {
            mode: ColorSchemeMode::MonetSystem,
            is_dark: Some(dark),
            key_color: Some(Color32::RED),
            palette_style: ThemePaletteStyle::Rainbow,
            ..Default::default()
        };
        let base = count();
        let first = theme.resolve(&ctx);
        theme.color_spec = ThemeColorSpec::Spec2025;
        assert_eq!(theme.resolve(&ctx), first);
        assert_eq!(count(), base + 1);
        for seed in [Color32::BLUE, Color32::RED, Color32::GREEN, Color32::BLUE] {
            theme.key_color = Some(seed);
            assert_eq!(
                theme.resolve(&ctx),
                Colors::from_seed(seed, theme.color_spec, theme.palette_style, dark)
            );
            assert_eq!(count(), base + 2);
        }
    }
    assert_eq!(count(), initial + 4);
}
