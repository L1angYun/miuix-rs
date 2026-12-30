// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Rust implementation of the desktop Compose UI LSQ2 velocity model.

pub(crate) const HISTORY_SIZE: usize = 20;

fn dot(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

fn unit(v: &mut [f32]) {
    let inv = 1. / dot(v, v).sqrt().max(1e-6);
    for x in v {
        *x *= inv;
    }
}

fn remove_component(v: &mut [f32], basis: &[f32]) {
    let scale = dot(v, basis);
    for (x, q) in v.iter_mut().zip(basis) {
        *x -= scale * q;
    }
}

// Solve y = a + b*t + c*t² for b using the same f32 Gram-Schmidt
// order as Compose's polyFitLeastSquares. Two samples fit a line.
pub(crate) fn tangent(t: &[f32], y: &[f32]) -> f32 {
    let n = t.len();
    // Samples are newest first. A repeated event contributes weight, but
    // the degree of a fit is limited by the number of distinct timestamps.
    if n < 2 || t[0] == t[n - 1] {
        return 0.;
    }
    if n > 2 {
        let split = t.iter().take_while(|&&x| x == t[0]).count();
        if t[split] == t[n - 1] {
            // Exactly two timestamps. The linear least-squares fit goes
            // through their mean positions, even for conflicting samples.
            let mean = |values: &[f32]| {
                values.iter().copied().map(f64::from).sum::<f64>() / values.len() as f64
            };
            let (newer, older) = y.split_at(split);
            return ((mean(newer) - mean(older)) / f64::from(t[0] - t[split])) as f32;
        }
    }
    let q0 = &mut [1.; HISTORY_SIZE][..n];
    unit(q0);
    let q1 = &mut [0.; HISTORY_SIZE][..n];
    q1.copy_from_slice(t);
    remove_component(q1, q0);
    unit(q1);
    let mut rhs = dot(q1, y);
    if n >= 3 {
        let t2 = &mut [0.; HISTORY_SIZE][..n];
        for (s, x) in t2.iter_mut().zip(t) {
            *s = x * x;
        }
        let q2 = &mut [0.; HISTORY_SIZE][..n];
        q2.copy_from_slice(t2);
        remove_component(q2, q0);
        remove_component(q2, q1);
        unit(q2);
        let c = dot(q2, y) / dot(q2, t2);
        rhs -= dot(q1, t2) * c;
    }
    rhs / dot(q1, t)
}
