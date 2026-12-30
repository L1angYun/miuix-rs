// Copyright 2025, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of the Apache-2.0 theme/TextStyles.kt.

//! The Miuix text scale. Sizes are logical points, line heights are in em.
//!
//! ```
//! # fn example(ui: &mut egui::Ui) {
//! use miuix::typography::TextStyles;
//! let styles = TextStyles::of(ui);
//! let job = styles.paragraph.layout_job(
//!     ui, "A paragraph of text", ui.visuals().text_color(), ui.available_width(),
//! );
//! ui.label(job);
//! # }
//! ```

use egui::{
    Color32, FontFamily, FontId, Ui, Vec2,
    text::{Galley, LayoutJob, TextFormat},
    vec2,
};
use std::sync::Arc;
mod advances;
mod labels;
pub(crate) mod mask;
pub(crate) use advances::editor_advance;
pub use labels::MeshLabels;
pub use mask::{synthetic_bold_mask, synthetic_bold_mask_with_phase};

/// Paint a Miuix paragraph without changing its layout or hit-test data.
/// Compatible desktop faces share subpixel-positioned glyph masks.
/// Single-line overflow uses the visible glyphs including the ellipsis.
/// Other fonts, annotated runs and multi-line truncation use egui's painter.
pub fn paint_galley(
    painter: &egui::Painter,
    origin: egui::Pos2,
    galley: Arc<Galley>,
    fallback: Color32,
) {
    if mask::atlas::paint(painter, origin, &galley, fallback).is_none() {
        painter.galley(origin, galley, fallback);
    }
}

/// Paint a center-aligned paragraph around its layout box's center.
pub(crate) fn paint_centered_galley(
    painter: &egui::Painter,
    center: egui::Pos2,
    galley: Arc<Galley>,
    fallback: Color32,
) {
    debug_assert_eq!(galley.job.halign, egui::Align::Center);
    // The atlas centers each row using its shaped, fractional advance.
    // Only egui's fallback needs the bounds of the pixel-rounded rows.
    let local = galley.rect.center();
    let origin = egui::pos2(center.x, center.y - local.y);
    if mask::atlas::paint(painter, origin, &galley, fallback).is_none() {
        painter.galley(center - local.to_vec2(), galley, fallback);
    }
}

#[cfg(test)]
mod theme_tests;

/// Prepare an owned font face for egui, checking its index and metrics before
/// registration. A standalone font uses index zero. A collection can expose
/// additional faces. Returns `None` if the face cannot be loaded.
///
/// This checks the same parser and units used during egui font setup. Choose
/// trusted fonts separately and check glyph coverage for the intended script.
pub fn font_from_bytes(bytes: Vec<u8>, index: u32) -> Option<egui::FontData> {
    use ab_glyph::{Font, FontRef};
    let face = FontRef::try_from_slice_and_index(&bytes, index).ok()?;
    face.units_per_em()?;
    let mut data = egui::FontData::from_owned(bytes);
    data.index = index;
    Some(data)
}

/// Check one Unicode scalar in the selected face, before installing a font
/// stack. This does not test shaping, fallback faces or multi-scalar clusters.
pub fn font_has_glyph(data: &egui::FontData, ch: char) -> bool {
    use ab_glyph::{Font, FontRef};
    FontRef::try_from_slice_and_index(&data.font, data.index)
        .is_ok_and(|face| face.glyph_id(ch).0 != 0)
}

/// Use the host font's own ascender, descender and advances for desktop
/// text. Mobile layouts default to the more compact Miuix line boxes.
/// Explicit line heights (for example, badge labels) keep their own metrics.
pub fn set_platform_metrics(ctx: &egui::Context, enabled: bool) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new("miuix::platform_font_metrics"), enabled));
}

// Exercise desktop rounding without depending on fonts installed on the host.
#[cfg(test)]
pub(crate) fn test_metrics_context(platform: bool) -> egui::Context {
    let ctx = egui::Context::default();
    let mut fonts = egui::FontDefinitions::default();
    let stack = fonts.families[&FontFamily::Proportional].clone();
    fonts.families.insert(FontWeight::Normal.family(), stack);
    ctx.set_fonts(fonts);
    set_platform_metrics(&ctx, platform);
    ctx
}

/// Whether this host uses the font's original vertical metrics.
pub fn uses_platform_metrics(ui: &Ui) -> bool {
    platform_enabled(ui.ctx())
}

/// Round each independent dp constraint as Compose Desktop does.
pub fn platform_dp(ui: &Ui, dp: f32) -> f32 {
    if uses_platform_metrics(ui) {
        let scale = ui.pixels_per_point();
        (dp * scale).round() / scale
    } else {
        dp
    }
}

// An empty optional font stack is a valid egui registration, but it has
// neither a usable glyph nor a baseline. Treat it like an absent family.
fn installed(defs: &egui::FontDefinitions, family: &FontFamily) -> bool {
    defs.families
        .get(family)
        .is_some_and(|stack| !stack.is_empty())
}

fn has_family(ctx: &egui::Context, family: &FontFamily) -> bool {
    ctx.fonts(|fonts| installed(fonts.lock().fonts.definitions(), family))
}

fn platform_enabled(ctx: &egui::Context) -> bool {
    ctx.data(|d| {
        d.get_temp::<bool>(egui::Id::new("miuix::platform_font_metrics"))
            .unwrap_or(false)
    }) && has_family(ctx, &FontWeight::Normal.family())
}

#[derive(Clone)]
struct FaceMetrics {
    data: std::sync::Weak<egui::epaint::text::FontData>,
    subpixel_masks: bool,
    ascent: f32,
    height: f32,
}

fn face_metrics(ctx: &egui::Context, font: &FontId) -> Option<FaceMetrics> {
    use ab_glyph::{Font, FontRef};
    let data = ctx.fonts(|fonts| {
        let lock = fonts.lock();
        let defs = lock.fonts.definitions();
        let name = defs.families.get(&font.family)?.first()?;
        defs.font_data.get(name).cloned()
    })?;
    let key = egui::Id::new(("miuix::face-metrics", &font.family));
    if let Some(info) = ctx.data(|d| d.get_temp::<FaceMetrics>(key))
        && std::ptr::eq(info.data.as_ptr(), Arc::as_ptr(&data))
    {
        return Some(info);
    }
    let face = FontRef::try_from_slice_and_index(&data.font, data.index).ok()?;
    let units = face.units_per_em()?;
    let metrics = FaceMetrics {
        data: Arc::downgrade(&data),
        subpixel_masks: mask::atlas::supports(&data),
        ascent: face.ascent_unscaled() / units,
        height: face.height_unscaled() / units,
    };
    ctx.data_mut(|d| d.insert_temp(key, metrics.clone()));
    Some(metrics)
}

/// Faces used by the upstream text scale. Register the corresponding families
/// in the host's font definitions to supply real regular and bold outlines.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum FontWeight {
    #[default]
    Normal,
    Medium,
    Semibold,
    Bold,
}

// A name is constant across contexts, while the registered font stack can
// change between frames. Share only the string allocation for each name.
macro_rules! named_family {
    ($name:literal) => {{
        static NAME: std::sync::LazyLock<Arc<str>> = std::sync::LazyLock::new(|| Arc::from($name));
        FontFamily::Name(Arc::clone(&NAME))
    }};
}

impl FontWeight {
    /// The optional Miuix family for this weight. The regular face uses the
    /// MiSans metrics when registered. Other hosts can use the default stack.
    pub fn family(self) -> FontFamily {
        match self {
            Self::Normal => named_family!("Miuix Text"),
            Self::Medium => named_family!("Miuix Medium"),
            Self::Semibold => named_family!("Miuix Semibold"),
            Self::Bold => named_family!("Miuix Bold"),
        }
    }

    fn resolve(self, defs: &egui::FontDefinitions) -> FontFamily {
        let requested = self.family();
        if installed(defs, &requested) {
            return requested;
        }
        if self == Self::Bold {
            let subtitle = named_family!("Miuix Subtitle");
            if installed(defs, &subtitle) {
                return subtitle;
            }
        }
        // A host can register only the regular Miuix face, or omit a
        // weight. Keep the same family for measurement and painting. For
        // weights above Medium prefer a heavier face before lighter ones.
        let regular = Self::Normal.family();
        if !installed(defs, &regular) {
            return FontFamily::Proportional;
        }
        let alternatives: &[Self] = match self {
            Self::Semibold => &[Self::Bold, Self::Medium],
            Self::Bold => &[Self::Semibold, Self::Medium],
            Self::Normal | Self::Medium => &[],
        };
        alternatives
            .iter()
            .map(|weight| weight.family())
            .find(|family| installed(defs, family))
            .unwrap_or(regular)
    }
}

/// Optional regular face for small controls. The host can tune it separately
/// from the main text scale, for example with static MiSans weights.
pub fn control_family() -> FontFamily {
    named_family!("Miuix Control")
}

/// Register the host's MiSans Medium face here to enable fractional placement
/// of short, single-line Latin labels on the glass navigation bar. The ordinary
/// proportional stack still handles wrapping, fallback fonts and other scripts.
pub fn navigation_family() -> FontFamily {
    named_family!("Miuix Navigation")
}

/// A scalable style. Only the paragraph has an explicit line-height override.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextStyle {
    pub font_size: f32,
    pub font_weight: FontWeight,
    pub line_height_em: Option<f32>,
}

impl TextStyle {
    pub const fn new(font_size: f32) -> Self {
        Self {
            font_size,
            font_weight: FontWeight::Normal,
            line_height_em: None,
        }
    }

    pub const fn medium(mut self) -> Self {
        self.font_weight = FontWeight::Medium;
        self
    }

    pub const fn semibold(mut self) -> Self {
        self.font_weight = FontWeight::Semibold;
        self
    }

    pub const fn bold(mut self) -> Self {
        self.font_weight = FontWeight::Bold;
        self
    }

    pub const fn line_height(mut self, em: f32) -> Self {
        self.line_height_em = Some(em);
        self
    }

    /// Resolve the face without requiring an application to bundle MiSans.
    pub fn font_id(self, ui: &Ui) -> FontId {
        let family = ui.fonts(|fonts| self.font_weight.resolve(fonts.lock().fonts.definitions()));
        FontId::new(self.font_size, family)
    }

    /// Intrinsic single-line width in points, rounded up in physical pixels.
    /// Uses the same font and shaped advances as [Self::layout_job]. Returns
    /// `None` outside platform mode or for empty, multiline and unsupported
    /// runs. Callers should then measure their fallback galley.
    pub fn single_line_width(self, ui: &Ui, text: &str) -> Option<f32> {
        if !uses_platform_metrics(ui) {
            return None;
        }
        let font = self.font_id(ui);
        if font.family == FontFamily::Proportional {
            return None;
        }
        advances::single_line_width(ui, &font, text)
    }

    /// Resolve control labels and captions. Explicit weights keep their own face.
    pub fn control_font_id(self, ui: &Ui) -> FontId {
        if self.font_weight == FontWeight::Normal && !uses_platform_metrics(ui) {
            let family = control_family();
            if has_family(ui.ctx(), &family) {
                return FontId::new(self.font_size, family);
            }
        }
        self.font_id(ui)
    }

    /// Native Miuix single-line metrics, independent of desktop font padding.
    pub fn line_height_points(self) -> f32 {
        self.font_size * self.line_height_em.unwrap_or(1.17)
    }

    /// Height of a line at this display's physical scale. The unmodified
    /// face metrics are available to desktop hosts via [set_platform_metrics].
    pub fn line_height_for(self, ui: &Ui) -> f32 {
        if self.line_height_em.is_some() || !uses_platform_metrics(ui) {
            return self.line_height_points();
        }
        self.height_with_face(ui, face_metrics(ui.ctx(), &self.font_id(ui)).as_ref())
    }

    fn height_with_face(self, ui: &Ui, metrics: Option<&FaceMetrics>) -> f32 {
        if self.line_height_em.is_none()
            && let Some(info) = metrics
        {
            let scale = ui.pixels_per_point();
            return (info.height * self.font_size * scale).round() / scale;
        }
        self.line_height_points()
    }

    /// Offset from a line box's top edge to an egui galley's origin.
    /// egui keeps the font's own ascent when line height is overridden.
    pub fn top_offset(self, ui: &Ui) -> f32 {
        let id = self.font_id(ui);
        (self.line_height_for(ui) - ui.fonts(|fonts| fonts.row_height(&id))) * 0.5
    }

    // Relative to the row top, including the line-height adjustment.
    // Empty rows and leading fallback glyphs still use the primary face.
    pub(crate) fn platform_baseline(self, ui: &Ui, font: &FontId) -> Option<f32> {
        if !uses_platform_metrics(ui) {
            return None;
        }
        let info = face_metrics(ui.ctx(), font)?;
        Some(self.baseline_for_face(ui, &info))
    }

    fn baseline_for_face(self, ui: &Ui, info: &FaceMetrics) -> f32 {
        let scale = ui.pixels_per_point();
        let leading = self
            .line_height_em
            .map_or(0., |v| (v - info.height) * self.font_size);
        ((info.ascent * self.font_size + leading * 0.5) * scale).round() / scale
    }

    /// Position a laid-out sample inside an unrounded line box. Apply this
    /// once to the galley origin, including for text with wrapped lines.
    ///
    /// MiSans desktop faces include more ascent than the mobile font. Use
    /// the actual rasterized baseline so rounding the em size cannot move
    /// Latin text and ideographs by different amounts at fractional scales.
    pub fn galley_offset(self, ui: &Ui, galley: &Galley) -> Vec2 {
        self.offset_with_face(ui, galley, None)
    }

    fn offset_with_face(self, ui: &Ui, galley: &Galley, face: Option<&FaceMetrics>) -> Vec2 {
        // Glyph positions are relative to their row. Blank lines have no
        // glyphs and must not disable baseline correction for later lines.
        let Some(row) = galley.rows.iter().find(|row| !row.glyphs.is_empty()) else {
            return Vec2::ZERO;
        };
        let first = &row.glyphs[0];
        let baseline = if let Some(face) = face {
            Some(self.baseline_for_face(ui, face))
        } else {
            let font = self.font_id(ui);
            if font.family == FontFamily::Proportional
                || !galley
                    .job
                    .sections
                    .iter()
                    .any(|section| section.format.font_id.family == font.family)
            {
                return vec2(0., self.top_offset(ui));
            }
            self.platform_baseline(ui, &font)
        };
        // epaint vertically centers fallback faces within the primary line.
        // Applying that glyph's own correction to the whole galley would
        // move every later line when an emoji is inserted at the start.
        let primary_y = if first.font_impl_ascent == first.font_ascent
            && first.font_impl_height == first.font_height
        {
            first.pos.y
        } else {
            let scale = galley.pixels_per_point;
            let valign = galley.job.sections[0].format.valign.to_factor();
            let extra = valign * (row.height() - first.line_height);
            ((first.font_ascent + extra) * scale).round() / scale
        };
        if let Some(baseline) = baseline {
            return vec2(0., baseline - primary_y);
        }
        // Use a common baseline for the whole run, including mixed scripts.
        // Full-width glyphs have an optical center above the Latin cap center.
        let ideographic = row.glyphs.iter().any(|g| is_cjk(g.chr));
        let center = if ideographic { 0.39 } else { 0.365 };
        let baseline = 0.5 * self.line_height_points() + center * self.font_size;
        // Keep a small optical inset proportional to the first glyph's side
        // bearings. Wide ideographs have more surrounding white space.
        let inset = if galley.job.halign != egui::Align::LEFT {
            0.
        } else if ideographic {
            0.03 * self.font_size
        } else {
            let bearings = first.advance_width - first.uv_rect.size.x;
            (bearings * 0.25).max(0.).min(self.font_size * 0.025)
        };
        // A wrapped row can already reach the right edge of the allocated
        // box. Its available overhang bounds the translation of all rows.
        let slack = (galley.job.wrap.max_width - galley.rect.right()).max(0.);
        vec2(inset.min(slack), baseline - primary_y)
    }

    /// Lay out text for painting with [Self::galley_offset]. On soft wraps,
    /// align the first visible stem by balancing the leading glyph's side
    /// bearings. Explicit paragraph indents and the wrap limit stay intact.
    pub fn layout_galley(self, ui: &Ui, text: &str, color: Color32, max_width: f32) -> Arc<Galley> {
        let platform = uses_platform_metrics(ui);
        let (job, _) = self.job_for_mode(ui, text, color, max_width, platform);
        let mut galley = layout_paragraph(ui, job);
        if platform {
            return galley;
        }
        for i in 1..galley.rows.len() {
            if galley.rows[i - 1].ends_with_newline {
                continue;
            }
            let row = &galley.rows[i];
            let Some(first) = row.glyphs.first() else {
                continue;
            };
            if !first.chr.is_alphabetic() || first.uv_rect.is_nothing() {
                continue;
            }
            let left = first.uv_rect.offset.x;
            let right = first.advance_width - left - first.uv_rect.size.x;
            let delta = (right - left).min(self.font_size / 16.);
            let px = ui.pixels_per_point();
            let offset = (delta * px).round() / px;
            if offset <= 0. || row.rect().right() + offset > max_width {
                continue;
            }
            let galley = Arc::make_mut(&mut galley);
            let row = &mut galley.rows[i];
            row.pos.x += offset;
            galley.rect.max.x = galley.rect.max.x.max(row.rect().right());
            galley.mesh_bounds |= row.visuals.mesh_bounds.translate(row.pos.to_vec2());
        }
        galley
    }

    /// Build a wrappable egui text job with the selected font and line height.
    pub fn layout_job(self, ui: &Ui, text: &str, color: Color32, max_width: f32) -> LayoutJob {
        self.job_for_mode(ui, text, color, max_width, uses_platform_metrics(ui))
            .0
    }

    // Navigation captions use one style throughout, including their tracking
    // sections. Reuse its resolved face for this layout's baseline only.
    pub(crate) fn layout_caption(
        self,
        ui: &Ui,
        text: &str,
        width: f32,
        single: bool,
    ) -> (Arc<Galley>, Vec2) {
        let (mut job, face) = self.job_for_mode(
            ui,
            text,
            Color32::PLACEHOLDER,
            width.max(1.),
            uses_platform_metrics(ui),
        );
        if single {
            job.wrap.max_rows = 1;
            job.wrap.break_anywhere = true;
            job.break_on_newline = false;
        } else {
            job.halign = egui::Align::Center;
        }
        let galley = layout_paragraph(ui, job);
        let offset = self.offset_with_face(ui, &galley, face.as_ref());
        (galley, offset)
    }

    fn job_for_mode(
        self,
        ui: &Ui,
        text: &str,
        color: Color32,
        max_width: f32,
        platform: bool,
    ) -> (LayoutJob, Option<FaceMetrics>) {
        let font = self.font_id(ui);
        // Resolve the primary face once for this job. Keep all font and
        // density lookups local so a subsequent job sees host changes.
        let metrics = if platform && (self.line_height_em.is_none() || !text.is_empty()) {
            face_metrics(ui.ctx(), &font)
        } else {
            None
        };
        let mut format = TextFormat::simple(font, color);
        format.line_height = Some(self.height_with_face(ui, metrics.as_ref()));
        let mut job = LayoutJob::default();
        job.wrap.max_width = max_width;
        if format.font_id.family != FontFamily::Proportional && !text.is_empty() {
            if platform {
                let face = metrics.as_ref().and_then(|info| info.data.upgrade());
                // Shaping can fall back for a missing glyph or a complex
                // cluster. Keep that decision local to its paragraph so
                // unrelated paragraphs retain their advances and wrapping.
                for paragraph in text.split_inclusive('\n') {
                    advances::append(ui, face.as_ref(), paragraph, &format, &mut job);
                }
            } else {
                layout_misans(ui, text, &format, &mut job);
            }
        } else {
            job.append(text, 0., format);
        }
        (job, metrics)
    }
}

/// SkParagraph can break *after* a regular space even if that final blank
/// does not fit. egui normally breaks at the previous word in this case.
/// Keep positions and character indices from the same text layout engine.
pub(crate) fn layout_paragraph(ui: &Ui, job: LayoutJob) -> Arc<Galley> {
    let original = ui.painter().layout_job(job);
    let job = &original.job;
    if original.rows.len() < 2
        || original.elided
        || job.justify
        || job.wrap.break_anywhere
        || !job.wrap.max_width.is_finite()
        || (job.halign != egui::Align::Center && !uses_platform_metrics(ui))
    {
        return original;
    }
    let width = job.effective_wrap_width();
    let overhang = original.rows.windows(2).find_map(|pair| {
        if pair[0].ends_with_newline {
            return None;
        }
        let gap = pair[0].glyphs.last()?;
        if gap.chr != ' ' {
            return None;
        }
        let word = &pair[1].glyphs;
        let end = word.iter().position(|g| g.chr.is_whitespace())?;
        let blank = &word[end];
        if end == 0 || blank.chr != ' ' {
            return None;
        }
        let visible = gap.max_x() + word[end - 1].max_x();
        let excess = gap.max_x() + blank.max_x() - width;
        (visible <= width && excess > 0.).then_some(blank.advance_width)
    });
    let Some(space) = overhang else {
        return original;
    };
    let mut trial = (**job).clone();
    trial.wrap.max_width += space;
    let mut candidate = ui.painter().layout_job(trial);
    if candidate.elided
        || candidate.rows.len() > original.rows.len()
        || candidate.rows.iter().any(|row| {
            row.glyphs
                .iter()
                .rev()
                .find(|g| g.chr != ' ')
                .is_some_and(|g| g.max_x() > width)
        })
        || !original
            .rows
            .iter()
            .zip(candidate.rows.iter())
            .find(|(a, b)| a.glyphs.len() != b.glyphs.len())
            .is_some_and(|(a, b)| b.glyphs.len() > a.glyphs.len())
    {
        return original;
    }
    let adjusted = Arc::make_mut(&mut candidate);
    adjusted.job = job.clone();
    // Centered captions and right-aligned titles already exclude trailing
    // spaces. Both keep glyph positions local to the aligned row origin.
    if job.halign == egui::Align::Min {
        adjusted.rect.max.x = adjusted.rect.max.x.min(job.wrap.max_width);
    }
    candidate
}

/// Measure and draw both top bars with the same line boxes. The Windows
/// MiSans face includes desktop padding in hhea, which would also become
/// part of the collapse distance if it were used as mobile line height.
pub(crate) fn app_bar_line(
    ui: &Ui,
    text: &str,
    style: TextStyle,
    color: Color32,
    width: f32,
    wrap: bool,
) -> Arc<Galley> {
    let align = if wrap && ui.layout().prefer_right_to_left() {
        egui::Align::Max
    } else {
        egui::Align::Min
    };
    aligned_label(ui, text, style, color, width, wrap, align)
}

/// Keep the horizontal anchor until rasterization. Subtracting a rounded
/// galley width before drawing discards fractional trailing advances.
pub(crate) fn aligned_label(
    ui: &Ui,
    text: &str,
    style: TextStyle,
    color: Color32,
    width: f32,
    wrap: bool,
    align: egui::Align,
) -> Arc<Galley> {
    let font = style.font_id(ui);
    let mut job = if (font.family != FontFamily::Proportional || style.line_height_em.is_some())
        && (wrap || !text.contains(['\n', '\r']))
    {
        let mut job = style.layout_job(ui, text, color, width);
        let scale = ui.pixels_per_point();
        let line = (style.line_height_for(ui) * scale).round() / scale;
        for section in &mut job.sections {
            section.format.line_height = Some(line);
        }
        job
    } else if wrap {
        LayoutJob::simple(text.to_owned(), font, color, width)
    } else {
        LayoutJob::simple_singleline(text.to_owned(), font, color)
    };
    job.halign = align;
    if wrap {
        // The large title and both subtitles use normal paragraph wrapping.
        // A trailing blank must not add a row to the collapse distance.
        return layout_paragraph(ui, job);
    }
    job.wrap.max_rows = 1;
    job.wrap.max_width = width;
    job.wrap.break_anywhere = true;
    job.break_on_newline = false;
    let mut line = ui.painter().layout_job(job);
    if line.elided && uses_platform_metrics(ui) {
        // GalleyCache rounds finite wrap widths to whole points. Restore the
        // bar's pixel-aligned constraint without changing the shared galley.
        if line.job.wrap.max_width != width {
            let job = &mut Arc::make_mut(&mut line).job;
            Arc::make_mut(job).wrap.max_width = width;
        }
        if let Some(tighter) = fit_title_ellipsis(ui, &line, width) {
            return tighter;
        }
    }
    line
}

// egui's rounded glyph positions and half-point wrap tolerance can fit
// another character even when the shaped title exceeds its pixel limit.
// Reflow only those compact titles. Retain the original string and width.
pub(crate) fn fit_title_ellipsis(ui: &Ui, line: &Galley, width: f32) -> Option<Arc<Galley>> {
    let [row] = line.rows.as_slice() else {
        return None;
    };
    let job = &line.job;
    let format = &job.sections.first()?.format;
    let font = &format.font_id;
    let (shown, marker_width) = if line.elided {
        let (dots, shown) = row.glyphs.split_last()?;
        if dots.chr != '…' || shown.is_empty() {
            return None;
        }
        (shown, Some(dots.advance_width))
    } else {
        (row.glyphs.as_slice(), None)
    };
    let count = if !line.elided && shown.len() == 1 {
        // The caller already established that the only glyph is too wide.
        0
    } else {
        if font.family == FontFamily::Proportional {
            return None;
        }
        advances::title_prefix(ui, font, line.text(), width)?
    };
    if count >= shown.len() {
        return None;
    }
    let mut candidate = if count == 0 {
        // egui cannot break before the first glyph. Retrying the source
        // at the marker's width can also fit an entire short word.
        let mut marker = LayoutJob {
            halign: job.halign,
            ..Default::default()
        };
        marker.append("…", 0., format.clone());
        ui.painter().layout_job(marker)
    } else {
        // Place the marker in the first omitted glyph's slot on egui's grid.
        let marker_width = marker_width.unwrap_or_else(|| ui.fonts(|f| f.glyph_width(font, '…')));
        let mut trial = (**job).clone();
        trial.wrap.max_width = shown[count].pos.x - shown[0].pos.x + marker_width;
        let candidate = ui.painter().layout_job(trial);
        if !candidate.elided || candidate.rows.first()?.glyphs.len() != count + 1 {
            return None;
        }
        candidate
    };
    let adjusted = Arc::make_mut(&mut candidate);
    adjusted.elided = true;
    adjusted.job = job.clone();
    if adjusted.job.wrap.max_width != width {
        Arc::make_mut(&mut adjusted.job).wrap.max_width = width;
    }
    Some(candidate)
}

/// Offset only the ink. The measured line box drives the collapse distance.
pub(crate) fn app_bar_baseline(ui: &Ui, line: &Galley, style: TextStyle) -> f32 {
    let Some(section) = line.job.sections.first() else {
        return 0.;
    };
    if section.format.font_id.family != FontFamily::Proportional || style.line_height_em.is_some() {
        style.galley_offset(ui, line).y
    } else {
        0.
    }
}

fn is_cjk(ch: char) -> bool {
    matches!(ch as u32,
        0x2E80..=0x31FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF
        | 0xAC00..=0xD7AF | 0xF900..=0xFAFF | 0x20000..=0x323AF)
}

// Android accumulates fractional advances. egui 0.32 rounds after each glyph,
// which can shift the last glyph several pixels or change a line break.
// Reconcile full-em ideographs and MiSans Latin tracking at section boundaries
// while leaving wrapping and glyph rasterization to egui.
fn layout_misans(ui: &Ui, text: &str, format: &TextFormat, job: &mut LayoutJob) {
    let font = &format.font_id;
    let scale = ui.pixels_per_point();
    ui.fonts(|fonts| {
        // An ideographic space supplies the actual em after the font has
        // been rounded to an integer number of physical pixels by egui.
        let em = fonts.glyph_width(font, '\u{3000}');
        if !fonts.has_glyph(font, '\u{3000}') || em <= 0. {
            job.append(text, 0., format.clone());
            return;
        }
        let mut ideal: f32 = 0.;
        let mut actual: f32 = 0.;
        let mut start = 0;
        let mut leading = 0.;
        let mut prev = '\0';
        let mut previous_width = 0.;
        for (offset, ch) in text.char_indices() {
            if ch == '\n' {
                ideal = 0.;
                actual = 0.;
                prev = ch;
                continue;
            }
            let advance = fonts.glyph_width(font, ch);
            let width = advance / em;
            // The desktop MiSans cut has wider side bearings around narrow
            // Latin letters. Track those pairs more tightly than round forms.
            let tracking = if prev.is_ascii_alphabetic() && ch.is_ascii_alphabetic() {
                if width.min(previous_width) < 0.4 {
                    -0.038
                } else {
                    -0.016
                }
            } else if prev.is_ascii_punctuation() && ch.is_ascii_punctuation() {
                0.022
            } else if prev.is_ascii_digit() && ch.is_ascii_digit() {
                -0.003
            } else {
                0.
            };
            ideal += tracking * font.size * scale;
            let adjust = ideal.round() - actual;
            if adjust != 0. {
                job.append(&text[start..offset], leading, format.clone());
                start = offset;
                leading = adjust / scale;
                actual += adjust;
            }
            let width_em = match ch {
                ' ' if is_cjk(prev) => 0.225,
                ' ' => 0.22,
                _ => width,
            };
            ideal += width_em * font.size * scale;
            actual += (advance * scale).round();
            previous_width = width;
            prev = ch;
        }
        job.append(&text[start..], leading, format.clone());
    });
}

const TEXT_STYLES: &str = "miuix.text_styles";

/// The same fourteen independently configurable roles as MiuixTheme.textStyles.
///
/// Install a context-wide scale with [Self::apply]. To change only some roles
/// in a group, copy the current scale and call [Self::scope] on the result.
///
/// ```
/// # fn example(ui: &mut egui::Ui) {
/// use miuix::{Button, Text, typography::{TextStyle, TextStyles}};
/// let styles = TextStyles {
///     main: TextStyle::new(20.),
///     button: TextStyle::new(18.).medium(),
///     ..TextStyles::of(ui)
/// };
/// styles.scope(ui, |ui| {
///     ui.add(Text::new("Display settings"));
///     ui.add(Button::new("Apply"));
/// });
/// # }
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextStyles {
    pub main: TextStyle,
    pub paragraph: TextStyle,
    pub body1: TextStyle,
    pub body2: TextStyle,
    pub button: TextStyle,
    pub footnote1: TextStyle,
    pub footnote2: TextStyle,
    pub headline1: TextStyle,
    pub headline2: TextStyle,
    pub subtitle: TextStyle,
    pub title1: TextStyle,
    pub title2: TextStyle,
    pub title3: TextStyle,
    pub title4: TextStyle,
}

impl Default for TextStyles {
    fn default() -> Self {
        Self {
            main: TextStyle::new(17.),
            paragraph: TextStyle::new(17.).line_height(1.2),
            body1: TextStyle::new(16.),
            body2: TextStyle::new(14.),
            button: TextStyle::new(17.),
            footnote1: TextStyle::new(13.),
            footnote2: TextStyle::new(11.),
            headline1: TextStyle::new(17.),
            headline2: TextStyle::new(16.),
            subtitle: TextStyle::new(14.).bold(),
            title1: TextStyle::new(32.),
            title2: TextStyle::new(24.),
            title3: TextStyle::new(20.),
            title4: TextStyle::new(18.),
        }
    }
}

impl TextStyles {
    /// Install the context-wide text scale. Changing the color scheme preserves
    /// this setting. Apply [Self::default] to restore the original scale.
    pub fn apply(self, ctx: &egui::Context) {
        let changed = ctx.data_mut(|data| {
            let id = egui::Id::new(TEXT_STYLES);
            if data.get_temp::<Self>(id).unwrap_or_default() == self {
                return false;
            }
            data.insert_temp(id, self);
            true
        });
        if changed {
            ctx.request_repaint();
        }
    }

    /// Read the nearest enclosing text scale, falling back to the context's
    /// scale and then the Miuix defaults.
    pub fn of(ui: &Ui) -> Self {
        ui.stack()
            .iter()
            .find_map(|node| node.tags().get_downcast::<Self>(TEXT_STYLES).copied())
            .or_else(|| ui.data(|data| data.get_temp::<Self>(egui::Id::new(TEXT_STYLES))))
            .unwrap_or_default()
    }

    /// Use this scale for the closure and its child UIs, leaving sibling
    /// widgets and the context-wide scale unchanged.
    pub fn scope<R>(
        self,
        ui: &mut Ui,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> egui::InnerResponse<R> {
        let info = egui::UiStackInfo::default().with_tag_value(TEXT_STYLES, self);
        ui.scope_builder(egui::UiBuilder::new().ui_stack_info(info), content)
    }

    /// Named styles in the order used by TextStylePage.
    pub fn entries(&self) -> [(&'static str, TextStyle); 14] {
        [
            ("title1", self.title1),
            ("title2", self.title2),
            ("title3", self.title3),
            ("title4", self.title4),
            ("headline1", self.headline1),
            ("headline2", self.headline2),
            ("subtitle", self.subtitle),
            ("main", self.main),
            ("paragraph", self.paragraph),
            ("body1", self.body1),
            ("body2", self.body2),
            ("button", self.button),
            ("footnote1", self.footnote1),
            ("footnote2", self.footnote2),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn font_bytes_require_a_parseable_face_at_the_requested_index() {
        let defaults = egui::FontDefinitions::default();
        let bytes = defaults.font_data["Hack"].font.to_vec();
        assert!(font_from_bytes(Vec::new(), 0).is_none());
        assert!(font_from_bytes(bytes[..16].to_vec(), 0).is_none());
        assert!(font_from_bytes(bytes.clone(), 1).is_none());
        let ptr = bytes.as_ptr();
        let loaded = font_from_bytes(bytes, 0).unwrap();
        assert_eq!(loaded.index, 0);
        assert_eq!(loaded.font.as_ptr(), ptr);
        assert!(font_has_glyph(&loaded, 'A'));
        assert!(!font_has_glyph(&loaded, '设'));
        let mut invalid = loaded;
        invalid.index = 1;
        assert!(!font_has_glyph(&invalid, 'A'));
    }

    #[test]
    fn family_names_share_storage_but_registration_is_resolved_again() {
        let check = |first, second, expected: &str| {
            let (FontFamily::Name(a), FontFamily::Name(b)) = (first, second) else {
                panic!("expected a named family");
            };
            assert_eq!(&*a, expected);
            assert!(Arc::ptr_eq(&a, &b));
        };
        for (weight, name) in [
            (FontWeight::Normal, "Miuix Text"),
            (FontWeight::Medium, "Miuix Medium"),
            (FontWeight::Semibold, "Miuix Semibold"),
            (FontWeight::Bold, "Miuix Bold"),
        ] {
            check(weight.family(), weight.family(), name);
        }
        check(control_family(), control_family(), "Miuix Control");
        check(navigation_family(), navigation_family(), "Miuix Navigation");

        let mut defs = egui::FontDefinitions::default();
        let stack = defs.families[&FontFamily::Proportional].clone();
        let bold = FontWeight::Bold;
        defs.families
            .insert(FontFamily::Name("Miuix Subtitle".into()), stack.clone());
        check(bold.resolve(&defs), bold.resolve(&defs), "Miuix Subtitle");
        defs.families.insert(bold.family(), stack);
        check(bold.resolve(&defs), bold.family(), "Miuix Bold");
    }

    #[test]
    fn text_styles_survive_scheme_changes_and_reset_per_context() {
        let ctx = egui::Context::default();
        let other = egui::Context::default();
        let custom = TextStyles {
            main: TextStyle::new(19.).medium(),
            subtitle: TextStyle::new(16.).bold(),
            ..Default::default()
        };
        let check = |ctx: &egui::Context, expected: TextStyles| {
            let _ = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    assert_eq!(TextStyles::of(ui), expected);
                    let layout = crate::Text::new("Main").layout(ui, Vec2::INFINITY);
                    assert_eq!(layout.font_size, expected.main.font_size);
                });
            });
        };
        check(&ctx, TextStyles::default());
        custom.apply(&ctx);
        crate::Colors::fixed(true).apply(&ctx);
        check(&ctx, custom);
        check(&other, TextStyles::default());
        crate::Palette::LIGHT.apply(&ctx);
        check(&ctx, custom);
        TextStyles::default().apply(&ctx);
        check(&ctx, TextStyles::default());
    }

    #[test]
    fn text_scale_matches_upstream() {
        let entries = TextStyles::default().entries();
        assert_eq!(
            entries.map(|(_, s)| s.font_size),
            [
                32., 24., 20., 18., 17., 16., 14., 17., 17., 16., 14., 17., 13., 11.
            ]
        );
        for (name, style) in entries {
            assert_eq!(style.font_weight == FontWeight::Bold, name == "subtitle");
            assert_eq!(style.line_height_em, (name == "paragraph").then_some(1.2));
        }
    }

    #[test]
    fn unregistered_faces_use_the_proportional_stack() {
        let ctx = egui::Context::default();
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                for (_, style) in TextStyles::default().entries() {
                    let job = style.layout_job(ui, "Hello", Color32::WHITE, 300.);
                    let format = &job.sections[0].format;
                    assert_eq!(format.font_id, FontId::proportional(style.font_size));
                    assert_eq!(format.line_height, Some(style.line_height_points()));
                    let galley = ui.painter().layout_job(job);
                    assert_eq!(
                        style.galley_offset(ui, &galley),
                        vec2(0., style.top_offset(ui))
                    );
                }
            });
        });
    }

    #[test]
    fn ideographic_script_detection_handles_mixed_and_supplementary_text() {
        assert!("中文かなカナ한글\u{20000}".chars().all(is_cjk));
        assert!(!"0123 ABC àéø".chars().any(is_cjk));
    }

    #[test]
    fn centered_baseline_tracks_script_and_extra_leading() {
        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        let stack = fonts.families[&FontFamily::Proportional].clone();
        fonts.families.insert(FontWeight::Normal.family(), stack);
        ctx.set_fonts(fonts);
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let baseline = |s: TextStyle, text: &str| {
                    let job = s.layout_job(ui, text, Color32::WHITE, 200.);
                    let galley = ui.painter().layout_job(job);
                    galley.rows[0].glyphs[0].pos.y + s.galley_offset(ui, &galley).y
                };
                let style = TextStyle::new(20.);
                let latin = baseline(style, "Sample");
                let mixed = baseline(style, "Sample 中文");
                assert!(mixed > latin);
                let spaced = style.line_height(1.5);
                let leading = spaced.line_height_points() - style.line_height_points();
                assert!((baseline(spaced, "Sample") - latin - leading * 0.5).abs() < 0.001);
                let empty = ui
                    .painter()
                    .layout_job(style.layout_job(ui, "", Color32::WHITE, 1.));
                assert_eq!(style.galley_offset(ui, &empty), Vec2::ZERO);
                let mut centered = style.layout_job(ui, "Center", Color32::WHITE, 100.);
                centered.halign = egui::Align::Center;
                let centered = ui.painter().layout_job(centered);
                assert_eq!(style.galley_offset(ui, &centered).x, 0.);
            });
        });
    }

    #[test]
    fn optical_inset_stays_inside_a_tight_multiline_box() {
        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        let stack = fonts.families[&FontFamily::Proportional].clone();
        fonts.families.insert(FontWeight::Normal.family(), stack);
        ctx.set_fonts(fonts);
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let style = TextStyles::default().title1;
                let sample = "天地\nFull width";
                let layout = |width| style.layout_galley(ui, sample, Color32::WHITE, width);
                let wide = layout(500.);
                assert!(style.galley_offset(ui, &wide).x > 0.);
                let width = wide.rect.right();
                let tight = layout(width);
                let dx = style.galley_offset(ui, &tight).x;
                assert!(
                    tight
                        .rows
                        .iter()
                        .all(|row| row.rect().right() + dx <= width + 0.001)
                );
                assert_eq!(tight.text(), sample);
            });
        });
    }

    #[test]
    fn wrapped_lines_preserve_breaks_indents_and_cached_layout() {
        let ctx = egui::Context::default();
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let style = TextStyle::new(17.);
                let text = "First second third fourth\n  New paragraph";
                let width = 92.;
                let original =
                    ui.painter()
                        .layout_job(style.layout_job(ui, text, Color32::WHITE, width));
                let aligned = style.layout_galley(ui, text, Color32::WHITE, width);
                assert_eq!(aligned.text(), text);
                assert_eq!(original.rows.len(), aligned.rows.len());
                assert!(aligned.rows.len() >= 3);
                for (index, (a, b)) in original.rows.iter().zip(&aligned.rows).enumerate() {
                    assert_eq!(a.text(), b.text());
                    assert!(b.rect().right() <= width.max(a.rect().right()));
                    if index == 0 || original.rows[index - 1].ends_with_newline {
                        assert_eq!(a.pos, b.pos);
                    }
                }
            });
        });
    }

    #[test]
    fn wrapped_header_keeps_the_last_fitting_word_at_larger_font_sizes() {
        let ctx = egui::Context::default();
        let mut defs = egui::FontDefinitions::default();
        defs.families
            .insert(FontWeight::Normal.family(), vec!["Hack".into()]);
        ctx.set_fonts(defs);
        set_platform_metrics(&ctx, true);
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                for size in [20., 30.] {
                    let style = TextStyle::new(size);
                    let width = style.single_line_width(ui, "A B").unwrap();
                    for align in [egui::Align::Min, egui::Align::Max] {
                        ui.with_layout(egui::Layout::top_down(align), |ui| {
                            let line =
                                app_bar_line(ui, "A B C D", style, Color32::WHITE, width, true);
                            assert_eq!(line.job.halign, align);
                            assert_eq!(line.rows.len(), 2);
                            assert_eq!(line.rows[0].text().trim_end(), "A B");
                            assert_eq!(line.rows[1].text(), "C D");
                            assert_eq!(line.size().y, 2. * style.line_height_for(ui));
                            assert!(line.size().x <= width);
                        });
                    }
                }
            });
        });
    }

    #[test]
    fn compact_title_ellipsis_checks_unrounded_advances_at_the_pixel_boundary() {
        let ctx = egui::Context::default();
        let mut defs = egui::FontDefinitions::default();
        defs.families
            .insert(FontWeight::Normal.family(), vec!["Hack".into()]);
        ctx.set_fonts(defs);
        set_platform_metrics(&ctx, true);
        // At 2.25x, both adjacent pixel widths map to one egui cache key.
        for scale in [1., 1.25, 2.25] {
            let mut raw = egui::RawInput::default();
            raw.viewports
                .get_mut(&raw.viewport_id)
                .unwrap()
                .native_pixels_per_point = Some(scale);
            let _ = ctx.run(raw, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let style = TextStyle::new(20.).medium();
                    let text = "MMMMMMMMMMMM";
                    let fit = style.single_line_width(ui, "MMMMM…").unwrap();
                    for (width, expected) in [(fit, "MMMMM…"), (fit - 1. / scale, "MMMM…")] {
                        let line = app_bar_line(ui, text, style, Color32::WHITE, width, false);
                        assert!(line.elided);
                        assert_eq!(line.text(), text);
                        assert_eq!(line.job.wrap.max_width, width);
                        let visible: String = line.rows[0].glyphs.iter().map(|g| g.chr).collect();
                        assert_eq!(visible, expected);
                        assert!(style.single_line_width(ui, &visible).unwrap() <= width);
                    }
                });
            });
        }
    }

    #[test]
    fn control_family_is_optional_and_preserves_explicit_weights() {
        for install_control in [false, true] {
            let ctx = egui::Context::default();
            let mut fonts = egui::FontDefinitions::default();
            let stack = fonts.families[&FontFamily::Proportional].clone();
            fonts
                .families
                .insert(FontWeight::Normal.family(), stack.clone());
            fonts
                .families
                .insert(FontWeight::Medium.family(), stack.clone());
            if install_control {
                fonts.families.insert(control_family(), stack);
            }
            ctx.set_fonts(fonts);
            let _ = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let regular = TextStyle::new(17.);
                    let expected = if install_control {
                        control_family()
                    } else {
                        FontWeight::Normal.family()
                    };
                    assert_eq!(regular.control_font_id(ui), FontId::new(17., expected));
                    assert_eq!(regular.font_id(ui).family, FontWeight::Normal.family());
                    assert_eq!(
                        regular.medium().control_font_id(ui).family,
                        FontWeight::Medium.family()
                    );
                    assert_eq!(
                        regular.bold().control_font_id(ui),
                        regular.bold().font_id(ui)
                    );
                });
            });
        }
    }

    #[test]
    fn text_styles_resolve_missing_weights_before_measuring_or_painting() {
        let ctx = egui::Context::default();
        let mut defs = egui::FontDefinitions::default();
        let stack = defs.families[&FontFamily::Monospace].clone();
        for family in [
            FontWeight::Normal.family(),
            FontWeight::Bold.family(),
            control_family(),
        ] {
            defs.families.insert(family, stack.clone());
        }
        defs.families.insert(FontWeight::Medium.family(), vec![]);
        ctx.set_fonts(defs);
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let style = TextStyle::new(17.);
                let medium = style.medium();
                assert_eq!(medium.font_id(ui), style.font_id(ui));
                assert_eq!(style.semibold().font_id(ui), style.bold().font_id(ui));
                for platform in [false, true, false] {
                    set_platform_metrics(ctx, platform);
                    assert_eq!(uses_platform_metrics(ui), platform);
                    let control = if platform {
                        FontWeight::Normal.family()
                    } else {
                        control_family()
                    };
                    assert_eq!(style.control_font_id(ui).family, control);
                    assert_eq!(medium.control_font_id(ui), style.font_id(ui));
                    let layout = |s: TextStyle| s.layout_galley(ui, "MMMM", Color32::WHITE, 120.);
                    let line = layout(medium);
                    assert_eq!(line.job, layout(style).job);
                    assert_eq!(
                        medium.galley_offset(ui, &line),
                        style.galley_offset(ui, &line)
                    );
                    let width = medium.single_line_width(ui, "MMMM");
                    assert_eq!(width.is_some(), platform);
                    assert_eq!(width, style.single_line_width(ui, "MMMM"));
                }
            });
        });
        let mut empty = egui::FontDefinitions::default();
        empty.families.insert(FontWeight::Normal.family(), vec![]);
        empty.families.insert(control_family(), vec![]);
        ctx.set_fonts(empty);
        set_platform_metrics(&ctx, true);
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                assert!(!uses_platform_metrics(ui));
                let style = TextStyle::new(17.);
                assert_eq!(style.control_font_id(ui), FontId::proportional(17.));
                assert_eq!(style.medium().font_id(ui), FontId::proportional(17.));
                assert_eq!(style.line_height_for(ui), style.line_height_points());
            });
        });
    }

    #[test]
    fn text_styles_keep_the_first_visible_baseline_after_empty_lines() {
        let ctx = egui::Context::default();
        let mut defs = egui::FontDefinitions::default();
        let stack = defs.families[&FontFamily::Proportional].clone();
        defs.families.insert(FontWeight::Normal.family(), stack);
        ctx.set_fonts(defs);
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                for platform in [false, true] {
                    set_platform_metrics(ctx, platform);
                    let style = TextStyle::new(18.).line_height(2.);
                    let measure = |text| style.layout_galley(ui, text, Color32::WHITE, 200.);
                    let plain = measure("Heading");
                    let spaced = measure("\n\nHeading");
                    let baseline = |g: &Galley, index: usize| {
                        style.galley_offset(ui, g).y + g.rows[index].glyphs[0].pos.y
                    };
                    assert_eq!(spaced.rows[2].pos.y, 72.);
                    assert_eq!(baseline(&plain, 0), baseline(&spaced, 2));
                    assert_eq!(style.galley_offset(ui, &measure("\n\n")), Vec2::ZERO);
                }
            });
        });
    }

    #[test]
    fn leading_fallback_keeps_the_primary_baseline_after_a_font_reload() {
        let ctx = egui::Context::default();
        let mut previous = None;
        for face in ["Ubuntu-Light", "Hack"] {
            let mut fonts = egui::FontDefinitions::default();
            fonts.families.insert(
                FontWeight::Normal.family(),
                vec![
                    face.into(),
                    "NotoEmoji-Regular".into(),
                    "emoji-icon-font".into(),
                ],
            );
            ctx.set_fonts(fonts);
            let mut raw = egui::RawInput::default();
            raw.viewports
                .get_mut(&raw.viewport_id)
                .unwrap()
                .native_pixels_per_point = Some(1.75);
            let mut ascent = None;
            let _ = ctx.run(raw, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    for platform in [true, false] {
                        set_platform_metrics(ctx, platform);
                        let ordinary = TextStyle::new(17.);
                        for style in [ordinary, ordinary.line_height(1.2)] {
                            let layout = |s| style.layout_galley(ui, s, Color32::WHITE, 120.);
                            let plain = layout("A");
                            let primary = &plain.rows[0].glyphs[0];
                            if platform {
                                ascent =
                                    Some(face_metrics(ctx, &style.font_id(ui)).unwrap().ascent);
                            }
                            let target = primary.pos.y + style.galley_offset(ui, &plain).y;
                            for s in ["⌘A\nA", "😀A\nA", "⌘\nA"] {
                                let mixed = layout(s);
                                assert_eq!(mixed.rows.len(), 2);
                                let first = &mixed.rows[0].glyphs[0];
                                assert_ne!(first.font_impl_ascent, first.font_ascent);
                                let dy = style.galley_offset(ui, &mixed).y;
                                for g in mixed.rows.iter().flat_map(|row| &row.glyphs) {
                                    if g.chr == 'A' {
                                        assert_eq!(g.pos.y + dy, target, "{face} {platform} {s}");
                                    }
                                }
                            }
                        }
                    }
                });
            });
            assert_ne!(ascent, previous);
            previous = ascent;
        }
    }

    #[test]
    fn layout_resolves_height_per_job_and_fallback_per_paragraph() {
        let ctx = test_metrics_context(true);
        let long = "W".repeat(4097);
        let tail = "Wide labels on a narrow screen";
        let text = format!("{long}\n{tail}");
        for scale in [1., 1.75, 1.25] {
            let mut input = egui::RawInput::default();
            input
                .viewports
                .get_mut(&egui::ViewportId::ROOT)
                .unwrap()
                .native_pixels_per_point = Some(scale);
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    for platform in [true, false, true] {
                        set_platform_metrics(ctx, platform);
                        let base = TextStyle::new(17.).medium();
                        for style in [base, base.line_height(1.2)] {
                            let job = style.layout_job(ui, &text, Color32::WHITE, 100.);
                            let expected_height = Some(style.line_height_for(ui));
                            let expected_face = style.font_id(ui);
                            assert_eq!(job.text, text);
                            assert!(
                                job.sections
                                    .iter()
                                    .all(|s| s.format.line_height == expected_height
                                        && s.format.font_id == expected_face)
                            );
                            if platform {
                                let reference = style.layout_job(ui, tail, Color32::WHITE, 100.);
                                assert_eq!(job.sections[0].byte_range, 0..long.len() + 1);
                                assert_eq!(job.sections.len(), 1 + reference.sections.len());
                                for (actual, expected) in
                                    job.sections[1..].iter().zip(&reference.sections)
                                {
                                    assert_eq!(actual.leading_space, expected.leading_space);
                                    assert_eq!(
                                        &job.text[actual.byte_range.clone()],
                                        &reference.text[expected.byte_range.clone()]
                                    );
                                }
                            }
                        }
                    }
                });
            });
        }
    }

    #[test]
    fn text_styles_keep_wrapping_when_other_paragraphs_need_fallback() {
        let ctx = egui::Context::default();
        let mut defs = egui::FontDefinitions::default();
        let stack = defs.families[&FontFamily::Proportional].clone();
        defs.families.insert(FontWeight::Normal.family(), stack);
        ctx.set_fonts(defs);
        set_platform_metrics(&ctx, true);
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let style = TextStyle::new(17.);
                let measure = |text: &str| style.layout_galley(ui, text, Color32::WHITE, 84.);
                let paragraph = "Wide labels on a narrow screen";
                let reference = measure(paragraph);
                assert!(reference.rows.len() > 1);
                assert!(reference.job.sections.len() > 1);
                for suffix in ["\u{10ffff}".to_owned(), "more content\n".repeat(400)] {
                    let text = format!("{paragraph}\n{suffix}");
                    let multi = measure(&text);
                    assert_eq!(multi.text(), text);
                    assert!(multi.rows[reference.rows.len() - 1].ends_with_newline);
                    for (a, b) in reference.rows.iter().zip(&multi.rows) {
                        assert_eq!(a.text(), b.text());
                        assert_eq!(a.size, b.size);
                        for (a, b) in a.glyphs.iter().zip(&b.glyphs) {
                            assert_eq!(a.pos, b.pos);
                        }
                    }
                }
            });
        });
    }

    #[test]
    fn registered_faces_preserve_utf8_and_allow_word_wrapping() {
        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        let stack = fonts.families[&FontFamily::Proportional].clone();
        for face in [
            FontWeight::Normal,
            FontWeight::Medium,
            FontWeight::Semibold,
            FontWeight::Bold,
        ] {
            fonts.families.insert(face.family(), stack.clone());
        }
        ctx.set_fonts(fonts);
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let text = "Sample text 0123\n天地玄黄";
                for style in [TextStyles::default().title1, TextStyles::default().subtitle] {
                    let job = style.layout_job(ui, text, Color32::WHITE, 64.);
                    assert_eq!(job.text, text);
                    assert!(
                        job.sections
                            .iter()
                            .all(|s| s.format.font_id.family == style.font_weight.family())
                    );
                    let galley = ui.painter().layout_job(job);
                    assert!(galley.rows.len() >= 3);
                }
            });
        });
    }
}
