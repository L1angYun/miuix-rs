// SPDX-License-Identifier: GPL-3.0-only

//! Miuix controls for egui, implemented in native Rust.
//!
//! ```
//! use miuix::{Card, Palette, Preference, Switch};
//!
//! let ctx = egui::Context::default();
//! Palette::LIGHT.apply(&ctx);
//! let mut enabled = true;
//! let _ = ctx.run(Default::default(), |ctx| {
//!     egui::CentralPanel::default().show(ctx, |ui| {
//!         Card::new().show(ui, |ui| {
//!             Preference::new("Notifications").show(ui, |ui| {
//!                 ui.add(Switch::new(&mut enabled));
//!             });
//!         });
//!     });
//! });
//! ```
#![forbid(unsafe_code)]

pub mod actions;
pub mod appbar;
pub use appbar::TopAppBar;
pub mod color;
pub mod controls;
pub mod geometry;
pub mod glass;
pub mod symbols;
pub use glass::GlassNavigationBar;
pub use symbols::Symbol;
pub mod input;
pub mod motion;
pub mod navigation;
pub mod pickers;
pub mod surfaces;
pub mod theme;

pub use actions::{BreadcrumbBar, FloatingActionButton, IconButton};
pub use color::{ColorPalette, ColorPicker};
pub use controls::{Checkbox, ProgressIndicator, RadioButton, Slider, Switch};
pub use input::{SearchBar, TextField};
pub use navigation::{
    FloatingNavigationBar, NavigationBar, NavigationBarDisplayMode, NavigationRail,
};
pub use pickers::NumberPicker;
pub use surfaces::{
    Badge, Button, Card, Dialog, Divider, Preference, SmallTitle, Snackbar, SnackbarResponse,
    TabRow,
};
pub use theme::Palette;
pub mod ranges;
pub use egui;
pub use ranges::*;
pub mod sheets;
pub use sheets::*;
pub mod preferences;
pub use preferences::*;
pub mod menus;
pub use menus::*;
pub mod nav;
pub use nav::{NavBackStack, NavController};
pub mod scaffold;
pub use scaffold::*;
pub mod toolbar;
pub use toolbar::*;
