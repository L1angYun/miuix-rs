// Copyright 2025, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of the Apache-2.0 theme/TextStyles.kt.

//! The Miuix text scale. Sizes are logical points, line heights are in em.
//!
//! ```
//! # fn example(ui: &mut egui::Ui) {
//! use miuix::typography::TextStyles;
//! let styles = TextStyles::default();
//! let job = styles.paragraph.layout_job(
//!     ui, "A paragraph of text", ui.visuals().text_color(), ui.available_width(),
//! );
//! ui.label(job);
//! # }
//! ```

use egui::{
    Color32, FontFamily, FontId, Ui,
    text::{LayoutJob, TextFormat},
};

/// Faces used by the upstream text scale. Register the corresponding families
/// in the host's font definitions to supply real regular and bold outlines.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum FontWeight {
    #[default]
    Normal,
    Bold,
}

impl FontWeight {
    /// The optional Miuix family for this weight. The regular face uses the
    /// MiSans metrics when registered. Other hosts can use the default stack.
    pub fn family(self) -> FontFamily {
        FontFamily::Name(
            match self {
                Self::Normal => "Miuix Text",
                Self::Bold => "Miuix Bold",
            }
            .into(),
        )
    }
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
        let family = ui.fonts(|fonts| {
            let names = fonts.families();
            let face = self.font_weight.family();
            if names.contains(&face) {
                return face;
            }
            let subtitle = FontFamily::Name("Miuix Subtitle".into());
            if self.font_weight == FontWeight::Bold && names.contains(&subtitle) {
                return subtitle;
            }
            FontFamily::Proportional
        });
        FontId::new(self.font_size, family)
    }

    /// Native Miuix single-line metrics, independent of desktop font padding.
    pub fn line_height_points(self) -> f32 {
        self.font_size * self.line_height_em.unwrap_or(1.17)
    }

    /// Offset from a line box's top edge to an egui galley's origin.
    /// egui keeps the font's own ascent when line height is overridden.
    pub fn top_offset(self, ui: &Ui) -> f32 {
        let id = self.font_id(ui);
        (self.line_height_points() - ui.fonts(|fonts| fonts.row_height(&id))) * 0.5
    }

    /// Build a wrappable egui text job with the selected font and line height.
    pub fn layout_job(self, ui: &Ui, text: &str, color: Color32, max_width: f32) -> LayoutJob {
        let font = self.font_id(ui);
        let mut format = TextFormat::simple(font, color);
        format.line_height = Some(self.line_height_points());
        let mut job = LayoutJob::default();
        job.wrap.max_width = max_width;
        if format.font_id.family == FontWeight::Normal.family() && !text.is_empty() {
            layout_misans(ui, text, &format, &mut job);
        } else {
            job.append(text, 0., format);
        }
        job
    }
}

// Android accumulates fractional advances. egui 0.32 rounds after each glyph,
// which can shift the last glyph several pixels or change a line break.
// Reconcile full-em ideographs and MiSans Latin tracking at section boundaries
// while leaving wrapping and glyph rasterization to egui.
fn layout_misans(ui: &Ui, text: &str, format: &TextFormat, job: &mut LayoutJob) {
    let font = &format.font_id;
    let scale = ui.pixels_per_point();
    ui.fonts(|fonts| {
        let em = fonts.glyph_width(font, '天');
        if !fonts.has_glyph(font, '天') || em <= 0. {
            job.append(text, 0., format.clone());
            return;
        }
        let mut ideal: f32 = 0.;
        let mut actual: f32 = 0.;
        let mut start = 0;
        let mut leading = 0.;
        let mut prev = '\0';
        for (offset, ch) in text.char_indices() {
            if ch == '\n' {
                ideal = 0.;
                actual = 0.;
                prev = ch;
                continue;
            }
            let tracking = if prev.is_ascii_alphabetic() && ch.is_ascii_alphabetic() {
                -0.015
            } else if prev.is_ascii_punctuation() && ch.is_ascii_punctuation() {
                0.022
            } else if prev.is_ascii_digit() && ch.is_ascii_digit() {
                0.003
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
            let advance = fonts.glyph_width(font, ch);
            let width_em = match ch {
                ' ' if prev.is_ascii_alphanumeric() => 0.20,
                ' ' => 0.25,
                _ => advance / em,
            };
            ideal += width_em * font.size * scale;
            actual += (advance * scale).round();
            prev = ch;
        }
        job.append(&text[start..], leading, format.clone());
    });
}

/// The same fourteen independently configurable roles as MiuixTheme.textStyles.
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
                }
            });
        });
    }

    #[test]
    fn registered_faces_preserve_utf8_and_allow_word_wrapping() {
        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        let stack = fonts.families[&FontFamily::Proportional].clone();
        for face in [FontWeight::Normal, FontWeight::Bold] {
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
