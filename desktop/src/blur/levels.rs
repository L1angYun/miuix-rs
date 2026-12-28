// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from Apache-2.0 BlurEffect.kt, BackdropEffects.kt and DrawBackdropModifier.kt.

pub(super) const BOX_VARIANCE: [f32; 5] = [0., 3.0265, 7.5625, 9., 202.696];
pub(super) const MAX_SIDE: f32 = 4096.;

pub(super) fn adjusted_variance(sigma: f32, scale: f32) -> f32 {
    let pos = scale.clamp(1., 16.).log2();
    let i = (pos as usize).min(3);
    let implied = egui::lerp(BOX_VARIANCE[i]..=BOX_VARIANCE[i + 1], pos - i as f32);
    ((sigma * sigma - implied) / (scale * scale)).max(0.1)
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Step {
    pub scale: f32,
    pub offset: f32,
    pub size: [u32; 2],
}

pub(super) fn reduction_steps(size: [u32; 2], scale: f32) -> Vec<Step> {
    let longest = size[0].max(size[1]) as f32;
    let mut steps = Vec::with_capacity(3);
    let mut push = |scale, offset| {
        steps.push(Step {
            scale,
            offset,
            // LayerRecorder.kt rounds each level from the original
            // extent. Recursive rounding would shift odd edges.
            size: size.map(|n| ((n as f32 / scale).round() as u32).max(1)),
        });
    };
    if scale <= 2.001 || longest > 2. * MAX_SIDE {
        push(scale, 0.);
    } else {
        // First record at half size. Use one 4x4 box whenever it
        // fits, then a 2x tent and the same tent for a fractional step.
        push(2., 0.);
        let mut covered = 2.;
        for (factor, offset) in [(4., 1.), (2., 0.25)] {
            if covered * factor <= scale + 0.001 {
                covered *= factor;
                if (covered - scale).abs() <= 0.001 {
                    covered = scale;
                }
                push(covered, offset);
            }
        }
        if scale - covered > 0.001 {
            push(scale, 0.25);
        }
    }
    steps
}
