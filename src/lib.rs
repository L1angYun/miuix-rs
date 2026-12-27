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
pub mod color;
pub mod color_space;
pub mod controls;
pub mod dismiss;
pub mod easing;
pub mod geometry;
pub mod glass;
pub mod glass_actions;
pub mod glass_controls;
pub mod glass_dialog;
pub mod glass_popup;
pub mod glass_rail;
pub mod glass_search;
pub mod input;
pub mod material;
pub mod menus;
pub mod motion;
pub mod nav;
pub mod navigation;
pub mod pager;
pub mod pickers;
pub mod preferences;
pub mod press_feedback;
pub mod ranges;
pub mod scaffold;
pub mod sheets;
pub mod surfaces;
pub mod symbols;
pub mod theme;
pub mod toolbar;
pub mod typography;

pub use appbar::TopAppBar;
pub use glass::GlassNavigationBar;
pub use glass_controls::*;
pub use glass_popup::GlassPopup;
pub use glass_rail::GlassNavigationRail;
pub use glass_search::*;
pub use symbols::Symbol;

pub use actions::{BreadcrumbBar, FloatingActionButton, IconButton};
pub use color::{ColorPalette, ColorPicker};
pub use color_space::*;
pub use controls::{Checkbox, ProgressIndicator, RadioButton, Slider, Switch};
pub use dismiss::*;
pub use easing::*;
pub use egui;
pub use glass_actions::*;
pub use glass_dialog::*;
pub use input::{SearchBar, SearchClearButton, TextField};
pub use material::*;
pub use menus::*;
pub use nav::{NavBackStack, NavController};
pub use navigation::{
    FloatingNavigationBar, NavigationBar, NavigationBarDisplayMode, NavigationRail,
};
pub use pager::*;
pub use pickers::NumberPicker;
pub use preferences::*;
pub use press_feedback::PressFeedbackType;
pub use ranges::*;
pub use scaffold::*;
pub use sheets::*;
pub use surfaces::{
    Badge, Button, Card, Dialog, Divider, Preference, SmallTitle, Snackbar, SnackbarResponse,
    TabRow,
};
pub use theme::*;
pub use toolbar::*;
