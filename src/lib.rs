// SPDX-License-Identifier: GPL-3.0-only

//! Miuix controls for egui, implemented in native Rust.
//!
//! Import [egui] from this crate when using Miuix as your only dependency.
//! The host supplies fonts. For Chinese text, add a font with the required
//! glyphs to [egui::FontFamily::Proportional] in [egui::FontDefinitions]
//! and call [egui::Context::set_fonts] before the first frame.
//!
//! ```
//! use miuix::{Card, Palette, Preference, Switch, egui};
//!
//! let ctx = egui::Context::default();
//! let mut enabled = true;
//! let _ = ctx.run(Default::default(), |ctx| {
//!     Palette::LIGHT.apply(ctx);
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
pub mod backdrop;
pub mod color;
pub mod color_space;
pub mod controls;
pub mod dialog;
pub mod dismiss;
pub mod easing;
mod generated_textures;
pub mod geometry;
pub mod glass;
pub mod glass_actions;
pub mod glass_controls;
pub mod glass_dialog;
pub mod glass_dropdown_preference;
pub mod glass_effect;
pub mod glass_icon_dropdown;
pub mod glass_panel;
pub mod glass_popup;
pub mod glass_press;
pub mod glass_rail;
pub mod glass_search;
pub mod glass_style;
pub mod haptic;
pub mod icon;
pub mod input;
pub mod list_popup;
pub mod material;
pub mod menus;
pub mod motion;
pub mod nav;
pub mod navigation;
pub mod pager;
pub mod pickers;
pub mod preferences;
mod presented;
pub use generated_textures::generated_texture_images;
pub mod press_feedback;
pub mod ranges;
mod recorded_text;
pub mod scaffold;
pub mod sheets;
pub mod surfaces;
pub mod symbols;
pub mod text;
pub mod theme;
pub mod toolbar;
pub mod typography;
mod velocity;
pub mod window;
pub use window::*;

pub use appbar::{TopAppBar, TopAppBarScroll, TopAppBarState};
pub use backdrop::*;
pub use geometry::{squircle_border, squircle_border_with_extension};
pub use glass::GlassNavigationBar;
pub use glass_controls::*;
pub use glass_popup::{
    GlassDropdownPopup, GlassPopup, GlassPopupAnchor, GlassPopupAnchorContent,
    GlassPopupBackProgress, GlassPopupFilter, GlassPopupFrame, GlassPopupItem, GlassPopupPlacement,
    GlassPopupSizing, GlassPopupVisuals, GlassTransformPopup, place_glass_popup,
    set_glass_popup_filter,
};
pub use glass_style::*;
pub use haptic::{
    HapticEvent, HapticFeedbackType, ScrollBoundary, ScrollEndHaptic, perform_haptic_feedback,
    set_scroll_end_haptic, take_haptic_events, take_haptic_events_for,
};
pub mod glass_top_app_bar;
pub use glass_top_app_bar::*;
pub mod glass_secondary_popup;
pub use glass_secondary_popup::*;
pub mod glass_bottom_sheet;
pub use glass_bottom_sheet::*;
pub use glass_dropdown_preference::GlassDropdownPreference;
pub use glass_effect::*;
pub use glass_icon_dropdown::GlassIconDropdownMenu;
pub use glass_panel::GlassPanel;
pub use glass_press::{
    GlassPress, VisibilityPressGuard, glass_press_scale, remember_visibility_press_guard,
};
pub use glass_rail::GlassNavigationRail;
pub use glass_search::*;
pub use icon::Icon;
pub use surfaces::TabRowState;
pub use symbols::Symbol;
pub use text::*;

pub use actions::{
    BreadcrumbBar, BreadcrumbBarColors, BreadcrumbBarState, BreadcrumbItem, ButtonIcon,
    FloatingActionButton, IconButton, MiuixIndication, join_to_path,
};
pub use color::{
    Checkerboard, ColorPalette, ColorPicker, ColorSlider, HsvChannel, OkLabChannel, OkLchChannel,
};
pub use color_space::*;
pub use controls::{
    Checkbox, CheckboxColors, InfiniteProgressIndicator, ProgressIndicator, RadioButton,
    RadioButtonColors, Slider, SliderColors, SliderHapticEffect, SliderResponse, Switch,
    SwitchColors, ToggleableState,
};
pub use dialog::{DialogMotion, DialogResponse};
pub use dismiss::*;
pub use easing::*;
pub use egui;
pub use glass_actions::*;
pub use glass_dialog::*;
pub use input::{
    AutofillHighlightBrush, PreferenceImeAction, PreferenceKeyboardOptions, PreferenceKeyboardType,
    SearchBar, SearchBarResponse, SearchClearButton, SearchInput, SecureTextField,
    SecureTextFieldPreference, TextField, TextFieldColors, TextFieldLayout, TextFieldOutput,
    TextFieldPreference, TextFieldPreferenceColors, TextObfuscationMode, set_autofilled,
};
pub use list_popup::{ListPopup, ListPopupAlign, OverlayListPopup, PopupLayout};
pub use material::*;
pub use menus::*;
pub use nav::{NavBackStack, NavController};
pub use navigation::{
    FloatingNavigationBar, NavigationBar, NavigationBarDisplayMode, NavigationBarInsets,
    NavigationRail, NavigationRailState, NavigationRailValue,
};
pub use pager::*;
pub use pickers::{NumberPicker, NumberPickerColors};
pub use preferences::*;
pub use press_feedback::{
    PressAnimationSpec, PressFeedback, PressFeedbackType, PressInteraction, PressOrigin, Pressable,
};
pub use ranges::*;
pub use scaffold::*;
pub use sheets::*;
pub use surfaces::{
    Badge, BasicComponentColors, Button, ButtonColors, Card, Dialog, DialogSurfaceScope, Divider,
    HorizontalDivider, Preference, SmallTitle, Snackbar, SnackbarColors, SnackbarData,
    SnackbarEvent, SnackbarHostState, SnackbarResponse, SnackbarResult, TabRow, TabRowColors,
    VerticalDivider,
};
pub use theme::*;
pub use toolbar::*;
