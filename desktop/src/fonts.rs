// SPDX-License-Identifier: GPL-3.0-only

use egui::{FontDefinitions, FontFamily};
use std::path::{Path, PathBuf};

pub(crate) const CJK_FALLBACK: &str = "CJK fallback";

/// Load Chinese text faces for a new egui context without installing them.
///
/// Tries MIUIX_FONT (relative to the process working directory) before common
/// system locations. Returns None if no face can be parsed at index zero.
/// For trusted overrides missing 设, append a system face that covers it.
/// This probe cannot guarantee coverage of every requested character.
///
/// Call once during setup, before the first frame. Clone the definitions for
/// additional windows to share font data. Each call reads the current environment
/// and filesystem. No font bytes or failed lookups are cached globally.
///
/// ```
/// # fn setup(ctx: &egui::Context) {
/// if let Some(fonts) = miuix_tauri::system_fonts() {
///     ctx.set_fonts(fonts);
/// }
/// # }
/// ```
pub fn system_fonts() -> Option<FontDefinitions> {
    let chosen = std::env::var_os("MIUIX_FONT").map(PathBuf::from);
    load(chosen.as_deref(), |path| {
        // Windows system paths are relative on Unix. Only an explicit
        // override should trigger a lookup in the working directory.
        if !path.is_absolute() && Some(path) != chosen.as_deref() {
            return None;
        }
        std::fs::read(path).ok()
    })
    .map(|(fonts, _)| fonts)
}

// Report whether the selected face came from the explicit override so that
// the gallery can add its own foreground and subtitle families.
pub(crate) fn load(
    chosen: Option<&Path>,
    read: impl Fn(&Path) -> Option<Vec<u8>>,
) -> Option<(FontDefinitions, bool)> {
    load_for(chosen, read, '设')
}

fn load_for(
    chosen: Option<&Path>,
    read: impl Fn(&Path) -> Option<Vec<u8>>,
    probe: char,
) -> Option<(FontDefinitions, bool)> {
    use miuix::typography::{FontWeight, font_from_bytes, font_has_glyph};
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
    let (path, data, explicit) = chosen
        .into_iter()
        .map(|p| (p, true))
        .chain(paths.into_iter().map(|s| (Path::new(s), false)))
        .find_map(|(p, explicit)| load(p).map(|data| (p, data, explicit)))?;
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
    // Append after all existing faces, before cloning stacks for named weights.
    // Keep the override's metrics and do not promote fallback MiSans to primary.
    if explicit
        && !font_has_glyph(&fonts.font_data["CJK"], probe)
        && let Some(fallback) = paths
            .into_iter()
            .map(Path::new)
            .filter(|candidate| *candidate != path)
            .filter_map(load)
            .find(|face| font_has_glyph(face, probe))
    {
        fonts.font_data.insert(CJK_FALLBACK.into(), fallback.into());
        for family in [FontFamily::Proportional, FontFamily::Monospace] {
            fonts
                .families
                .entry(family)
                .or_default()
                .push(CJK_FALLBACK.into());
        }
    }
    let mut text = fonts.families[&FontFamily::Proportional].clone();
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
    Some((fonts, explicit))
}

#[cfg(test)]
mod tests {
    use super::*;
    use miuix::typography::{FontWeight, control_family, navigation_family};
    use std::sync::Arc;

    #[test]
    fn fallback_skips_broken_and_non_covering_faces_without_reordering_existing_glyphs() {
        // A portable surrogate for the CJK probe. U+0531 exists in the
        // bundled Hack face but not in Ubuntu-Light.
        let probe = '\u{0531}';
        let custom = Path::new("local/MiSans-Medium.ttf");
        let defaults = FontDefinitions::default();
        let make = |available| {
            load_for(
                Some(custom),
                |path| {
                    if path == custom
                        || path.ends_with("msyh.ttc")
                        || path.ends_with("MiSans-Bold.ttf")
                    {
                        Some(defaults.font_data["Ubuntu-Light"].font.to_vec())
                    } else if path.ends_with("MiSans-Medium.ttf") {
                        Some(vec![0; 16])
                    } else if available && path.ends_with("simhei.ttf") {
                        Some(defaults.font_data["Hack"].font.to_vec())
                    } else {
                        None
                    }
                },
                probe,
            )
            .unwrap()
            .0
        };
        let original = make(false);
        let fallback = make(true);
        assert!(!original.font_data.contains_key(CJK_FALLBACK));
        assert_eq!(
            fallback.font_data[CJK_FALLBACK].font,
            defaults.font_data["Hack"].font
        );
        for (family, before) in &original.families {
            let (last, prefix) = fallback.families[family].split_last().unwrap();
            assert_eq!(last, CJK_FALLBACK);
            assert_eq!(prefix, before.as_slice());
        }
        assert!(!fallback.families.contains_key(&control_family()));
        assert!(
            !fallback
                .families
                .contains_key(&FontWeight::Semibold.family())
        );
        let widths = |defs, covered| {
            let ctx = egui::Context::default();
            ctx.set_fonts(defs);
            let mut result = Vec::<f32>::new();
            let _ = ctx.run(Default::default(), |ctx| {
                let id = egui::FontId::proportional(17.);
                result = ctx.fonts(|fonts| {
                    assert_eq!(fonts.has_glyph(&id, probe), covered);
                    "Wi 0123"
                        .chars()
                        .map(|c| fonts.glyph_width(&id, c))
                        .collect()
                });
            });
            result
        };
        assert_eq!(widths(original, false), widths(fallback, true));
    }

    #[test]
    fn covered_override_does_not_open_any_system_cjk_candidate() {
        let custom = Path::new("local/custom.ttf");
        let defaults = FontDefinitions::default();
        let (fonts, explicit) = load_for(
            Some(custom),
            |path| {
                if path == custom {
                    Some(defaults.font_data["Hack"].font.to_vec())
                } else {
                    assert!(path.ends_with("seguisym.ttf") || path.ends_with("MiSans-Bold.ttf"));
                    None
                }
            },
            'A',
        )
        .unwrap();
        assert!(explicit);
        assert!(!fonts.font_data.contains_key(CJK_FALLBACK));
    }

    #[test]
    fn relative_overrides_are_rechecked_and_clones_share_only_font_data() {
        let path = Path::new("fonts/MiSans-Medium.ttf");
        let defaults = FontDefinitions::default();
        let valid = &defaults.font_data["Hack"].font;
        assert!(load(Some(path), |_| None).is_none());
        let (defs, explicit) = load(Some(path), |p| (p == path).then(|| valid.to_vec())).unwrap();
        assert!(explicit);
        assert_eq!(defs.families[&FontFamily::Proportional][0], "CJK");
        assert_eq!(defs.families[&FontFamily::Monospace].last().unwrap(), "CJK");
        assert!(defs.families.contains_key(&navigation_family()));
        assert!(!defs.families.contains_key(&control_family()));
        let mut second = defs.clone();
        assert!(Arc::ptr_eq(
            &defs.font_data["CJK"],
            &second.font_data["CJK"]
        ));
        second.families.clear();
        assert!(!defs.families.is_empty());
        assert!(load(Some(path), |_| Some(vec![0; 16])).is_none());
    }

    #[test]
    fn damaged_override_falls_back_to_the_system_weight_stack_without_demo_fonts() {
        let defaults = FontDefinitions::default();
        let valid = &defaults.font_data["Hack"].font;
        let custom = Path::new("fonts/broken.ttf");
        let (defs, explicit) = load(Some(custom), |path| {
            assert!(!path.ends_with("MiSans-Heavy.ttf"));
            assert!(!path.ends_with("MiSans-Demibold.ttf"));
            if path == custom || path.ends_with("MiSans-Bold.ttf") {
                Some(vec![0; 16])
            } else {
                Some(valid.to_vec())
            }
        })
        .unwrap();
        assert!(!explicit);
        assert_eq!(defs.families[&control_family()][0], "MiSans-Regular");
        assert_eq!(
            defs.families[&FontWeight::Semibold.family()][0],
            "MiSans-Semibold"
        );
        assert!(!defs.families.contains_key(&FontWeight::Bold.family()));
    }
}
