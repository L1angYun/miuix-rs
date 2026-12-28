// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from ScrollBar.kt and Compose Foundation's LazyListLayoutInfo.kt
// and LazyListState.kt, originally licensed under Apache-2.0.

use std::cell::OnceCell;

use super::ScrollBarAdapter;

/// Compose-style lazy list indicator for an egui list with measured items.
///
/// Pass the logical list offset, the full viewport and the main-axis size of
/// each item, all in points. Include padding *within* each item in its size.
/// Supply list padding and spacing separately. A collapsing header's motion
/// is independent of the list offset.
///
/// Like `LazyListState.scrollIndicatorState`, this estimates the total range
/// from currently visible items. Use [super::ScrollOffsetAdapter] instead
/// when the thumb should reflect the exact combined size of all rows.
#[derive(Debug)]
pub struct LazyListScrollAdapter<'a> {
    offset: &'a mut f32,
    viewport: f32,
    sizes: &'a [f32],
    before: f32,
    after: f32,
    spacing: f32,
    scale: f32,
    reverse: bool,
    estimate: OnceCell<Estimate>,
}

// Keep the estimate in physical pixels until the egui adapter boundary.
#[derive(Debug, Default)]
struct Estimate {
    content: f64,
    logical: f64,
    actual_max: f64,
    jump_stride: f64,
}

impl<'a> LazyListScrollAdapter<'a> {
    pub fn new(offset: &'a mut f32, viewport_size: f32, item_sizes: &'a [f32]) -> Self {
        Self {
            offset,
            viewport: viewport_size,
            sizes: item_sizes,
            before: 0.,
            after: 0.,
            spacing: 0.,
            scale: 1.,
            reverse: false,
            estimate: OnceCell::new(),
        }
    }

    /// Insets at the logical start and end of the list, independent of track padding.
    pub fn content_padding(mut self, before: f32, after: f32) -> Self {
        self.before = before.max(0.);
        self.after = after.max(0.);
        self.estimate.take();
        self
    }

    /// Separation between consecutive items. There is no gap after the last item.
    pub fn item_spacing(mut self, spacing: f32) -> Self {
        self.spacing = spacing;
        self.estimate.take();
        self
    }

    /// Set to `ui.pixels_per_point()` for Compose's integer-pixel averaging.
    pub fn pixels_per_point(mut self, scale: f32) -> Self {
        if scale.is_finite() && scale > 0. {
            self.scale = scale;
            self.estimate.take();
        }
        self
    }

    /// Mirror the indicator and translate visual scroll requests to logical offsets.
    pub fn reverse_layout(mut self, reverse: bool) -> Self {
        self.reverse = reverse;
        self
    }

    fn px(&self, points: f32) -> f64 {
        f64::from((points * self.scale).round())
    }

    fn points(&self, pixels: f64) -> f32 {
        (pixels / f64::from(self.scale)) as f32
    }

    fn stride(&self, index: usize) -> f64 {
        let size = self.px(self.sizes[index]);
        if index + 1 == self.sizes.len() {
            size
        } else {
            (size + self.px(self.spacing)).max(0.)
        }
    }

    fn estimate(&self) -> &Estimate {
        self.estimate.get_or_init(|| {
            let before = self.px(self.before);
            let after = self.px(self.after);
            let gap = self.px(self.spacing);
            let viewport = self.px(self.viewport);
            let count = self.sizes.len();
            let mut actual = before + after;
            for (i, &size) in self.sizes.iter().enumerate() {
                if !size.is_finite() || size < 0. {
                    return Estimate::default();
                }
                actual += self.stride(i);
            }
            if !actual.is_finite() || !gap.is_finite() || !viewport.is_finite() || viewport <= 0. {
                return Estimate::default();
            }
            let actual_max = (actual - viewport).max(0.);
            let offset = self.px(*self.offset).max(0.).min(actual_max);
            let mut visible_sum = 0.;
            let mut visible_count = 0;
            let mut start = 0.;
            let mut first = 0;
            let mut first_start = 0.;
            for i in 0..count {
                // visibleItemsInfo includes rows under the leading padding.
                // firstVisibleItemIndex skips those rows for the offset calculation.
                if start <= offset {
                    first = i;
                    first_start = start;
                } else if start >= offset + viewport - before {
                    break;
                }
                start += self.stride(i);
                if start > offset - before + gap.min(0.) || i + 1 == count {
                    visible_sum += self.px(self.sizes[i]);
                    visible_count += 1;
                }
            }
            let mean = visible_sum / f64::from(visible_count.max(1));
            let item_size = mean.floor();
            let padding = before + after;
            Estimate {
                content: item_size * count as f64 + gap * count.saturating_sub(1) as f64 + padding,
                logical: (item_size + gap) * first as f64 + offset - first_start,
                actual_max,
                jump_stride: mean + gap,
            }
        })
    }
}

impl ScrollBarAdapter for LazyListScrollAdapter<'_> {
    fn is_content_size_estimated(&self) -> bool {
        true
    }

    fn scroll_offset(&self) -> f32 {
        let max = self.max_scroll_offset();
        let logical = self.points(self.estimate().logical).clamp(0., max);
        if self.reverse { max - logical } else { logical }
    }

    fn content_size(&self) -> f32 {
        self.points(self.estimate().content).max(0.)
    }

    fn viewport_size(&self) -> f32 {
        self.points(self.px(self.viewport)).max(0.)
    }

    fn scroll_to(&mut self, offset: f32) {
        let max = self.max_scroll_offset();
        if !offset.is_finite() || max <= 0. {
            return;
        }
        let target = offset.clamp(0., max);
        let delta = target - self.scroll_offset();
        let estimate = self.estimate();
        // ScrollBar.kt's scrollLazyListTo uses scrollBy for nearby targets.
        // Larger jumps seek an item using the unrounded visible average.
        let next = if delta.abs() <= self.viewport_size() {
            *self.offset + if self.reverse { -delta } else { delta }
        } else if !self.sizes.is_empty() && estimate.jump_stride > 0. {
            let logical = if self.reverse { max - target } else { target };
            let pixels = f64::from(logical) * f64::from(self.scale);
            let index = ((pixels / estimate.jump_stride) as usize).min(self.sizes.len() - 1);
            let remainder = (pixels - index as f64 * estimate.jump_stride).trunc();
            let start = (0..index).map(|i| self.stride(i)).sum::<f64>();
            self.points(start + remainder)
        } else {
            return;
        };
        *self.offset = next.clamp(0., self.points(estimate.actual_max));
        self.estimate.take();
    }
}
