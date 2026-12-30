// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust adaptation of VariableSymbol.kt and internal/SymbolOutline.kt (Apache-2.0).

use super::{ASCENT, EM_HEIGHT, REGULAR, SymbolRef, SymbolWeights, vector::ImageVector};
use egui::{Color32, Id, Painter, Rect};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum SymbolCategory {
    #[default]
    Core,
    Content,
    Layout,
}

/// Font design units and weight axis supplied separately from the encoded outline.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SymbolMetrics {
    pub advance_width: i16,
    pub advance_width_delta_min: i16,
    pub advance_width_delta_max: i16,
    pub ascent: i16,
    pub descent: i16,
    pub min_weight: f32,
    pub default_weight: f32,
    pub max_weight: f32,
}

impl Default for SymbolMetrics {
    fn default() -> Self {
        Self {
            advance_width: EM_HEIGHT as i16,
            advance_width_delta_min: 0,
            advance_width_delta_max: 0,
            ascent: ASCENT as i16,
            descent: (ASCENT - EM_HEIGHT) as i16,
            min_weight: SymbolWeights::MIN,
            default_weight: REGULAR,
            max_weight: SymbolWeights::MAX,
        }
    }
}

impl SymbolMetrics {
    pub fn em_height(self) -> f32 {
        f32::from(self.ascent) - f32::from(self.descent)
    }

    pub(super) fn clamp_weight(self, weight: f32) -> f32 {
        if weight.is_nan() {
            self.default_weight
        } else {
            weight.clamp(self.min_weight, self.max_weight)
        }
    }

    // Offset into a packed coordinate pair, then the interpolation factor.
    pub(super) fn variation(self, weight: f32) -> (usize, f32) {
        let w = self.clamp_weight(weight);
        let base = self.default_weight;
        if w < base {
            (2, (base - w) / (base - self.min_weight))
        } else if w > base {
            (4, (w - base) / (self.max_weight - base))
        } else {
            (2, 0.0)
        }
    }

    pub(super) fn advance_width_at(self, weight: f32) -> f32 {
        let (offset, factor) = self.variation(weight);
        let delta = if offset == 2 {
            self.advance_width_delta_min
        } else {
            self.advance_width_delta_max
        };
        f32::from(self.advance_width) + f32::from(delta) * factor
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SymbolError {
    InvalidMetrics,
    InvalidEncoding,
    InvalidOutline,
}

impl std::fmt::Display for SymbolError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::InvalidMetrics => "invalid symbol metrics or weight axis",
            Self::InvalidEncoding => "invalid Miuix Base91 payload",
            Self::InvalidOutline => "invalid symbol contour, coordinate or variation data",
        })
    }
}
impl std::error::Error for SymbolError {}

/// An owned, decoded variable outline. Clones share its packed points.
/// Decode once during setup and borrow it when drawing each frame.
///
/// ~~~
/// # fn example(ui: &mut egui::Ui) -> Result<(), miuix::symbols::SymbolError> {
/// use miuix::{Icon, symbols::VariableSymbol};
/// let triangle = VariableSymbol::from_encoded(
///     "Triangle", "L+kg;.*!|[&!/8|[aU&!!K!!c6ag9##P?!!!#(!",
/// )?;
/// ui.add(Icon::from_variable(&triangle).weight(430.).content_description("Up"));
/// assert_eq!(triangle.to_image_vector(330.).nodes.len(), 4);
/// # Ok(()) }
/// ~~~
#[derive(Clone, Debug, PartialEq)]
pub struct VariableSymbol {
    pub name: String,
    pub category: SymbolCategory,
    pub default_color: Option<Color32>,
    metrics: SymbolMetrics,
    pub(super) bytes: Arc<[u8]>,
    pub(super) geometry: Id,
}

impl VariableSymbol {
    /// Decode the upstream encodedData string with default Miuix metrics.
    pub fn from_encoded(name: impl Into<String>, encoded: &str) -> Result<Self, SymbolError> {
        Self::from_encoded_with_metrics(name, encoded, SymbolMetrics::default())
    }

    /// Decode a Base91 outline with custom metrics. Signed axis coordinates must
    /// be ordered with finite intervals. Height and master advances must be positive.
    /// Coordinates and deltas must fit i16. The packed format allows 32767
    /// points and contours. Reject overhang beyond one em on any side.
    pub fn from_encoded_with_metrics(
        name: impl Into<String>,
        encoded: &str,
        metrics: SymbolMetrics,
    ) -> Result<Self, SymbolError> {
        let m = metrics;
        if !(m.min_weight <= m.default_weight
            && m.default_weight <= m.max_weight
            && (m.default_weight - m.min_weight).is_finite()
            && (m.max_weight - m.default_weight).is_finite())
            || m.em_height() <= 0.0
            || m.advance_width <= 0
            || [m.advance_width_delta_min, m.advance_width_delta_max]
                .iter()
                .any(|&d| i32::from(m.advance_width) + i32::from(d) <= 0)
        {
            return Err(SymbolError::InvalidMetrics);
        }
        let bytes: Arc<[u8]> = pack(&decode(encoded)?, m)?.into();
        // Names are not unique. Tint and category never affect mask coverage.
        let geometry = Id::new((
            &bytes,
            m.ascent,
            m.descent,
            [m.min_weight, m.default_weight, m.max_weight].map(f32::to_bits),
        ));
        Ok(Self {
            name: name.into(),
            category: SymbolCategory::Core,
            default_color: None,
            bytes,
            geometry,
            metrics,
        })
    }

    pub fn metrics(&self) -> SymbolMetrics {
        self.metrics
    }

    pub fn width_ratio(&self) -> f32 {
        SymbolRef::Custom(self).width_ratio()
    }

    pub fn advance_width_at(&self, weight: f32) -> f32 {
        self.metrics.advance_width_at(weight)
    }

    #[must_use]
    pub fn to_image_vector(&self, weight: f32) -> ImageVector {
        SymbolRef::Custom(self).to_image_vector(weight)
    }

    pub fn paint_weighted(&self, painter: &Painter, rect: Rect, tint: Color32, weight: f32) {
        SymbolRef::Custom(self).paint_in_box(painter, rect, tint, weight, false);
    }
}

// Miuix uses printable ASCII except double quote, dollar and backslash.
fn decode(encoded: &str) -> Result<Vec<u8>, SymbolError> {
    use SymbolError::InvalidEncoding;
    // With i16 counts and coordinates even a maximal packed outline has
    // fewer than 1 MiB of Base91 text. Bound allocation before parsing.
    if encoded.len() > 1 << 20 {
        return Err(InvalidEncoding);
    }
    let mut bytes = Vec::with_capacity(encoded.len());
    let (mut word, mut bits) = (0u32, 0u32);
    let mut low = None;
    for ch in encoded.bytes() {
        let d = u32::from(match ch {
            b'!' => 0,
            b'#' => 1,
            b'%'..=b'[' => ch - 35,
            b']'..=b'~' => ch - 36,
            _ => return Err(InvalidEncoding),
        });
        let Some(first) = low.take() else {
            low = Some(d);
            continue;
        };
        let v = first + d * 91;
        word |= v << bits;
        bits += if (v & 8191) > 88 { 13 } else { 14 };
        while bits >= 8 {
            bytes.push(word as u8);
            word >>= 8;
            bits -= 8;
        }
    }
    if let Some(last) = low {
        if bits == 0 || (last << bits) > 255 {
            return Err(InvalidEncoding);
        }
        bytes.push((word | (last << bits)) as u8);
    } else if word != 0 {
        return Err(InvalidEncoding);
    }
    Ok(bytes)
}

fn uint(bytes: &mut &[u8]) -> Result<i32, SymbolError> {
    // The largest valid value is a zigzag difference between two i16s.
    let mut value = 0;
    for shift in [0, 7, 14] {
        let (&byte, rest) = bytes.split_first().ok_or(SymbolError::InvalidOutline)?;
        *bytes = rest;
        value |= i32::from(byte & 127) << shift;
        if byte < 128 {
            if shift != 0 && byte == 0 {
                return Err(SymbolError::InvalidOutline);
            }
            return Ok(value);
        }
    }
    Err(SymbolError::InvalidOutline)
}

fn signed(bytes: &mut &[u8]) -> Result<i32, SymbolError> {
    let u = uint(bytes)?;
    Ok((u >> 1) ^ -(u & 1))
}

// Same little-endian records as tools/import-symbols.mjs. Generated catalog
// symbols bypass decoding and continue to read their static records directly.
fn pack(mut bytes: &[u8], m: SymbolMetrics) -> Result<Vec<u8>, SymbolError> {
    use SymbolError::InvalidOutline;
    let count = uint(&mut bytes)? as usize;
    let n = uint(&mut bytes)? as usize;
    if count == 0
        || count > n
        || n > i16::MAX as usize
        || bytes.len() < count + n.div_ceil(8) + 6 * n
    {
        return Err(InvalidOutline);
    }
    let mut out = Vec::with_capacity(8 + 2 * count + 13 * n);
    for x in [
        m.advance_width,
        m.advance_width_delta_min,
        m.advance_width_delta_max,
        count as i16,
    ] {
        out.extend(x.to_le_bytes());
    }
    let mut end = 0;
    for _ in 0..count {
        let size = uint(&mut bytes)? as usize;
        end += size;
        if size == 0 || end > n {
            return Err(InvalidOutline);
        }
        out.extend((end as i16).to_le_bytes());
    }
    if end != n {
        return Err(InvalidOutline);
    }
    let (flags, rest) = bytes
        .split_at_checked(n.div_ceil(8))
        .ok_or(InvalidOutline)?;
    bytes = rest;
    let first = out.len();
    let mut base = [0i32; 2];
    for i in 0..n {
        out.push((flags[i / 8] >> (i % 8)) & 1);
        for coord in &mut base {
            *coord += signed(&mut bytes)?;
            out.extend(
                i16::try_from(*coord)
                    .map_err(|_| InvalidOutline)?
                    .to_le_bytes(),
            );
        }
        out.extend([0; 8]);
    }
    for offset in [5, 9] {
        for p in out[first..].as_chunks_mut::<13>().0 {
            for j in [offset, offset + 2] {
                let delta = i16::try_from(signed(&mut bytes)?).map_err(|_| InvalidOutline)?;
                p[j..j + 2].copy_from_slice(&delta.to_le_bytes());
            }
        }
    }
    if !bytes.is_empty() {
        return Err(InvalidOutline);
    }
    // Bound the extra texture area for custom points, including control
    // points. Linear interpolation keeps the whole axis inside these bounds.
    let h = m.em_height() as i32;
    for p in out[first..].as_chunks::<13>().0 {
        let at = |i| i32::from(super::short(p, i));
        for (dx, dy, advance) in [
            (0, 0, 0),
            (at(5), at(7), m.advance_width_delta_min),
            (at(9), at(11), m.advance_width_delta_max),
        ] {
            let w = i32::from(m.advance_width) + i32::from(advance);
            let y = i32::from(m.ascent) - at(3) - dy;
            if !(-h..=w + h).contains(&(at(1) + dx)) || !(-h..=2 * h).contains(&y) {
                return Err(InvalidOutline);
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Icon, Symbol,
        symbols::{Coverage, painter::VariableSymbolPainter, vector::PathNode},
    };
    use egui::{Context, Vec2, pos2, vec2};

    const TRIANGLE: &str = "L+kg;.*!|[&!/8|[aU&!!K!!c6ag9##P?!!!#(!";

    #[test]
    fn upstream_encoding_matches_the_catalog_at_fractional_and_extreme_weights() {
        // Add.kt, compose-miuix-ui contributors, Apache-2.0.
        let encoded = "'~d!tF!5Rpp&;(^%*!=!:o#!-IX](~B!U!)j*!8!6o&~0Pc:&!C!.N;;%IW/(~^7jr'~/I;[(~D!U!WR(!>L#P)!A~Q9&!IWGG01w[dlTL5KHZ)wUEK0Is+&S0o:V-rU^%.8{rd>S>35F-,wJF385sA#^2X]C)O?WGS9J!Z%m73pQ#VLdKV-Gx#PR+(s&~*!bCGGR+_!Y%h7{d4(PLuaX-uD^%,8jr&%`LMb'P@!bK)T@!>#E-.wHu.8jr#!";
        let custom = VariableSymbol::from_encoded("Add", encoded).unwrap();
        let builtin = SymbolRef::Catalog(Symbol::Add);
        assert_eq!(
            custom.bytes.as_ref(),
            &builtin.bytes()[..custom.bytes.len()]
        );
        // Identical names and geometry still use different cache namespaces.
        let ctx = Context::default();
        let texture = |source: SymbolRef<'_>, weight| {
            source.with_mask(
                &ctx,
                ([32; 2], Vec2::splat(32.)),
                weight,
                4096,
                Coverage::Area,
                |id, _, _| id,
            )
        };
        let copy = custom.clone();
        assert_eq!(copy, custom);
        assert!(Arc::ptr_eq(&copy.bytes, &custom.bytes));
        let source = SymbolRef::Custom(&custom);
        assert_ne!(texture(builtin, REGULAR), texture(source, REGULAR));
        assert_eq!(
            texture(source, f32::NAN),
            texture(SymbolRef::Custom(&copy), REGULAR)
        );
        assert_ne!(texture(source, 418.), texture(source, 418.25));
        for weight in [150., 305., f32::NAN, 418.25, 700.] {
            assert_eq!(
                custom.to_image_vector(weight),
                Symbol::Add.to_image_vector(weight)
            );
            let raster = |s: SymbolRef<'_>| {
                s.rasterize_bounds([32; 2], Vec2::splat(32.), weight, 4096, Coverage::Area)
            };
            assert_eq!(raster(SymbolRef::Custom(&custom)), raster(builtin));
        }
    }

    // Three on-curve points (-4, 6), (2, 5), (4, 1). Only the first x
    // varies, by +2 and -2 at the light and heavy ends respectively.
    const WEDGE: &str = "L+kgy'kg3!y'+!!!!!7'!!!!!!";

    #[test]
    fn custom_wedge_preserves_svg_and_overhang_at_the_texture_limit() {
        let metrics = SymbolMetrics {
            advance_width: 8,
            ascent: 8,
            descent: 0,
            ..Default::default()
        };
        let wedge = VariableSymbol::from_encoded_with_metrics("Wedge", WEDGE, metrics).unwrap();
        let vector = wedge.to_image_vector(515.);
        assert_eq!(vector.name, "Wedge@515");
        assert_eq!(
            vector.to_svg(),
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 8 8"><path fill="#000000" fill-opacity="1" fill-rule="nonzero" d="M-5 2L2 3L4 7Z"/></svg>"##
        );
        for coverage in [Coverage::Area, Coverage::Vector] {
            let (mask, footprint) = SymbolRef::Custom(&wedge).rasterize_bounds(
                [8; 2],
                Vec2::splat(8.),
                REGULAR,
                8,
                coverage,
            );
            assert_eq!(mask.size, [8; 2]);
            assert_eq!(footprint, Rect::from_min_max(pos2(-4., 0.), pos2(8., 8.)));
            assert!(mask.pixels.iter().any(|p| p.a() > 0));
        }
    }

    #[test]
    fn truncated_or_inconsistent_external_contours_are_fallible() {
        for end in 0..WEDGE.len() {
            assert!(VariableSymbol::from_encoded("short", &WEDGE[..end]).is_err());
        }
        for bad in [
            WEDGE.replacen('k', "s", 1), // four points claimed in a three-point record
            WEDGE.replacen('k', "R", 1), // empty contour
            format!("{WEDGE}!!"),        // one trailing byte
            "L+kgy'kg3!y'n%Y9!!t3!!!!!!!".to_owned(), // overlong first variation
        ] {
            assert_eq!(
                VariableSymbol::from_encoded("bad", &bad),
                Err(SymbolError::InvalidOutline)
            );
        }
    }

    #[test]
    fn custom_metrics_drive_vector_icon_and_painter_without_changing_layout() {
        let metrics = SymbolMetrics {
            advance_width: 1200,
            advance_width_delta_min: -200,
            advance_width_delta_max: 100,
            ascent: 1000,
            descent: 0,
            min_weight: 100.,
            default_weight: 400.,
            max_weight: 900.,
        };
        let mut s = VariableSymbol::from_encoded_with_metrics("Up", TRIANGLE, metrics).unwrap();
        s.default_color = Some(Color32::GREEN);
        assert_eq!(s.width_ratio(), 1.2);
        assert_eq!(s.advance_width_at(250.), 1100.);
        assert_eq!(s.advance_width_at(650.), 1250.);
        assert_eq!(s.to_image_vector(f32::NAN).viewport, vec2(1200., 1000.));
        let light = s.to_image_vector(-1.);
        assert_eq!(light.nodes[0], PathNode::MoveTo(pos2(300., 1000.)));
        let bold = s.to_image_vector(999.);
        assert_eq!(bold.fill, Color32::GREEN);
        assert_eq!(bold.viewport, vec2(1300., 1000.));
        assert_eq!(bold.nodes[0], PathNode::MoveTo(pos2(100., 1000.)));
        let mut p = VariableSymbolPainter::from_variable(&s);
        assert_eq!(p.weight(), 400.);
        p.set_weight(650.);
        let _ = Context::default().run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let fitted = ui.add(Icon::from_variable(&s).weight_with(|| 250.));
                let retained = ui.add(p.icon().tint(None));
                assert!((fitted.rect.width() - 28.8).abs() < 0.1);
                assert!((retained.rect.width() - fitted.rect.width()).abs() < 0.1);
                assert_eq!(ui.add(s.widget()).rect.size(), Vec2::splat(24.));
            });
        });
    }

    #[test]
    fn identical_names_never_select_a_different_axis_or_outline_from_the_cache() {
        let a = VariableSymbol::from_encoded("Up", TRIANGLE).unwrap();
        let b = VariableSymbol::from_encoded_with_metrics(
            "Up",
            TRIANGLE,
            SymbolMetrics {
                default_weight: 450.,
                ..Default::default()
            },
        )
        .unwrap();
        let ctx = Context::default();
        let texture = |s: &VariableSymbol| {
            SymbolRef::Custom(s).with_mask(
                &ctx,
                ([32; 2], Vec2::splat(32.)),
                450.,
                4096,
                Coverage::Area,
                |id, _, _| id,
            )
        };
        assert_eq!(texture(&a), texture(&a.clone()));
        assert_ne!(texture(&a), texture(&b));
    }

    #[test]
    fn rejects_bad_alphabet_varints_lengths_coordinates_and_metrics() {
        for text in [
            "",
            "!",
            "未编码",
            "$",
            "#!!",
            "^(;!",
            "L+kg#",
            "#!_(4PH#",
            "L+kg&~`/!!!!!!!!!!!!!!!!!!!!",
        ] {
            assert!(VariableSymbol::from_encoded("bad", text).is_err(), "{text}");
        }
        assert!(VariableSymbol::from_encoded("trailing", &format!("{TRIANGLE}!")).is_err());
        for m in [
            SymbolMetrics {
                ascent: -290,
                ..Default::default()
            },
            SymbolMetrics {
                advance_width_delta_min: -1330,
                ..Default::default()
            },
            SymbolMetrics {
                default_weight: f32::NAN,
                ..Default::default()
            },
            SymbolMetrics {
                max_weight: 250.,
                ..Default::default()
            },
        ] {
            assert_eq!(
                VariableSymbol::from_encoded_with_metrics("bad", TRIANGLE, m),
                Err(SymbolError::InvalidMetrics)
            );
        }
    }
}
