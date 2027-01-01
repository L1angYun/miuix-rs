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
    // Normalized sample centers for the next pass, excluding a partial
    // trailing row or column even though the attachment includes them.
    pub bounds: [f32; 4],
}

pub(super) fn reduction_steps(full: [f32; 2], scale: f32) -> Vec<Step> {
    let longest = full[0].max(full[1]);
    let mut steps = Vec::with_capacity(3);
    let mut push = |scale: f32, offset| {
        // LayerRecorder.kt derives every level from the original padded
        // extent. Keep fractional padding until after division.
        let texels = full.map(|n| n / scale);
        let size = texels.map(|n| (n.ceil() as u32).max(1));
        let mut bounds = [0.; 4];
        for i in 0..2 {
            let side = size[i] as f32;
            let covered = texels[i].floor().clamp(1., side);
            bounds[i] = 0.5 / side;
            bounds[i + 2] = (covered - 0.5) / side;
        }
        steps.push(Step {
            scale,
            offset,
            size,
            bounds,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attachments_cover_the_padded_extent_but_samples_stop_at_complete_texels() {
        for (full, scale, allocated, covered) in [
            ([1220., 900.], 16., [77, 57], [76, 56]),
            ([1175., 420.], 16., [74, 27], [73, 26]),
            ([1220., 900.], 9.513_657, [129, 95], [128, 94]),
            ([100.25, 200.5], 1., [101, 201], [100, 200]),
            ([1200.25, 1200.25], 16., [76, 76], [75, 75]),
            ([1200., 1440.], 16., [75, 90], [75, 90]),
            ([0., 4.], 16., [1, 1], [1, 1]),
        ] {
            let steps = reduction_steps(full, scale);
            let last = steps.last().unwrap();
            assert_eq!(last.size, allocated);
            for i in 0..2 {
                let side = allocated[i] as f32;
                assert_eq!(last.bounds[i], 0.5 / side);
                assert_eq!(last.bounds[i + 2], (covered[i] as f32 - 0.5) / side);
                for step in &steps {
                    assert!(step.size[i] as f32 * step.scale >= full[i]);
                    assert!(step.bounds[i] <= step.bounds[i + 2]);
                }
            }
        }
    }
}
