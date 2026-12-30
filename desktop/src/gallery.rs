// SPDX-License-Identifier: GPL-3.0-only

use crate::preview;
use egui::{
    Align, Color32 as C, Context, FontDefinitions, FontFamily, Frame, Layout, RichText, Ui, vec2,
};
use miuix::*;
use std::path::Path;

const SWATCHES: [C; 7] = [
    Palette::LIGHT.primary,
    C::from_rgb(104, 95, 238),
    C::from_rgb(170, 87, 222),
    C::from_rgb(234, 74, 130),
    C::from_rgb(239, 103, 54),
    C::from_rgb(31, 177, 111),
    C::from_rgb(16, 163, 179),
];
const TABS: [&str; 3] = ["外观", "输入", "导航"];

#[derive(Clone, Copy, PartialEq)]
struct Settings {
    dark: bool,
    date: bool,
    reduced: bool,
    time: (i32, i32),
    brightness: f32,
    accent: C,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            dark: false,
            date: true,
            reduced: false,
            time: (8, 16),
            brightness: 86.,
            accent: SWATCHES[0],
        }
    }
}

#[derive(Clone, Copy)]
enum Popup {
    Reset,
    Time((i32, i32)),
    Color(C),
    Confirm,
}

pub struct Gallery {
    pub demo: Option<crate::demo::Demo>,
    pub page: usize,
    settings: Settings,
    popup: Option<Popup>,
    message: Option<Snackbar>,
    query: String,
    name: String,
    checked: [bool; 3],
    choice: usize,
    progress: f32,
    bars: crate::bars::Bars,
    dest: usize,
    depth: usize,
    count: u32,
}

fn fonts(ctx: &Context) {
    let chosen = std::env::var_os("MIUIX_FONT").map(std::path::PathBuf::from);
    install_fonts(ctx, chosen.as_deref(), |p| std::fs::read(p).ok());
}

fn install_fonts(ctx: &Context, chosen: Option<&Path>, read: impl Fn(&Path) -> Option<Vec<u8>>) {
    use miuix::typography::{FontWeight, font_from_bytes};
    // egui parses every registered face on first use, including optional
    // weights. Skip damaged files before handing it the definitions.
    let load = |path: &Path| font_from_bytes(read(path)?, 0);
    let paths = [
        "C:/Windows/Fonts/MiSans-Medium.ttf",
        "C:/Windows/Fonts/msyh.ttc",
        "C:/Windows/Fonts/simhei.ttf",
        "/System/Library/Fonts/PingFang.ttc",
        "/System/Library/Fonts/STHeiti Light.ttc",
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
    ];
    if let Some((path, data, explicit)) = chosen
        .into_iter()
        .map(|p| (p, true))
        .chain(paths.into_iter().map(|s| (Path::new(s), false)))
        .find_map(|(p, explicit)| load(p).map(|data| (p, data, explicit)))
    {
        let mut fonts = FontDefinitions::default();
        fonts.font_data.insert("CJK".into(), data.into());
        for family in [FontFamily::Proportional, FontFamily::Monospace] {
            let stack = fonts.families.entry(family.clone()).or_default();
            if family == FontFamily::Proportional {
                stack.insert(0, "CJK".into());
            } else {
                stack.push("CJK".into());
            }
        }
        if let Some(data) = load(Path::new("C:/Windows/Fonts/seguisym.ttf")) {
            fonts.font_data.insert("Symbols".into(), data.into());
            fonts
                .families
                .entry(FontFamily::Proportional)
                .or_default()
                .push("Symbols".into());
        }
        if let Some(data) = load(Path::new("C:/Windows/Fonts/MiSans-Demibold.ttf")) {
            fonts
                .font_data
                .insert("MiSans-Demibold".into(), data.into());
            fonts.families.insert(
                FontFamily::Name("Miuix Subtitle".into()),
                vec!["MiSans-Demibold".into(), "CJK".into()],
            );
        }
        let mut text = fonts.families[&FontFamily::Proportional].clone();
        // ForegroundBlurDemo alone requests Black. Use an explicit MIUIX_FONT
        // as-is, otherwise prefer Heavy if installed. Leaving the family
        // unregistered falls back to the ordinary bold typography stack.
        let foreground = crate::effects::foreground_family();
        if explicit {
            fonts.families.insert(foreground, text.clone());
        } else if let Some(data) = load(Path::new("C:/Windows/Fonts/MiSans-Heavy.ttf")) {
            fonts.font_data.insert("MiSans-Heavy".into(), data.into());
            let mut stack = text.clone();
            stack.insert(0, "MiSans-Heavy".into());
            fonts.families.insert(foreground, stack);
        }
        if path.ends_with("MiSans-Medium.ttf") {
            fonts
                .families
                .insert(miuix::typography::navigation_family(), text.clone());
            fonts
                .families
                .insert(FontWeight::Medium.family(), text.clone());
            fonts
                .families
                .insert(FontWeight::Normal.family(), text.clone());
            // A single explicit font also overrides the control face. Keep
            // the text scale and navigation captions on the system stack.
            if !explicit && let Some(data) = load(&path.with_file_name("MiSans-Regular.ttf")) {
                fonts.font_data.insert("MiSans-Regular".into(), data.into());
                let mut regular = text.clone();
                regular.insert(0, "MiSans-Regular".into());
                fonts
                    .families
                    .insert(miuix::typography::control_family(), regular);
            }
        }
        if path.ends_with("MiSans-Medium.ttf")
            && !explicit
            && let Some(data) = load(&path.with_file_name("MiSans-Semibold.ttf"))
        {
            fonts
                .font_data
                .insert("MiSans-Semibold".into(), data.into());
            let mut stack = text.clone();
            stack.insert(0, "MiSans-Semibold".into());
            fonts.families.insert(FontWeight::Semibold.family(), stack);
        }
        if let Some(data) = load(Path::new("C:/Windows/Fonts/MiSans-Bold.ttf")) {
            fonts.font_data.insert("MiSans-Bold".into(), data.into());
            text.insert(0, "MiSans-Bold".into());
            fonts.families.insert(FontWeight::Bold.family(), text);
        }
        ctx.set_fonts(fonts);
    }
}

fn title(ui: &mut Ui, s: &str) {
    ui.label(RichText::new(s).size(21.).strong());
    ui.add_space(15.);
}

fn switch(ui: &mut Ui, label: &str, detail: &str, state: &mut bool) {
    let row = Preference::new(label)
        .summary(detail)
        .clickable()
        .show(ui, |ui| ui.add(Switch::new(state)));
    if row.response.clicked() && !row.inner.changed() {
        *state = !*state;
    }
}

impl Gallery {
    pub fn new(ctx: &Context, dark: bool) -> Self {
        miuix::set_popup_filter(ctx, crate::gpu::nav_filter);
        miuix::set_glass_popup_filter(ctx, crate::gpu::popup_filter);
        fonts(ctx);
        let s = Self {
            demo: None,
            page: 0,
            settings: Settings {
                dark,
                ..Default::default()
            },
            popup: None,
            message: None,
            query: String::new(),
            name: String::new(),
            checked: [true, false, true],
            choice: 0,
            progress: 0.60,
            bars: Default::default(),
            dest: 0,
            depth: 3,
            count: 3,
        };
        s.theme(ctx);
        s
    }

    fn theme(&self, ctx: &Context) {
        let s = self.settings;
        let mut p = if s.dark {
            Palette::DARK
        } else {
            Palette::LIGHT
        };
        if s.accent != SWATCHES[0] {
            p = p.accent(s.accent);
            let [r, g, b, _] = s.accent.to_array();
            if 299 * r as u32 + 587 * g as u32 + 114 * b as u32 > 164000 {
                p.on_primary = C::BLACK;
            }
        }
        p.apply(ctx);
        ctx.style_mut(|style| {
            style.animation_time = if s.reduced { 0. } else { 0.16 };
            style.spacing.item_spacing = vec2(12., 0.);
        });
        ctx.request_repaint();
    }

    pub fn show(&mut self, ctx: &Context) {
        if let Some(demo) = self.demo.as_mut() {
            return demo.show(ctx);
        }
        let old = self.settings;
        let narrow = ctx.screen_rect().width() < 790.;
        if narrow {
            egui::TopBottomPanel::bottom("app-nav")
                .frame(Frame::NONE.fill(ctx.style().visuals.panel_fill))
                .exact_height(75.)
                .show(ctx, |ui| {
                    ui.add(
                        GlassNavigationBar::new(&mut self.page, &TABS)
                            .horizontal_margin(24.)
                            .backdrop(Palette::of(ui).page_surface)
                            .icon_painter(|p, i, r, c, _| {
                                [Symbol::Wallpaper, Symbol::Custom, Symbol::VerticalSplit][i]
                                    .paint(p, r, c)
                            }),
                    );
                });
        }
        let margin = if narrow { 18 } else { 38 };
        egui::CentralPanel::default()
            .frame(
                Frame::NONE
                    .fill(ctx.style().visuals.panel_fill)
                    .inner_margin(egui::Margin::symmetric(margin, 24)),
            )
            .show(ctx, |ui| {
                let p = Palette::of(ui);
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(38., 38.), egui::Sense::hover());
                    geometry::fill_squircle(ui.painter(), r, 11., p.primary);
                    let points = [(10., 27.), (10., 11.), (19., 22.), (28., 11.), (28., 27.)]
                        .map(|(x, y)| r.min + vec2(x, y));
                    ui.painter()
                        .line(points.to_vec(), egui::Stroke::new(3.6_f32, p.on_primary));
                    ui.label(RichText::new("Miuix").size(31.).strong());
                    if !narrow {
                        ui.label(RichText::new("Rust").size(17.).color(p.foreground_variant));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            // Right-align the group without reversing its reading order.
                            ui.allocate_ui_with_layout(
                                vec2(330., 45.),
                                Layout::left_to_right(Align::Center),
                                |ui| ui.add(TabRow::new(&mut self.page, &TABS)),
                            );
                        });
                    }
                });

                ui.add_space(if narrow { 20. } else { 30. });
                egui::ScrollArea::vertical()
                    .id_salt(("page", self.page))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.x = 24.;
                        if self.page == 2 {
                            let pad = ((ui.available_width() - 632.) / 2.).max(0.) as i8;
                            Frame::NONE
                                .inner_margin(egui::Margin::symmetric(pad, 0))
                                .show(ui, |ui| self.bars.show(ui));
                            ui.add_space(26.);
                        }
                        if narrow {
                            self.column(ui, 0);
                            ui.add_space(24.);
                            self.column(ui, 1);
                        } else {
                            ui.columns(2, |cols| {
                                self.column(&mut cols[0], 0);
                                self.column(&mut cols[1], 1);
                            });
                        }
                        ui.add_space(12.);
                    });
            });
        self.dialog(ctx);
        if let Some(message) = &mut self.message
            && message.show(ctx).finished
        {
            self.message = None;
        }
        if old != self.settings {
            self.theme(ctx);
        }
    }

    fn column(&mut self, ui: &mut Ui, side: usize) {
        ui.spacing_mut().item_spacing.x = 12.;
        ui.push_id((self.page, side), |ui| match (self.page, side) {
            (0, 0) => self.preview(ui),
            (0, _) => self.preferences(ui),
            (1, 0) => self.form(ui),
            (1, _) => self.values(ui),
            (2, 0) => self.nav(ui),
            _ => self.actions(ui),
        });
    }

    fn preview(&mut self, ui: &mut Ui) {
        title(ui, "锁屏预览");
        let s = &mut self.settings;
        preview::wallpaper(ui, s.time, s.date, s.brightness);
        ui.add_space(18.);
        Card::new().padding(20).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("预览亮度").size(17.));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!("{:.0}%", s.brightness))
                            .size(16.)
                            .color(Palette::of(ui).foreground_variant),
                    );
                });
            });
            ui.add_space(16.);
            ui.add(Slider::new(&mut s.brightness, 0.0..=100.0));
        });
    }

    fn preferences(&mut self, ui: &mut Ui) {
        title(ui, "个性化");
        let s = &mut self.settings;
        Card::new().show(ui, |ui| {
            switch(ui, "深色模式", "使用深色背景和浅色文字", &mut s.dark);
            switch(ui, "显示日期", "在时间下方显示月日和星期", &mut s.date);
            switch(
                ui,
                "减少动态效果",
                "关闭开关和选项卡的过渡动画",
                &mut s.reduced,
            );
        });
        ui.add_space(18.);
        Card::new().padding(20).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("主题色").size(17.));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let color = Palette::of(ui).primary;
                    if ui
                        .add(
                            egui::Label::new(RichText::new("自定义  ›").size(15.).color(color))
                                .sense(egui::Sense::click()),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        self.popup = Some(Popup::Color(s.accent));
                    }
                });
            });
            ui.add_space(18.);
            ui.add(ColorPalette::new(&mut s.accent, &SWATCHES));
        });
        ui.add_space(20.);
        ui.horizontal(|ui| {
            let w = (ui.available_width() - 12.) / 2.;
            if ui.add(Button::new("恢复默认").width(w)).clicked() {
                self.popup = Some(Popup::Reset);
            }
            if ui.add(Button::new("调整时间").primary().width(w)).clicked() {
                self.popup = Some(Popup::Time(s.time));
            }
        });
    }

    fn form(&mut self, ui: &mut Ui) {
        title(ui, "搜索与选择");
        Card::new().padding(16).show(ui, |ui| {
            ui.add(SearchBar::new(&mut self.query).hint("搜索通知类别"));
            ui.add_space(6.);
            let mut visible = 0;
            for (i, &category) in ["日程提醒", "系统更新", "应用消息"].iter().enumerate()
            {
                if !category.contains(self.query.trim()) {
                    continue;
                }
                visible += 1;
                ui.push_id(i, |ui| {
                    let checked = &mut self.checked[i];
                    let row = Preference::new(category)
                        .clickable()
                        .show(ui, |ui| ui.add(Checkbox::new(checked)));
                    if row.response.clicked() && !row.inner.changed() {
                        *checked = !*checked;
                    }
                });
            }
            if visible == 0 {
                ui.add_space(14.);
                ui.label("没有匹配的类别");
            }
        });
        ui.add_space(18.);
        Card::new().show(ui, |ui| {
            ui.add(SmallTitle::new("通知方式"));
            for (i, &option) in ["横幅和声音", "仅横幅", "静默"].iter().enumerate() {
                let row = Preference::new(option)
                    .clickable()
                    .show(ui, |ui| ui.add(RadioButton::new(i == self.choice)));
                if row.response.clicked() || row.inner.clicked() {
                    self.choice = i;
                }
            }
        });
    }

    fn values(&mut self, ui: &mut Ui) {
        title(ui, "输入与反馈");
        Card::new().padding(20).show(ui, |ui| {
            ui.label(RichText::new("配置名称").size(17.));
            ui.add_space(14.);
            ui.add(TextField::new(&mut self.name).hint("为这组设置命名"));
            ui.add_space(16.);
            let w = ui.available_width();
            if ui
                .add_enabled(
                    !self.name.trim().is_empty(),
                    Button::new("预览通知").width(w).primary(),
                )
                .clicked()
            {
                self.popup = Some(Popup::Confirm);
            }
        });
        ui.add_space(18.);
        Card::new().padding(20).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.add(ProgressIndicator::new(self.progress).circular().width(44.));
                ui.label(RichText::new(format!("进度   {:.0}%", self.progress * 100.)).size(17.));
            });
            ui.add_space(20.);
            ui.add(ProgressIndicator::new(self.progress));
            ui.add_space(24.);
            ui.add(
                Slider::new(&mut self.progress, 0.0..=1.0)
                    .steps(9)
                    .show_key_points(true),
            );
        });
    }

    fn nav(&mut self, ui: &mut Ui) {
        title(ui, "玻璃导航栏");
        let labels = ["Home", "Icon", "Color", "TextStyle", "Settings"];
        let icons = [
            Symbol::HomeFill,
            Symbol::Photos,
            Symbol::DecorationMaintenance,
            Symbol::Book,
            Symbol::SettingsFill,
        ];
        Card::new().show(ui, |ui| {
            ui.add_space(20.);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new(labels[self.dest]).size(21.));
            });
            ui.add_space(20.);
            ui.add(
                GlassNavigationBar::new(&mut self.dest, &labels)
                    .horizontal_margin(24.)
                    .backdrop(Palette::of(ui).surface)
                    .icon_painter(|p, i, r, c, _| icons[i].paint(p, r, c)),
            );
        });
        ui.add_space(18.);
        title(ui, "侧边导航");
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), 444.),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.add(
                    NavigationRail::new(&mut self.dest, &labels)
                        .icon_painter(|p, i, r, c, _| icons[i].paint(p, r, c)),
                );
                ui.label(RichText::new(labels[self.dest]).size(22.));
            },
        );
    }
    fn actions(&mut self, ui: &mut Ui) {
        title(ui, "路径与操作");
        Card::new().padding(18).show(ui, |ui| {
            let mut selected = None;
            let paths = ["图片", "旅行", "山海"];
            ui.add(BreadcrumbBar::new(&paths[..self.depth], &mut selected));
            if let Some(i) = selected {
                self.depth = i + 1;
            }
            ui.add_space(16.);
            if self.depth < paths.len() {
                if ui.add(Button::new(paths[self.depth])).clicked() {
                    self.depth += 1;
                }
            } else {
                ui.label(
                    RichText::new("已到达最后一级，可点击上方路径返回")
                        .size(14.)
                        .color(Palette::of(ui).foreground_variant),
                );
            }
        });
        ui.add_space(18.);
        Card::new().padding(20).show(ui, |ui| {
            ui.allocate_ui_with_layout(
                vec2(ui.available_width(), 64.),
                Layout::left_to_right(Align::Center),
                |ui| {
                    let reset = ui.add(IconButton::new("↺", "清空计数").size(46.));
                    if reset.clicked() {
                        self.count = 0;
                    }
                    if self.count > 0 {
                        Badge::new(&self.count.to_string()).paint_on(ui, reset.rect);
                    }
                    ui.label(RichText::new("消息计数").size(17.));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(
                                FloatingActionButton::new("+", "添加消息")
                                    .primary()
                                    .size(54.),
                            )
                            .clicked()
                        {
                            self.count = self.count.saturating_add(1);
                            self.message =
                                Some(Snackbar::new(format!("已添加第 {} 条消息", self.count)));
                        }
                    });
                },
            );
        });
    }

    fn dialog(&mut self, ctx: &Context) {
        let Some(mut popup) = self.popup else { return };
        let title = match popup {
            Popup::Reset => "恢复默认外观？",
            Popup::Time(_) => "调整预览时间",
            Popup::Color(_) => "自定义主题色",
            Popup::Confirm => "通知预览",
        };
        let mut save = false;
        let mut cancel = false;
        let response = Dialog::new(title).show(ctx, |ui| {
            match &mut popup {
                Popup::Reset => {
                    ui.label(RichText::new("时间、主题色和亮度等设置将恢复为初始值。").size(15.));
                }
                Popup::Color(c) => {
                    ui.add(ColorPicker::new(c));
                }
                Popup::Time((h, m)) => {
                    ui.horizontal(|ui| {
                        let w = (ui.available_width() - 44.) * 0.5;
                        ui.add(NumberPicker::new(h, 0..=23).width(w));
                        ui.label(RichText::new(":").size(22.));
                        ui.add(NumberPicker::new(m, 0..=59).width(w));
                    });
                }
                Popup::Confirm => {
                    let text = format!(
                        "{}  ·  {} 个类别  ·  {}",
                        self.name.trim(),
                        self.checked.iter().filter(|&&c| c).count(),
                        ["横幅和声音", "仅横幅", "静默"][self.choice]
                    );
                    ui.label(RichText::new(text).size(16.));
                }
            }
            ui.add_space(22.);
            ui.horizontal(|ui| {
                let w = (ui.available_width() - ui.spacing().item_spacing.x) * 0.5;
                cancel = ui.add(Button::new("取消").width(w)).clicked();
                save = ui.add(Button::new("确定").primary().width(w)).clicked();
            });
        });
        self.popup = if save {
            let text = match popup {
                Popup::Reset => {
                    self.settings = Settings::default();
                    "已恢复默认外观"
                }
                Popup::Time(t) => {
                    self.settings.time = t;
                    "已调整预览时间"
                }
                Popup::Color(c) => {
                    self.settings.accent = c;
                    "已应用主题色"
                }
                Popup::Confirm => "预览结束",
            };
            self.message = Some(Snackbar::new(text));
            None
        } else if cancel || response.should_close() {
            None
        } else {
            Some(popup)
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, PointerButton, Pos2, RawInput, Rect, pos2};

    #[test]
    fn only_a_usable_font_override_disables_the_system_weight_search() {
        use miuix::typography::{FontWeight, control_family};
        let defaults = FontDefinitions::default();
        let valid = &defaults.font_data["Hack"].font;
        for available in [false, true] {
            let ctx = Context::default();
            let custom = Path::new("local/MiSans-Medium.ttf");
            install_fonts(&ctx, Some(custom), |p| {
                if p == custom && !available || p.ends_with("MiSans-Bold.ttf") {
                    Some(vec![0; 16])
                } else if p == custom
                    || p.ends_with("MiSans-Medium.ttf")
                    || p.ends_with("MiSans-Regular.ttf")
                    || p.ends_with("MiSans-Semibold.ttf")
                {
                    Some(valid.to_vec())
                } else {
                    None
                }
            });
            let _ = ctx.run(Default::default(), |ctx| {
                ctx.fonts(|fonts| {
                    let lock = fonts.lock();
                    let defs = lock.fonts.definitions();
                    assert_eq!(defs.families[&FontFamily::Proportional][0], "CJK");
                    assert!(defs.families.contains_key(&FontWeight::Normal.family()));
                    assert!(!defs.families.contains_key(&FontWeight::Bold.family()));
                    assert_eq!(defs.families.contains_key(&control_family()), !available);
                    assert_eq!(
                        defs.families.contains_key(&FontWeight::Semibold.family()),
                        !available
                    );
                    assert_eq!(
                        defs.families
                            .contains_key(&crate::effects::foreground_family()),
                        available
                    );
                });
            });
        }
    }

    fn frame(app: &mut Gallery, ctx: &Context, size: egui::Vec2, events: Vec<Event>) {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            events,
            ..Default::default()
        };
        let out = ctx.run(input, |ctx| app.show(ctx));
        assert!(!out.shapes.is_empty());
        assert!(out.shapes.iter().all(|s| s.clip_rect.is_finite()));
    }

    fn click(x: f32, y: f32) -> Vec<Event> {
        let pos = pos2(x, y);
        let press = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        vec![Event::PointerMoved(pos), press(true), press(false)]
    }

    #[test]
    fn desktop_interactions_change_theme_and_navigate() {
        let ctx = Context::default();
        let mut app = Gallery::new(&ctx, false);
        let size = vec2(960., 646.);
        frame(&mut app, &ctx, size, vec![]);
        frame(&mut app, &ctx, size, click(875., 176.));
        assert!(app.settings.dark);
        assert!(ctx.style().visuals.dark_mode);
        frame(&mut app, &ctx, size, click(752., 47.));
        assert_eq!(app.page, 1);
        frame(&mut app, &ctx, size, click(862., 47.));
        assert_eq!(app.page, 2);
        frame(&mut app, &ctx, size, click(642., 47.));
        assert_eq!(app.page, 0);
    }

    #[test]
    fn all_pages_and_dialogs_fit_compact_windows() {
        let ctx = Context::default();
        let mut app = Gallery::new(&ctx, true);
        for page in 0..3 {
            app.page = page;
            frame(&mut app, &ctx, vec2(390., 480.), vec![]);
        }
        for popup in [
            Popup::Time((0, 59)),
            Popup::Color(C::RED),
            Popup::Confirm,
            Popup::Reset,
        ] {
            app.popup = Some(popup);
            for _ in 0..2 {
                frame(&mut app, &ctx, vec2(390., 480.), vec![]);
            }
            assert!(app.popup.is_some());
        }
    }
}
