// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Native equivalents of the example BlurSection.kt controls.
use crate::settings::about::effect::{Clock, Field};
use egui::{
    Align, Color32, Context, Id, Rect, Sense, TextureHandle, TextureId, Ui, Vec2, pos2, vec2,
};
use miuix::{
    Card, EdgeLightSource, EdgePeak, EdgeStroke, GlassDropdownPreference, GlassEffect, GlassShape,
    SliderPreference, SmallTitle, SwitchPreference,
    geometry::squircle_points,
    typography::{TextStyle, TextStyles, paint_galley},
};
use std::sync::{Arc, OnceLock};

#[derive(Clone, Copy, Debug)]
pub struct Config {
    pub radius: f32,
    pub direction: usize,
    pub start: f32,
    pub end: f32,
    pub curve: f32,
    pub noise: f32,
    pub brightness: f32,
    pub contrast: f32,
    pub saturation: f32,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            radius: 20.,
            direction: 1,
            start: 0.,
            end: 1.,
            curve: 1.,
            noise: 0.,
            brightness: 0.,
            contrast: 1.,
            saturation: 1.,
        }
    }
}
impl Config {
    pub fn get(ctx: &Context) -> Self {
        ctx.data(|d| {
            d.get_temp::<Self>(Id::new("blur-configuration"))
                .unwrap_or_default()
        })
    }
}

// ColorBlendToken.kt order for the two backdrop examples. The foreground
// example has its own subset, plus Logo Blend and Info Colored.
const BLENDS: [&str; 12] = [
    "None",
    "Info Thin",
    "Info Regular",
    "Colored Thin",
    "Colored Regular",
    "Colored Thick",
    "Pured Regular",
    "Pured Thick",
    "Overlay Thin",
    "Overlay Thick",
    "Logo Blend",
    "Info Colored",
];
const FOREGROUND_BLENDS: [usize; 8] = [0, 10, 3, 4, 5, 6, 8, 11];

pub(crate) fn foreground_family() -> egui::FontFamily {
    egui::FontFamily::Name("Miuix Foreground Black".into())
}

// The desktop Compose font family ends at Bold. Skia synthesizes Black
// without changing the advances. The gallery's explicit MIUIX_FONT override
// is registered as the foreground family with the regular text stack.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ForegroundFace {
    Registered,
    SyntheticBlack,
    Fallback,
}

fn foreground_face(ui: &Ui) -> ForegroundFace {
    let platform = miuix::typography::uses_platform_metrics(ui);
    ui.fonts(|fonts| {
        let lock = fonts.lock();
        let families = &lock.fonts.definitions().families;
        let black = families.get(&foreground_family());
        let bold = families.get(&miuix::typography::FontWeight::Bold.family());
        let synthesize = platform
            && black.is_none_or(|stack| stack.first().is_some_and(|name| name == "MiSans-Heavy"))
            && bold.is_some_and(|stack| stack.first().is_some_and(|name| name == "MiSans-Bold"));
        if synthesize {
            ForegroundFace::SyntheticBlack
        } else if black.is_some() {
            ForegroundFace::Registered
        } else {
            ForegroundFace::Fallback
        }
    })
}

// A single local coverage bitmap keeps the card's alpha intact where strokes
// overlap. Reuse it as the field animates, leaving the shared fonts untouched.
struct BlackMask {
    source: Arc<egui::Galley>,
    ink: Color32,
    phase_x: f32,
    texture: TextureHandle,
    offset: egui::Vec2,
    clip: Rect,
}

// The synthetic outline's miter padding belongs to the rasterizer. Retain
// the original quad and UVs, but scissor away the transparent margin.
// A whole texel around every nonzero alpha protects bilinear reads under
// translation and scaling. Scan once per mask, never per animation frame.
pub(crate) fn foreground_mask_clip(image: &egui::ColorImage) -> Rect {
    let full = Rect::from_min_max(
        egui::Pos2::ZERO,
        pos2(image.width() as f32, image.height() as f32),
    );
    let mut ink = Rect::NOTHING;
    for (y, row) in image.pixels.chunks_exact(image.width().max(1)).enumerate() {
        if let Some(left) = row.iter().position(|p| p.a() != 0) {
            let right = row.iter().rposition(|p| p.a() != 0).unwrap();
            ink.extend_with(pos2(left as f32, y as f32));
            ink.extend_with(pos2((right + 1) as f32, (y + 1) as f32));
        }
    }
    if ink.is_positive() {
        ink.expand(1.).intersect(full)
    } else {
        full
    }
}

impl BlackMask {
    fn new(ui: &Ui, source: Arc<egui::Galley>, ink: Color32, phase_x: f32) -> Option<Self> {
        let (pixels, offset) =
            miuix::typography::synthetic_bold_mask_with_phase(ui.ctx(), &source, ink, phase_x)
                .or_else(|| Self::atlas_mask(ui, &source))?;
        let clip = foreground_mask_clip(&pixels);
        let texture =
            ui.ctx()
                .load_texture("Foreground Black", pixels, egui::TextureOptions::LINEAR);
        Some(Self {
            source,
            ink,
            phase_x,
            texture,
            offset,
            clip,
        })
    }

    fn atlas_mask(ui: &Ui, source: &egui::Galley) -> Option<(egui::ColorImage, Vec2)> {
        let scale = source.pixels_per_point;
        // Approximate the large-type synthetic stroke (1/32 em wide)
        // by spreading the outline half that distance on either side.
        let radius = source.job.sections.first()?.format.font_id.size * scale / 64.;
        let pad = egui::Vec2::splat(radius.ceil());
        let min = (source.mesh_bounds.min.to_vec2() * scale).round() - pad;
        let max = (source.mesh_bounds.max.to_vec2() * scale).round() + pad;
        let size = max - min;
        if !size.is_finite()
            || size.min_elem() <= 0.
            || size.max_elem() > ui.input(|i| i.max_texture_side) as f32
        {
            return None;
        }
        let [w, h] = [size.x as usize, size.y as usize];
        let mut ink = vec![0_u8; w * h];
        {
            let atlas = ui.fonts(|fonts| fonts.texture_atlas());
            let atlas = atlas.lock();
            let image = atlas.image();
            for row in &source.rows {
                for glyph in &row.glyphs {
                    let uv = glyph.uv_rect;
                    if uv.is_nothing() {
                        continue;
                    }
                    let start = ((row.pos.to_vec2() + glyph.pos.to_vec2() + uv.offset) * scale)
                        .round()
                        - min;
                    let [x, y] = [start.x as usize, start.y as usize];
                    let [sx, sy] = uv.min.map(usize::from);
                    let [ex, ey] = uv.max.map(usize::from);
                    if x + ex - sx > w
                        || y + ey - sy > h
                        || ex > image.width()
                        || ey > image.height()
                    {
                        return None;
                    }
                    for j in 0..ey - sy {
                        for i in 0..ex - sx {
                            let dest = &mut ink[(y + j) * w + x + i];
                            *dest = (*dest).max(image[(sx + i, sy + j)].a());
                        }
                    }
                }
            }
        }
        Some((expand_coverage(&ink, [w, h], radius), min))
    }
}

fn expand_coverage(ink: &[u8], [w, h]: [usize; 2], radius: f32) -> egui::ColorImage {
    let pad = radius.ceil() as isize;
    let mut taps = Vec::new();
    for y in -pad..=pad {
        for x in -pad..=pad {
            let weight = (1. + radius - (x as f32).hypot(y as f32)).clamp(0., 1.);
            if weight > 0. {
                taps.push((x, y, weight));
            }
        }
    }
    let mut pixels = egui::ColorImage::filled([w, h], Color32::TRANSPARENT);
    for (i, &alpha) in ink.iter().enumerate() {
        if alpha == 0 {
            continue;
        }
        for &(dx, dy, weight) in &taps {
            let x = (i % w).wrapping_add_signed(dx);
            let y = (i / w).wrapping_add_signed(dy);
            if x >= w || y >= h {
                continue;
            }
            let from = ink[y * w + x] as f32;
            let value = (from + weight * (alpha as f32 - from)).round() as u8;
            let out = &mut pixels[(x, y)];
            if value > out.a() {
                *out = Color32::from_white_alpha(value);
            }
        }
    }
    pixels
}

/// A draw-list marker scopes settings to this preview, even while two pages
/// are visible during a route transition. Foreground text follows the marker.
#[derive(Clone, Copy)]
pub(crate) struct Preview {
    pub config: Config,
    pub blend: usize,
    pub dark: bool,
    pub texture: TextureId,
}

impl Preview {
    pub(crate) fn begin(self, painter: &egui::Painter, rect: Rect) {
        painter.add(egui::Shape::Callback(egui::PaintCallback {
            rect,
            callback: std::sync::Arc::new(self),
        }));
    }
}

// EdgeStrokes (bloom), distinct from the glass surface's GlassEdgeStrokes.
fn edge(index: usize, dark: bool) -> Option<EdgeStroke> {
    let (bevel, alpha, primary, y, z, secondary) = match (index, dark) {
        (1, false) => (3.5, 13, 0.3, 0.6, -0.5, 0.2),
        (1, true) => (1.7, 13, 0.4, 0.6, -0.5, 0.25),
        (2, false) => (2.8, 13, 0.4, 0.8, -0.5, 0.25),
        (2, true) => (2., 15, 0.5, 0.8, -0.5, 0.25),
        (3, false) => (2.6, 13, 0.6, 0.95, -0.5, 0.35),
        (3, true) => (2.3, 20, 0.6, 0.95, -0.36, 0.25),
        _ => return None,
    };
    Some(EdgeStroke {
        width: 0.8,
        bevel,
        color: Color32::from_white_alpha(alpha),
        primary: EdgeLightSource::new(0.5, 0.5, -0.5, primary),
        secondary: EdgeLightSource::new(0.5, y, z, secondary),
        peak: EdgePeak::Axial,
    })
}
pub struct Effects {
    settings: [Config; 3],
    black: Option<BlackMask>,
    blend: [usize; 3],
    stroke: usize,
    dynamic: bool,
    variant: usize,
    clock: Clock,
}
impl Default for Effects {
    fn default() -> Self {
        Self {
            settings: [
                Config {
                    radius: 40.,
                    noise: 0.0045,
                    ..Default::default()
                },
                Config {
                    direction: 0,
                    ..Default::default()
                },
                Config {
                    radius: 100.,
                    noise: 0.0045,
                    ..Default::default()
                },
            ],
            black: None,
            blend: [5, 0, 1],
            stroke: 3,
            dynamic: true,
            variant: 1,
            clock: Clock::default(),
        }
    }
}
// BlurBackground and the optional Glass wallpaper share the same image.
// Keep a single slot while either page is mounted, even when the preview
// scrolls away. egui drops it at the end of the first unused pass.
#[derive(Default)]
struct Wallpaper;
type WallpaperSlot = Arc<OnceLock<TextureHandle>>;

impl egui::cache::ComputerMut<(), WallpaperSlot> for Wallpaper {
    fn compute(&mut self, (): ()) -> WallpaperSlot {
        WallpaperSlot::default()
    }
}

fn wallpaper(ctx: &Context) -> TextureHandle {
    let mut decoder = image_webp::WebPDecoder::new(std::io::Cursor::new(include_bytes!(
        "../assets/blur_test.webp"
    )))
    .expect("bundled blur example");
    let (w, h) = decoder.dimensions();
    let mut data = vec![0; decoder.output_buffer_size().expect("wallpaper dimensions")];
    decoder
        .read_image(&mut data)
        .expect("bundled WebP is complete");
    let size = [w as usize, h as usize];
    let pixels = if decoder.has_alpha() {
        egui::ColorImage::from_rgba_unmultiplied(size, &data)
    } else {
        egui::ColorImage::from_rgb(size, &data)
    };
    ctx.load_texture("blur_test", pixels, egui::TextureOptions::LINEAR)
}

// ContentScale.Crop followed by Alignment.Center. Both extents participate in
// integer layout. For an odd overhang, Kotlin rounds the negative tie up.
fn crop_uv(container_px: egui::Vec2, native: egui::Vec2) -> Rect {
    let size = container_px.round().max(egui::Vec2::splat(1.));
    let image = (native * (size / native).max_elem()).round().max(size);
    let origin = ((size - image) * 0.5 + egui::Vec2::splat(0.5)).floor();
    Rect::from_min_size((-origin / image).to_pos2(), size / image)
}

fn visible(ui: &Ui, rect: Rect) -> bool {
    ui.is_visible() && rect.intersect(ui.clip_rect()).is_positive()
}

// BlurSection.kt measures each Box and its children in physical pixels.
// An odd remainder rounds up independently at each level of the layout.
fn center_offset_px(parent: Vec2, child: Vec2) -> Vec2 {
    ((parent - child).max(Vec2::ZERO) * 0.5).round()
}

fn texture_panel(frame: Rect, density: f32) -> Rect {
    let outer = (frame.size() * density).round();
    let size = vec2(outer.x * 0.8, 140. * density).round().min(outer);
    Rect::from_min_size(
        frame.min + center_offset_px(outer, size) / density,
        size / density,
    )
}

fn texture_label_origins_px(panel: Vec2, title: Vec2, caption: Vec2, density: f32) -> [Vec2; 2] {
    let caption_y = title.y + (4. * density).round();
    let column = vec2(title.x.max(caption.x), caption_y + caption.y);
    let origin = center_offset_px(panel, column);
    [
        origin + vec2(center_offset_px(column, title).x, 0.),
        origin + vec2(center_offset_px(column, caption).x, caption_y),
    ]
}

struct PreviewText {
    galley: Arc<egui::Galley>,
    size_px: Vec2,
    offset: Vec2,
}

impl PreviewText {
    fn measure(ui: &Ui, style: TextStyle, label: &str, width_px: f32, align: Align) -> Self {
        let density = ui.pixels_per_point();
        let width = width_px / density;
        // Selection, theme and blend colors can change without changing layout.
        let galley = if align == Align::Min {
            style.layout_galley(ui, label, Color32::PLACEHOLDER, width)
        } else {
            let mut job = style.layout_job(ui, label, Color32::PLACEHOLDER, width);
            job.halign = align;
            job.round_output_to_gui = false;
            ui.painter().layout_job(job)
        };
        // Explicit lines of a centered paragraph share the widest line's
        // measured box. A soft wrap constrains that box to the panel width.
        let natural = label.split('\n').try_fold(0_f32, |max, line| {
            Some(max.max(style.single_line_width(ui, line)?))
        });
        let measured = natural.map_or_else(
            || (galley.size().x * density).ceil(),
            |points| (points * density).round(),
        );
        let size_px = vec2(measured.min(width_px), (galley.size().y * density).round());
        let offset =
            style.galley_offset(ui, &galley) + vec2(align.to_factor() * size_px.x / density, 0.);
        Self {
            galley,
            size_px,
            offset,
        }
    }

    fn paint(self, painter: &egui::Painter, top_left: egui::Pos2, color: Color32) {
        paint_galley(painter, top_left + self.offset, self.galley, color);
    }
}

impl Effects {
    pub fn background(&mut self, ui: &Ui, rect: Rect) {
        Self::draw_wallpaper(ui, rect, None);
    }

    fn draw_wallpaper(ui: &Ui, rect: Rect, recording: Option<Preview>) {
        if !rect.is_positive() || !rect.is_finite() {
            return;
        }
        let slot = ui.memory_mut(|memory| {
            memory
                .caches
                .cache::<egui::cache::FrameCache<WallpaperSlot, Wallpaper>>()
                .get(())
        });
        // A measuring pass or an off-screen card still participates in
        // layout. Defer the WebP decode and upload until there are pixels
        // to draw, outside the egui memory lock.
        if !visible(ui, rect) {
            return;
        }
        let tex = slot.get_or_init(|| wallpaper(ui.ctx()));
        let uv = crop_uv(rect.size() * ui.pixels_per_point(), tex.size_vec2());
        let mut mesh = egui::Mesh::with_texture(tex.id());
        if let Some(preview) = recording {
            // BlurSection records a rectangular layerBackdrop. Only the
            // resulting progressive overlay is clipped by the outer Card.
            preview.begin(ui.painter(), rect);
            mesh.add_rect_with_uv(rect, uv, Color32::WHITE);
            ui.painter().add(mesh);
            return;
        }
        let mut path = egui::epaint::tessellator::Path::default();
        path.add_line_loop(&squircle_points(rect, 16.));
        path.fill_with_uv(
            1. / ui.pixels_per_point(),
            Color32::WHITE,
            tex.id(),
            |pt| uv.min + (pt - rect.min) / rect.size() * uv.size(),
            &mut mesh,
        );
        ui.painter().add(mesh);
    }

    pub fn show(&mut self, ui: &mut Ui, route: &str) {
        const DIRECTIONS: [&str; 4] = ["Top", "Bottom", "Left", "Right"];
        const EDGES: [&str; 4] = [
            "Disabled",
            "Large Container",
            "Medium Container",
            "Small Container",
        ];
        let i = match route {
            "Progressive Blur" => 1,
            "Foreground Blur" => 2,
            _ => 0,
        };
        let density = ui.pixels_per_point();
        let height = if i == 2 {
            280.
        } else {
            (280. * density).round() / density
        };
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        let center = rect.center();
        let styles = TextStyles::of(ui);
        if i == 0 {
            self.background(ui, rect);
        } else if i == 2 {
            // shouldShowSplitPane uses the whole window, not the width of
            // the card remaining beside the rail.
            let wide = crate::demo::Demo::is_wide_screen(ui.ctx());
            let colors = miuix::Colors::of(ui);
            let os3 = self.variant == 1;
            let show = visible(ui, rect);
            let phase = self.clock.sample(ui, self.dynamic, show, os3);
            if show {
                Field::new(
                    os3,
                    wide,
                    colors.dark,
                    true,
                    (rect.size() * ui.pixels_per_point()).round(),
                    phase,
                )
                .paint_card(ui, rect, colors.surface);
            }
        }
        let config = &mut self.settings[i];
        let mut area = if i == 0 {
            texture_panel(rect, density)
        } else {
            rect
        };
        let dark = miuix::Colors::of(ui).dark;
        let blend = if i == 2 {
            FOREGROUND_BLENDS[self.blend[i]]
        } else {
            self.blend[i]
        };
        let texture = TextureId::User(u64::MAX - 2 - i as u64);
        let mask = (i == 2 && visible(ui, area)).then(|| {
            // Compose's DstIn uses the glyphs only as coverage. The
            // background, without text, is the input to the Gaussian.
            const MESSAGE: &str = "Foreground Blur\nMiuix Demo";
            // Card supplies onSurfaceContainer as LocalContentColor. Its ink
            // selects the mask gamma, while DstIn receives only its alpha.
            let ink = miuix::Colors::of(ui).on_surface_container;
            let coverage = Color32::from_white_alpha(ink.a());
            let face = foreground_face(ui);
            let mut job = if face == ForegroundFace::Registered {
                let font = egui::FontId::new(styles.title1.font_size, foreground_family());
                let mut job =
                    egui::text::LayoutJob::simple(MESSAGE.into(), font, coverage, rect.width());
                job.sections[0].format.line_height = Some(styles.title1.line_height_for(ui));
                job
            } else {
                styles
                    .title1
                    .bold()
                    .layout_job(ui, MESSAGE, coverage, rect.width())
            };
            job.halign = egui::Align::Center;
            let galley = ui.painter().layout_job(job);
            let mut pos = center - galley.rect.center().to_vec2();
            if face == ForegroundFace::SyntheticBlack {
                pos += styles.title1.bold().galley_offset(ui, &galley);
                // BlurSection.kt centers the run in the full pixel width,
                // independent of the rounded bounds of egui's longest row.
                // Bake the fractional center into the glyphs so the texture
                // lands on whole pixels even for an odd-width card.
                let center_px =
                    ((rect.left() * density).round() + (rect.right() * density).round()) * 0.5;
                let phase_x = center_px - center_px.floor();
                pos.x = center_px.floor() / density;
                let reusable = self.black.as_ref().is_some_and(|mask| {
                    mask.phase_x == phase_x
                        && mask.ink == ink
                        && (Arc::ptr_eq(&mask.source, &galley)
                            || (mask.source.pixels_per_point == galley.pixels_per_point
                                && mask.source.rows == galley.rows))
                });
                if !reusable {
                    self.black = BlackMask::new(ui, galley.clone(), ink, phase_x);
                }
            } else {
                self.black = None;
            }
            area = galley
                .rect
                .translate(pos.to_vec2())
                .expand(2.)
                .intersect(rect);
            (pos, galley, coverage)
        });
        // A scrolled-out text mask must not leave a marker that can claim
        // the next page's foreground during a transition.
        let show = visible(ui, area);
        let preview = Preview {
            config: *config,
            blend,
            dark,
            texture,
        };
        if i == 1 {
            Self::draw_wallpaper(ui, rect, Some(preview));
        } else if show {
            preview.begin(ui.painter(), rect);
        }
        if show {
            if let Some((pos, galley, coverage)) = mask {
                let painter = ui.painter_at(rect);
                if let Some(mask) = &self.black {
                    let scale = galley.pixels_per_point;
                    let min = ((pos.to_vec2() * scale).round() + mask.offset) / scale;
                    let clip = Rect::from_min_max(
                        (min + mask.clip.min.to_vec2() / scale).to_pos2(),
                        (min + mask.clip.max.to_vec2() / scale).to_pos2(),
                    );
                    painter.with_clip_rect(clip).image(
                        mask.texture.id(),
                        Rect::from_min_size(min.to_pos2(), mask.texture.size_vec2() / scale),
                        Rect::from_min_max(egui::Pos2::ZERO, pos2(1., 1.)),
                        coverage,
                    );
                } else {
                    painter.galley(pos, galley, Color32::WHITE);
                }
            }
            let mut effect = GlassEffect::new().shading(false).backdrop_texture(texture);
            if i == 0 {
                effect = effect.stroke(edge(self.stroke, dark));
            }
            effect
                .shape(
                    [
                        GlassShape::new(24.),
                        GlassShape::new(16.),
                        GlassShape::RECTANGLE,
                    ][i],
                )
                .paint(ui, area);
        }
        if i < 2 && show {
            let panel = (area.size() * density).round();
            let painter = ui.painter_at(area);
            if i == 1 {
                let label = format!(
                    "Progressive Blur\n{} | R={} | {}",
                    DIRECTIONS[config.direction], config.radius as i32, BLENDS[blend]
                );
                let text =
                    PreviewText::measure(ui, styles.headline2, &label, panel.x, Align::Center);
                let origin = center_offset_px(panel, text.size_px);
                text.paint(&painter, area.min + origin / density, Color32::WHITE);
            } else {
                let colors = miuix::Colors::of(ui);
                let title = format!("Texture Blur | R={}", config.radius as i32);
                let caption = format!("{} | {}", BLENDS[blend], EDGES[self.stroke]);
                let title = PreviewText::measure(ui, styles.headline2, &title, panel.x, Align::Min);
                let caption = PreviewText::measure(ui, styles.body2, &caption, panel.x, Align::Min);
                let [first, second] =
                    texture_label_origins_px(panel, title.size_px, caption.size_px, density);
                title.paint(
                    &painter,
                    area.min + first / density,
                    colors.on_surface_container,
                );
                caption.paint(
                    &painter,
                    area.min + second / density,
                    colors.on_surface_variant_actions,
                );
            }
        }
        ui.add_space(12.);
        ui.add(SmallTitle::new("Settings").inset(16.));
        Card::new().show(ui, |ui| {
            let mut dropdown = |label: &str, choice: &mut usize, options: &[&str]| {
                GlassDropdownPreference::new(label, choice, options)
                    .backdrop_texture(crate::gpu::OVERLAY_GLASS)
                    .show(ui);
            };
            if i == 1 {
                dropdown("Direction", &mut config.direction, &DIRECTIONS);
            }
            if i == 2 {
                dropdown("Effect Variant", &mut self.variant, &["OS2", "OS3"]);
                let foreground = FOREGROUND_BLENDS.map(|i| BLENDS[i]);
                dropdown("Blend Mode", &mut self.blend[i], &foreground);
            } else {
                dropdown("Blend Mode", &mut self.blend[i], &BLENDS[..10]);
            }
            if i == 0 {
                dropdown("Edge Stroke", &mut self.stroke, &EDGES);
            }
            if i == 2 {
                ui.add(SwitchPreference::new(
                    "Dynamic Background",
                    &mut self.dynamic,
                ));
            }
            egui::Frame::NONE
                .inner_margin(egui::Margin::symmetric(16, 0))
                .show(ui, |ui| ui.add(miuix::Divider));
            let last = if i == 1 { "Curve" } else { "Saturation" };
            let mut slider = |name: &str, value: &mut f32, lo, hi| {
                let label = slider_label(name, *value);
                let mut row = SliderPreference::new(name, value, lo..=hi).value_text(&label);
                if name != last {
                    row = row.inside_margin(egui::Margin {
                        bottom: 0,
                        ..egui::Margin::same(16)
                    });
                }
                ui.add(row);
            };
            slider(
                "Blur Radius",
                &mut config.radius,
                0.,
                if i == 1 { 50. } else { 100. },
            );
            slider("Noise", &mut config.noise, 0., 0.1);
            if i == 1 {
                slider("Start", &mut config.start, 0., 1.);
                slider("End", &mut config.end, 0., 1.);
                slider("Curve", &mut config.curve, 0.25, 3.);
            } else {
                slider("Brightness", &mut config.brightness, -1., 1.);
                slider("Contrast", &mut config.contrast, 0., 3.);
                slider("Saturation", &mut config.saturation, 0., 3.);
            }
        });
    }
}

fn slider_label(name: &str, value: f32) -> String {
    // BlurSection.kt truncates before formatting, including negative values.
    if name == "Blur Radius" {
        return (value as i32).to_string();
    }
    let factor = if name == "Noise" { 10000. } else { 100. };
    let truncated = (value * factor) as i32;
    format!("{:?}", truncated as f32 / factor)
}

#[cfg(test)]
mod preview_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, FullOutput, PointerButton, Pos2, RawInput, Shape};

    #[test]
    fn texture_box_and_column_round_each_odd_remainder_separately() {
        for (width, density) in [(401., 1_f32), (503., 1.25), (678., 1.75), (793., 2.625)] {
            let outer = vec2(width, (280. * density).round());
            let frame = Rect::from_min_size(pos2(9.5, 14.25), outer / density);
            let panel = texture_panel(frame, density);
            let size = (panel.size() * density).round();
            let before = ((panel.min - frame.min) * density).round();
            let after = ((frame.max - panel.max) * density).round();
            assert_eq!(size, vec2(width * 0.8, 140. * density).round());
            assert_eq!(before + size + after, outer);
            assert!((before - after).min_elem() >= 0.);
            assert!((before - after).max_elem() <= 1.);
        }
        // A 301 px column centered in 400 px starts at 50. The 200 px
        // title inside it starts another 51 px in.
        let [title, caption] =
            texture_label_origins_px(vec2(400., 245.), vec2(200., 37.), vec2(301., 32.), 1.75);
        assert_eq!(title, vec2(101., 85.));
        assert_eq!(caption, vec2(50., 129.));
    }

    #[test]
    fn preview_text_shares_the_paragraph_anchor_and_layout_across_color_changes() {
        use miuix::typography::{FontWeight, set_platform_metrics};

        let ctx = Context::default();
        let mut fonts = egui::FontDefinitions::default();
        let stack = fonts.families[&egui::FontFamily::Proportional].clone();
        fonts.families.insert(FontWeight::Normal.family(), stack);
        ctx.set_fonts(fonts);
        set_platform_metrics(&ctx, true);
        let mut raw = RawInput::default();
        raw.viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .native_pixels_per_point = Some(1.75);
        let label = "AVAVA\nA";
        let out = ctx.run(raw, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let style = TextStyle::new(16.);
                let density = ui.pixels_per_point();
                let measure = || PreviewText::measure(ui, style, label, 231., Align::Center);
                let first = measure();
                let second = measure();
                assert!(Arc::ptr_eq(&first.galley, &second.galley));
                assert_eq!(first.galley.rows.len(), 2);
                let width = (style.single_line_width(ui, "AVAVA").unwrap() * density).round();
                assert_eq!(first.size_px.x, width);
                assert!((first.offset.x * density - 0.5 * width).abs() < 0.001);
                let origin = pos2(50., 32.);
                first.paint(ui.painter(), origin, Color32::RED);
                second.paint(ui.painter(), origin, Color32::BLUE);
                let wrapped = PreviewText::measure(ui, style, "AVAVA AA AA", 47., Align::Min);
                assert!(wrapped.galley.rows.len() > 1);
                assert_eq!(wrapped.size_px.x, 47.);
                assert_eq!(wrapped.galley.job.halign, Align::Min);
            });
        });
        let colors: Vec<_> = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                Shape::Text(t) if t.galley.text() == label => Some(t.fallback_color),
                _ => None,
            })
            .collect();
        assert_eq!(colors, [Color32::RED, Color32::BLUE]);
    }

    #[derive(Default)]
    struct Foreground {
        ctx: Context,
        effects: Effects,
        output: FullOutput,
        now: f64,
    }

    impl Foreground {
        fn frame(&mut self, events: Vec<Event>) {
            self.show("Foreground Blur", events);
        }

        fn show(&mut self, route: &str, events: Vec<Event>) {
            self.now += 1. / 60.;
            self.output = self.ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(440., 1080.))),
                    events,
                    time: Some(self.now),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ctx, |ui| {
                            ui.spacing_mut().item_spacing.y = 0.;
                            self.effects.show(ui, route);
                        });
                },
            );
        }

        fn label(&self, name: &str) -> Pos2 {
            self.output
                .shapes
                .iter()
                .rev()
                .find_map(|s| {
                    if let Shape::Text(t) = &s.shape
                        && t.galley.text() == name
                    {
                        let pos = t.visual_bounding_rect().center();
                        return s.clip_rect.contains(pos).then_some(pos);
                    }
                    None
                })
                .unwrap_or_else(|| panic!("Missing {name:?}"))
        }

        fn click(&mut self, pos: Pos2) {
            for pressed in [true, false] {
                self.frame(vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        pressed,
                        button: PointerButton::Primary,
                        modifiers: Default::default(),
                    },
                ]);
            }
            for _ in 0..4 {
                self.frame(vec![]);
            }
        }
    }

    #[test]
    fn blur_settings_share_compact_rows_and_kotlin_number_formats() {
        assert_eq!(slider_label("Blur Radius", 19.9), "19");
        assert_eq!(slider_label("Noise", 0.0045), "0.0044");
        assert_eq!(slider_label("Noise", 0.), "0.0");
        assert_eq!(slider_label("Brightness", -0.238), "-0.23");
        assert_eq!(slider_label("Curve", 1.), "1.0");

        for (route, last_three) in [
            ("Texture Blur", ["Brightness", "Contrast", "Saturation"]),
            ("Progressive Blur", ["Start", "End", "Curve"]),
            ("Foreground Blur", ["Brightness", "Contrast", "Saturation"]),
        ] {
            let mut scene = Foreground::default();
            for _ in 0..3 {
                scene.show(route, vec![]);
            }
            let mut centers = vec![scene.label("Blur Radius").y, scene.label("Noise").y];
            centers.extend(last_three.map(|name| scene.label(name).y));
            let pitch = centers[1] - centers[0];
            // One top inset, title, 4 dp gap and a 28 dp slider. The 16 dp
            // bottom inset belongs to the last row of the whole group.
            assert!((65.0..80.0).contains(&pitch), "{route}: {centers:?}");
            assert!(
                centers
                    .windows(2)
                    .all(|ys| (ys[1] - ys[0] - pitch).abs() < 4.0),
                "{route}: {centers:?}"
            );
        }
    }

    #[test]
    fn foreground_mask_uses_card_alpha_and_the_heaviest_registered_face() {
        use egui::FontFamily;
        let bold = miuix::typography::FontWeight::Bold.family();
        let black = foreground_family();
        for (dark, families, expected) in [
            (false, vec![], FontFamily::Proportional),
            (true, vec![bold.clone()], bold.clone()),
            (true, vec![bold, black.clone()], black),
        ] {
            let mut scene = Foreground::default();
            let mut fonts = egui::FontDefinitions::default();
            let stack = fonts.families[&FontFamily::Proportional].clone();
            for family in families {
                fonts.families.insert(family, stack.clone());
            }
            scene.ctx.set_fonts(fonts);
            let colors = miuix::Colors::fixed(dark);
            colors.apply(&scene.ctx);
            scene.frame(vec![]);
            let mask = scene
                .output
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::Text(t) if t.galley.text() == "Foreground Blur\nMiuix Demo" => Some(t),
                    _ => None,
                })
                .unwrap();
            let format = &mask.galley.job.sections[0].format;
            assert_eq!(format.font_id, egui::FontId::new(32., expected));
            assert_eq!(format.color.a(), colors.on_surface_container.a());
        }
    }

    #[test]
    fn foreground_dropdowns_switch_variant_and_blend_and_controls_update_the_actual_preview() {
        let mut scene = Foreground::default();
        scene.ctx.style_mut(|s| s.animation_time = 0.);
        for _ in 0..3 {
            scene.frame(vec![]);
        }
        assert_eq!(scene.effects.variant, 1);
        scene.click(scene.label("Effect Variant"));
        scene.click(scene.label("OS2"));
        assert_eq!(scene.effects.variant, 0);
        scene.click(scene.label("Blend Mode"));
        scene.click(scene.label("Colored Regular"));
        assert_eq!(scene.effects.blend[2], 3);
        scene.click(scene.label("Dynamic Background"));
        assert!(!scene.effects.dynamic);
        let radius = scene.label("Blur Radius");
        scene.click(pos2(220., radius.y + 32.));
        let preview = scene
            .output
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Callback(cb) => cb.callback.downcast_ref::<Preview>(),
                _ => None,
            })
            .unwrap();
        assert_eq!(BLENDS[preview.blend], "Colored Regular");
        assert!(
            (preview.config.radius - 50.).abs() < 1.,
            "{}",
            preview.config.radius
        );
    }

    #[test]
    fn each_preview_carries_its_own_defaults_and_a_clipped_mask_leaves_no_marker() {
        let ctx = Context::default();
        let mut effects = Effects::default();
        let mut render = |route, height| {
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(360., height))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ctx, |ui| effects.show(ui, route));
                },
            );
            ctx.tessellate(output.shapes, output.pixels_per_point)
                .into_iter()
                .find_map(|job| match job.primitive {
                    egui::epaint::Primitive::Callback(cb) => {
                        cb.callback.downcast_ref::<Preview>().copied()
                    }
                    _ => None,
                })
        };
        for (route, blend, radius, noise) in [
            ("Texture Blur", "Colored Thick", 40., 0.0045),
            ("Progressive Blur", "None", 20., 0.),
            ("Foreground Blur", "Logo Blend", 100., 0.0045),
        ] {
            let preview = render(route, 320.).unwrap();
            assert_eq!(BLENDS[preview.blend], blend);
            assert_eq!(
                (preview.config.radius, preview.config.noise),
                (radius, noise)
            );
            assert_eq!(Config::get(&ctx).radius, Config::default().radius);
        }
        assert!(render("Foreground Blur", 40.).is_none());
    }
}
