// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from NavExpandTransition.kt, NavExpandRenderer.kt and NavExpansionPreset.kt
// in compose-miuix-ui (Apache-2.0).

//! Geometry and compositing tracks for a component expanding into a page.
//! Supply `1.0 + driver.depth() - layer.index as f32` for the upper entry.
//! Rectangles and radii use egui logical points in one window coordinate system,
//! including the full source drawing and its clipped landing area.

use super::driver::VISIBILITY_THRESHOLD;
use egui::{Color32, Rect, Vec2, emath::TSTransform, lerp, vec2};

#[cfg(test)]
mod tests;

pub(super) const SOURCE_COVER_END: f32 = 0.24;

/// An opaque destination surface is required beneath the fading page.
/// Resolve the preset against the host first, then the result against the source.
pub fn nav_expansion_container_color(
    preferred: Option<Color32>,
    fallback: Option<Color32>,
) -> Option<Color32> {
    preferred
        .filter(|c| c.a() == 255)
        .or_else(|| fallback.filter(|c| c.a() == 255))
}

/// Flatten the spring's residual motion near each endpoint. The quintic joins
/// the flat hold to the linear middle with matching first and second derivatives.
pub fn nav_expand_progress(progress: f32) -> f32 {
    const REST: f32 = 2. * VISIBILITY_THRESHOLD;
    const APPROACH: f32 = 0.08;
    let p = progress.clamp(0., 1.);
    let distance = p.min(1. - p);
    if distance >= APPROACH {
        return p;
    }
    if distance <= REST {
        return if p < 0.5 { 0. } else { 1. };
    }
    let t = (distance - REST) / (APPROACH - REST);
    let slope = (APPROACH - REST) / APPROACH;
    let eased =
        APPROACH * t * t * t * (10. - 4. * slope + t * (-15. + 7. * slope + t * (6. - 3. * slope)));
    if p < 0.5 { eased } else { 1. - eased }
}

/// Clamped smoothstep for each reversible reveal track.
pub fn nav_expand_fraction(progress: f32, start: f32, end: f32) -> f32 {
    if start == end {
        return if progress < start { 0. } else { 1. };
    }
    let t = ((progress - start) / (end - start)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

/// The last measured return destination and recorded drawing can remain
/// usable after a source scrolls off the screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NavExpandSourceBounds {
    pub full: Rect,
    pub visible: Rect,
    pub is_live_visible: bool,
}

impl NavExpandSourceBounds {
    pub const fn new(full: Rect, visible: Rect) -> Self {
        Self {
            full,
            visible,
            is_live_visible: true,
        }
    }

    #[must_use]
    pub const fn with_live_visibility(mut self, live: bool) -> Self {
        self.is_live_visible = live;
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NavExpandOptions {
    /// Centered fallback size as a fraction of the host.
    pub initial_scale: f32,
    /// Radius at the source endpoint.
    pub source_radius: f32,
    /// Optional physical radii clockwise from top left. The largest corner
    /// contributes to the moving radius even for a partially clipped source.
    pub source_corners: Option<[f32; 4]>,
    /// Minimum radius at the midpoint of the outline transition.
    pub corner_radius: f32,
    /// Final moving radius, usually zero for an interior pane.
    pub target_radius: f32,
}

impl Default for NavExpandOptions {
    fn default() -> Self {
        Self {
            initial_scale: 0.85,
            source_radius: 16.,
            source_corners: None,
            corner_radius: 28.,
            target_radius: 0.,
        }
    }
}

fn valid_rect(rect: Rect) -> bool {
    rect.is_finite() && rect.is_positive() && rect.size().is_finite()
}

/// Draw the moving surface, the captured source, a surface-color veil with
/// `source_cover` opacity, then the page with `page_alpha`. Clip them together
/// to `bounds` and composite the group once at `container_alpha`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NavExpandFrame {
    pub host: Rect,
    /// Endpoint-stabilized progress shared by every track.
    pub progress: f32,
    /// Visible moving silhouette, in window points.
    pub bounds: Rect,
    /// Source landing rectangle, after ancestor and host clipping.
    pub origin: Rect,
    /// Full source drawing, before clipping. Also in window points.
    pub source_bounds: Option<Rect>,
    pub has_source: bool,
    pub source_visible: bool,
    pub scale: f32,
    pub corner_radius: f32,
    pub moving_radius: f32,
    /// Source outline to moving outline, completed halfway through.
    pub source_fraction: f32,
    pub page_alpha: f32,
    pub container_alpha: f32,
    pub source_cover: f32,
    /// Source surface to destination surface, after the recording is covered.
    pub color_fraction: f32,
}

impl NavExpandOptions {
    /// Calculate a frame from raw driver progress. A missing, invalid or
    /// off-pane source uses the centered fallback. Invalid options or a host
    /// without drawable area yield no frame.
    pub fn resolve(
        self,
        host: Rect,
        source: Option<NavExpandSourceBounds>,
        progress: f32,
    ) -> Option<NavExpandFrame> {
        let radius_ok = |r: f32| r.is_finite() && r >= 0.;
        if !valid_rect(host)
            || !progress.is_finite()
            || !(self.initial_scale > 0. && self.initial_scale <= 1.)
            || !radius_ok(self.source_radius)
            || !radius_ok(self.corner_radius)
            || !radius_ok(self.target_radius)
            || self
                .source_corners
                .is_some_and(|radii| !radii.into_iter().all(radius_ok))
        {
            return None;
        }

        let source = source.and_then(|mut s| {
            if !valid_rect(s.full) || !valid_rect(s.visible) {
                return None;
            }
            s.visible = s.visible.intersect(s.full).intersect(host);
            valid_rect(s.visible).then_some(s)
        });
        let origin = source.map_or_else(
            || Rect::from_center_size(host.center(), host.size() * self.initial_scale),
            |s| s.visible,
        );
        let p = nav_expand_progress(progress);
        let bounds = expand_bounds(host, origin, p);
        if !valid_rect(origin) || !valid_rect(bounds) {
            return None;
        }
        // Preserve the page aspect ratio. Only the silhouette changes shape.
        let scale = (bounds.size() / host.size()).max_elem();
        if !scale.is_finite() || scale <= 0. {
            return None;
        }

        let (start, largest) = if source.is_some() {
            let largest = self.source_corners.map_or(self.source_radius, |corners| {
                corners.into_iter().fold(0_f32, f32::max)
            });
            (self.source_radius, largest)
        } else {
            (self.corner_radius, self.corner_radius)
        };
        let moving_radius = largest.max(self.corner_radius).max(self.target_radius);
        let source_fraction = nav_expand_fraction(p, 0., 0.5);
        let corner_radius = lerp(
            lerp(start..=moving_radius, source_fraction)..=self.target_radius,
            nav_expand_fraction(p, 0.5, 1.),
        );
        let has_source = source.is_some();
        let source_visible = source.is_some_and(|s| s.is_live_visible);
        Some(NavExpandFrame {
            host,
            progress: p,
            bounds,
            origin,
            source_bounds: source.map(|s| s.full),
            has_source,
            source_visible,
            scale,
            corner_radius,
            moving_radius,
            source_fraction,
            page_alpha: nav_expand_fraction(p, 0., 0.92),
            container_alpha: container_alpha(p, source_visible),
            source_cover: if has_source {
                nav_expand_fraction(p, 0., SOURCE_COVER_END)
            } else {
                1.
            },
            color_fraction: if has_source {
                nav_expand_fraction(p, SOURCE_COVER_END, 0.8)
            } else {
                1.
            },
        })
    }
}

fn expand_bounds(host: Rect, origin: Rect, progress: f32) -> Rect {
    if progress == 0. {
        return origin;
    }
    if progress == 1. {
        return host;
    }

    // Opposite insets converge together. The extra distance from an off-center
    // source is removed faster, without ever moving the nearer edge inward.
    fn insets(a: f32, b: f32, remaining: f32, progress: f32) -> (f32, f32) {
        let common = a.min(b);
        let asymmetry = remaining.powf(1. + 2. * nav_expand_fraction(progress, 0., 1.));
        let edge = |distance: f32| common * remaining + (distance - common) * asymmetry;
        (edge(a), edge(b))
    }
    let remaining = 1. - progress;
    // Width leads height early, leaving room for the moving corners.
    let horizontal = remaining * (1. - progress * remaining * remaining);
    let (left, right) = insets(
        origin.left() - host.left(),
        host.right() - origin.right(),
        horizontal,
        1. - horizontal,
    );
    let (top, bottom) = insets(
        origin.top() - host.top(),
        host.bottom() - origin.bottom(),
        remaining,
        progress,
    );
    Rect::from_min_max(host.min + vec2(left, top), host.max - vec2(right, bottom))
}

fn container_alpha(progress: f32, source_visible: bool) -> f32 {
    if progress <= 0. {
        // The source paints in place at the handoff frame.
        0.
    } else if source_visible {
        1.
    } else {
        nav_expand_fraction(progress, 0., 0.25)
    }
}

impl NavExpandFrame {
    /// Resolve a standard expansion. Pass the full source as `visible` on
    /// opening, or its ancestor-clipped bounds when returning to a list.
    pub fn resolve(
        host: Rect,
        source: Rect,
        visible: Rect,
        progress: f32,
        source_radius: f32,
        target_radius: f32,
    ) -> Option<Self> {
        NavExpandOptions {
            source_radius,
            target_radius,
            ..Default::default()
        }
        .resolve(
            host,
            Some(NavExpandSourceBounds::new(source, visible)),
            progress,
        )
    }

    /// Keep a cached target when the source scrolls away during a return.
    #[must_use]
    pub fn with_source_visible(mut self, live: bool) -> Self {
        self.source_visible = self.has_source && live;
        self.container_alpha = container_alpha(self.progress, self.source_visible);
        self
    }

    /// The source stays in its original layer at rest and during fallback.
    pub fn source_in_place(&self) -> bool {
        self.progress <= 0. || !self.source_visible
    }

    /// When true, the entry owns the moving outline. The settled page and
    /// any covered page use the host's ordinary clipping.
    pub fn clips_entry(&self, running: bool, gesture: bool, covered: bool) -> bool {
        !covered && (self.progress < 1. || (running && !gesture))
    }

    /// Size of the moving clip before applying the uniform entry scale.
    pub fn local_clip_size(&self) -> Vec2 {
        self.bounds.size() / self.scale
    }

    /// Transform the unscaled entry, keeping its top-left corner at the
    /// silhouette origin. Use [Self::page_transform] for its centered contents.
    pub fn entry_transform(&self) -> TSTransform {
        TSTransform::new(
            self.bounds.min.to_vec2() - self.host.min.to_vec2() * self.scale,
            self.scale,
        )
    }

    /// Map a page already laid out in `host` to the moving bounds. Center its
    /// width, preserve its aspect ratio, and keep its top edge pinned.
    pub fn page_transform(&self) -> TSTransform {
        TSTransform::new(
            self.bounds.center_top().to_vec2() - self.host.center_top().to_vec2() * self.scale,
            self.scale,
        )
    }

    /// Map the original window-space source drawing, including its clipped
    /// portion. Scale from the visible top-left by the width ratio only.
    pub fn source_transform(&self) -> Option<TSTransform> {
        self.source_bounds?;
        let scale = self.bounds.width() / self.origin.width();
        Some(TSTransform::new(
            self.bounds.min.to_vec2() - self.origin.min.to_vec2() * scale,
            scale,
        ))
    }
}
