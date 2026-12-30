// Copyright 2026, compose-miuix-ui contributors
// SPDX-License-Identifier: GPL-3.0-only
// Adapted from DeviceTilt.android.kt (Apache-2.0).

use super::DeviceTilt;

const DEFAULT_SMOOTHING: f32 = 0.15;
const TILT_EPSILON: f32 = 5e-4;

/// Low-pass filter for a host's rotation sensor. Pass one reading per sensor
/// event to [Self::update], requesting a repaint only when it returns `Some`.
/// Draw the edge with [super::EdgeLightSource::with_tilt] and [Self::value].
/// Sensor registration and conversion to radians remain with the host.
#[derive(Clone, Debug)]
pub struct DeviceTiltFilter {
    smoothing: f32,
    smoothed: Option<DeviceTilt>,
    published: DeviceTilt,
}

impl Default for DeviceTiltFilter {
    fn default() -> Self {
        Self::new(DEFAULT_SMOOTHING)
    }
}

impl DeviceTiltFilter {
    /// Per-sample weight in (0, 1]. A weight of one disables smoothing.
    /// Invalid weights use the default of 0.15.
    pub fn new(smoothing: f32) -> Self {
        Self {
            smoothing: if smoothing > 0. && smoothing <= 1. {
                smoothing
            } else {
                DEFAULT_SMOOTHING
            },
            smoothed: None,
            published: DeviceTilt::ZERO,
        }
    }

    /// Last published tilt, or zero before the first sensor sample.
    pub fn value(&self) -> DeviceTilt {
        self.published
    }

    /// Call when unregistering the sensor. Keep the displayed orientation
    /// until the first sample after resume, which bypasses smoothing.
    pub fn suspend(&mut self) {
        self.smoothed = None;
    }

    /// Publish the first valid sample, then changes exceeding 0.0005 on
    /// any axis. Smaller changes still contribute to the next sample.
    pub fn update(&mut self, sample: DeviceTilt) -> Option<DeviceTilt> {
        let DeviceTilt {
            pitch,
            roll,
            gravity_x,
            gravity_y,
        } = sample;
        if ![pitch, roll, gravity_x, gravity_y]
            .into_iter()
            .all(f32::is_finite)
        {
            return None;
        }
        if let Some(current) = &mut self.smoothed {
            let previous = self.published;
            let mut changed = false;
            for (axis, input, last) in [
                (&mut current.pitch, pitch, previous.pitch),
                (&mut current.roll, roll, previous.roll),
                (&mut current.gravity_x, gravity_x, previous.gravity_x),
                (&mut current.gravity_y, gravity_y, previous.gravity_y),
            ] {
                *axis += (input - *axis) * self.smoothing;
                changed |= (*axis - last).abs() > TILT_EPSILON;
            }
            if !changed {
                return None;
            }
            self.published = *current;
        } else {
            self.smoothed = Some(sample);
            self.published = sample;
        }
        Some(self.published)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_each_axis_once_per_sensor_event_and_reseeds_on_resume() {
        let mut filter = DeviceTiltFilter::default();
        let sample = DeviceTilt {
            pitch: 1.,
            roll: -1.,
            gravity_x: 0.5,
            gravity_y: -0.5,
        };
        assert_eq!(filter.value(), DeviceTilt::ZERO);
        assert_eq!(filter.update(sample), Some(sample));
        assert_eq!(filter.update(DeviceTilt::new(f32::NAN, 0.)), None);
        let smooth = DeviceTilt {
            pitch: 0.85,
            roll: -0.85,
            gravity_x: 0.425,
            gravity_y: -0.425,
        };
        assert_eq!(filter.update(DeviceTilt::ZERO), Some(smooth));
        filter.suspend();
        assert_eq!(filter.value(), smooth);
        assert_eq!(filter.update(DeviceTilt::ZERO), Some(DeviceTilt::ZERO));
    }

    #[test]
    fn small_gravity_changes_accumulate_against_the_published_sample() {
        let mut filter = DeviceTiltFilter::new(0.5);
        assert_eq!(filter.update(DeviceTilt::ZERO), Some(DeviceTilt::ZERO));
        let reading = DeviceTilt {
            gravity_y: 0.001,
            ..DeviceTilt::ZERO
        };
        assert_eq!(filter.update(reading), None);
        assert_eq!(filter.value(), DeviceTilt::ZERO);
        let published = filter.update(reading).unwrap();
        assert!((published.gravity_y - 0.00075).abs() < 1e-8);
        assert_eq!(filter.value(), published);
        assert_eq!(filter.update(reading), None);
    }
}
