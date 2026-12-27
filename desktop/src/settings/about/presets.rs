// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from BgEffectConfig.kt (Apache-2.0).

type Colors = [[f32; 4]; 4];

pub(super) struct Preset {
    pub points: [[f32; 3]; 4],
    pub colors: Colors,
    pub cycle: Option<[Colors; 2]>,
    pub period: f32,
    pub light: f32,
    pub saturation: f32,
    pub offset: f32,
}

pub(super) fn get(os3: bool, wide: bool, dark: bool) -> &'static Preset {
    match (os3, wide, dark) {
        (false, false, false) => &OS2_PHONE_LIGHT,
        (false, false, true) => &OS2_PHONE_DARK,
        (false, true, false) => &OS2_PAD_LIGHT,
        (false, true, true) => &OS2_PAD_DARK,
        (true, false, false) => &OS3_PHONE_LIGHT,
        (true, false, true) => &OS3_PHONE_DARK,
        (true, true, false) => &OS3_PAD_LIGHT,
        (true, true, true) => &OS3_PAD_DARK,
    }
}

const OS2_PHONE_LIGHT: Preset = Preset {
    points: [
        [0.67, 0.42, 1.0],
        [0.69, 0.75, 1.0],
        [0.14, 0.71, 0.95],
        [0.14, 0.27, 0.8],
    ],
    colors: [
        [0.57, 0.76, 0.98, 1.0],
        [0.98, 0.85, 0.68, 1.0],
        [0.98, 0.75, 0.93, 1.0],
        [0.73, 0.70, 0.98, 1.0],
    ],
    cycle: None,
    period: 100.,
    light: 0.1,
    saturation: 0.2,
    offset: 0.1,
};

const OS2_PHONE_DARK: Preset = Preset {
    points: [
        [0.63, 0.50, 0.88],
        [0.69, 0.75, 0.80],
        [0.17, 0.66, 0.81],
        [0.14, 0.24, 0.72],
    ],
    colors: [
        [0.0, 0.31, 0.58, 1.0],
        [0.53, 0.29, 0.15, 1.0],
        [0.46, 0.06, 0.27, 1.0],
        [0.16, 0.12, 0.45, 1.0],
    ],
    cycle: None,
    period: 100.,
    light: -0.1,
    saturation: 0.2,
    offset: 0.1,
};

const OS2_PAD_LIGHT: Preset = Preset {
    points: [
        [0.67, 0.37, 0.88],
        [0.54, 0.66, 1.0],
        [0.37, 0.71, 0.68],
        [0.28, 0.26, 0.62],
    ],
    colors: [
        [0.57, 0.76, 0.98, 1.0],
        [0.98, 0.85, 0.68, 1.0],
        [0.98, 0.75, 0.93, 0.95],
        [0.73, 0.70, 0.98, 0.90],
    ],
    cycle: None,
    period: 100.,
    light: 0.1,
    saturation: 0.,
    offset: 0.1,
};

const OS2_PAD_DARK: Preset = Preset {
    points: [
        [0.55, 0.42, 1.0],
        [0.56, 0.75, 1.0],
        [0.40, 0.59, 0.71],
        [0.43, 0.09, 0.75],
    ],
    colors: [
        [0.0, 0.31, 0.58, 1.0],
        [0.53, 0.29, 0.15, 1.0],
        [0.46, 0.06, 0.27, 1.0],
        [0.16, 0.12, 0.45, 1.0],
    ],
    cycle: None,
    period: 100.,
    light: -0.1,
    saturation: 0.2,
    offset: 0.1,
};

const OS3_PHONE_LIGHT: Preset = Preset {
    points: [
        [0.8, 0.2, 1.0],
        [0.8, 0.9, 1.0],
        [0.2, 0.9, 1.0],
        [0.2, 0.2, 1.0],
    ],
    colors: [
        [0.58, 0.74, 1.0, 1.0],
        [1.0, 0.9, 0.93, 1.0],
        [0.74, 0.76, 1.0, 1.0],
        [0.97, 0.77, 0.84, 1.0],
    ],
    cycle: Some([
        [
            [1.0, 0.9, 0.94, 1.0],
            [1.0, 0.84, 0.89, 1.0],
            [0.97, 0.73, 0.82, 1.0],
            [0.64, 0.65, 0.98, 1.0],
        ],
        [
            [0.98, 0.86, 0.9, 1.0],
            [0.6, 0.73, 0.98, 1.0],
            [0.92, 0.93, 1.0, 1.0],
            [0.56, 0.69, 1.0, 1.0],
        ],
    ]),
    period: 5.0,
    light: 0.1,
    saturation: 0.2,
    offset: 0.2,
};

const OS3_PHONE_DARK: Preset = Preset {
    points: [
        [0.8, 0.2, 1.0],
        [0.8, 0.9, 1.0],
        [0.2, 0.9, 1.0],
        [0.2, 0.2, 1.0],
    ],
    colors: [
        [0.07, 0.15, 0.79, 0.5],
        [0.62, 0.21, 0.67, 0.5],
        [0.06, 0.25, 0.84, 0.5],
        [0.0, 0.2, 0.78, 0.5],
    ],
    cycle: Some([
        [
            [0.2, 0.06, 0.88, 0.4],
            [0.3, 0.14, 0.55, 0.5],
            [0.0, 0.64, 0.96, 0.5],
            [0.11, 0.16, 0.83, 0.4],
        ],
        [
            [0.58, 0.3, 0.74, 0.4],
            [0.27, 0.18, 0.6, 0.5],
            [0.66, 0.26, 0.62, 0.5],
            [0.12, 0.16, 0.7, 0.6],
        ],
    ]),
    period: 8.0,
    light: 0.0,
    saturation: 0.17,
    offset: 0.4,
};

const OS3_PAD_LIGHT: Preset = Preset {
    points: [
        [0.8, 0.2, 1.0],
        [0.8, 0.9, 1.0],
        [0.2, 0.9, 1.0],
        [0.2, 0.2, 1.0],
    ],
    colors: [
        [0.66, 0.75, 1.0, 1.0],
        [1.0, 0.86, 0.91, 1.0],
        [0.74, 0.76, 1.0, 1.0],
        [0.97, 0.77, 0.84, 1.0],
    ],
    cycle: Some([
        [
            [0.99, 0.77, 0.86, 1.0],
            [0.74, 0.76, 1.0, 1.0],
            [0.72, 0.74, 1.0, 1.0],
            [0.98, 0.76, 0.8, 1.0],
        ],
        [
            [0.97, 0.79, 0.85, 1.0],
            [0.65, 0.68, 0.98, 1.0],
            [0.66, 0.77, 1.0, 1.0],
            [0.72, 0.73, 0.98, 1.0],
        ],
    ]),
    period: 7.0,
    light: 0.1,
    saturation: 0.2,
    offset: 0.2,
};

const OS3_PAD_DARK: Preset = Preset {
    points: [
        [0.8, 0.2, 1.0],
        [0.8, 0.9, 1.0],
        [0.2, 0.9, 1.0],
        [0.2, 0.2, 1.0],
    ],
    colors: [
        [0.07, 0.15, 0.79, 0.5],
        [0.11, 0.16, 0.83, 0.5],
        [0.06, 0.25, 0.84, 0.5],
        [0.66, 0.26, 0.62, 0.5],
    ],
    cycle: Some([
        [
            [0.66, 0.26, 0.62, 0.4],
            [0.06, 0.25, 0.84, 0.5],
            [0.0, 0.64, 0.96, 0.5],
            [0.14, 0.18, 0.55, 0.5],
        ],
        [
            [0.58, 0.3, 0.74, 0.5],
            [0.11, 0.16, 0.83, 0.5],
            [0.66, 0.26, 0.62, 0.5],
            [0.27, 0.18, 0.6, 0.6],
        ],
    ]),
    period: 7.0,
    light: 0.0,
    saturation: 0.0,
    offset: 0.2,
};
