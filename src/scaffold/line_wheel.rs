// SPDX-License-Identifier: GPL-3.0-only
//! Windows line-wheel motion for a list that shares scroll with its app bar.
//! Compose Desktop uses 1/20 of the viewport per line, with an initial 6 dp
//! and a linear remainder at 1 dp/ms for at most 100 ms. Precise touchpad
//! input keeps its native distance and egui's normal nested dispatch.

use egui::{Event, MouseWheelUnit, Ui};

/// Windows wheel state for a custom list and its optional collapsing title.
/// Keep one instance per viewport. Call [Self::before] before laying out
/// children and [Self::after] once the list reports actual wheel consumption.
/// Plain lists can opt in with [super::OverscrollArea::line_wheel] instead.
#[derive(Clone, Copy, Default, Debug)]
pub struct LineWheel {
    motion: Option<Travel>,
    deferred: Option<Padding>,
    packet: Option<(f32, LineTail)>,
    last_pass: Option<u64>,
    last_event: Option<u64>,
    laid_out: Option<(u64, f32)>,
}

// InputState smooths a single vertical stream for the whole egui viewport.
// Keep that residual with the input, even when the next line changes owners.
// Motion and title padding still belong to each individual list.
#[derive(Clone, Copy, Debug)]
struct LineTail {
    pass: u64,
    remaining: f32,
    factor: f32,
}

impl LineTail {
    fn key(ctx: &egui::Context) -> egui::Id {
        egui::Id::new(("miuix.line-wheel", ctx.viewport_id()))
    }
}

// A repeated egui layout is still the same frame. Keep the measured
// padding separate from the offset already applied to the title.
#[derive(Clone, Copy, Debug)]
struct Padding {
    frame: u64,
    visible: f32,
    logical: f32,
}

impl Padding {
    fn measured(self, density: f32) -> f32 {
        // The scaffold measures its title at an integer pixel height.
        // Only the previous layout is rounded. Keep the logical wheel
        // offset at full precision across all ticks.
        let px = self.visible * density;
        let floor = px.floor();
        // Point-space state can land a few millionths of a pixel above a
        // half-pixel tie that Compose evaluates just below. Keep genuine
        // half pixels (the 10.5 px impulse) rounding up, but do not let
        // accumulated f32 noise flip the tie upward.
        if px - floor > 0.5 && px - floor - 0.5 < 1e-3 {
            floor / density
        } else {
            px.round() / density
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Travel {
    start: f64,
    total: f32,
    applied: f32,
    duration: f64,
}

fn viewport_points(extent: f32, density: f32) -> f32 {
    (extent * density).round() / density
}

// TopAppBar.kt consumes the complete upward step while title travel
// remains. Preserve the absolute target on return, including the body's
// unconsumed downward remainder. This applies to every wheel unit.
fn title_step(previous: f32, proposed: f32, travel: f32) -> f32 {
    let next = proposed.max(0.);
    if previous < travel {
        next.min(travel)
    } else {
        next
    }
}

// Return the convertible line count and the delta entering egui's smoother.
// Precise point packets below eight points bypass that smoother entirely.
fn wheel_input(input: &egui::InputState) -> (f32, f32) {
    let mut amount = 0.;
    let mut smooth = input.raw_scroll_delta.y;
    let mut only_lines = true;
    for event in &input.events {
        if let Event::MouseWheel {
            unit,
            delta,
            modifiers,
        } = event
        {
            // egui dispatches one combined delta. Never replace a point,
            // modified or diagonal packet with just its line component.
            if !modifiers.is_none() || !delta.is_finite() {
                return (0., 0.);
            }
            if *unit == MouseWheelUnit::Line && delta.x == 0. {
                amount -= delta.y;
            } else {
                only_lines = false;
                if *unit == MouseWheelUnit::Point && delta.length() < 8. {
                    smooth -= delta.y;
                }
            }
        }
    }
    (if only_lines { amount } else { 0. }, smooth)
}

impl LineWheel {
    fn start(&mut self, now: f64, delta: f32, animate: bool) -> f32 {
        let remaining = self.motion.map_or(0., |m| m.total - m.applied);
        let distance = if remaining.signum() == delta.signum() {
            delta + remaining
        } else {
            delta
        };
        let impulse = distance.clamp(-6., 6.);
        let rest = distance - impulse;
        let duration = f64::from(rest.abs().round().min(100.)) / 1000.;
        self.motion = (animate && duration > 0.).then_some(Travel {
            start: now,
            total: rest,
            applied: 0.,
            duration,
        });
        if self.motion.is_some() {
            impulse
        } else {
            distance
        }
    }

    fn tick(&mut self, now: f64) -> f32 {
        let Some(m) = &mut self.motion else { return 0. };
        let t = ((now - m.start) / m.duration).clamp(0., 1.) as f32;
        let value = m.total * t;
        let delta = value - m.applied;
        m.applied = value;
        if t >= 1. {
            self.motion = None;
        }
        delta
    }

    fn advance(&mut self, frame: u64, offset: f32, travel: f32, delta: f32, defer: bool) -> f32 {
        let logical = title_step(offset, offset + delta, travel);
        // A change to glass padding shows up at the next measurement.
        // Classic padding normally tracks the bar immediately, except
        // when the list reached its start and onPostScroll expanded the
        // bar with the remainder *after* the list had been measured.
        let padding = offset.min(travel);
        self.deferred =
            ((defer || offset > travel) && logical.min(travel) != padding).then_some(Padding {
                frame,
                visible: padding,
                logical,
            });
        self.deferred.map_or(logical, |p| p.visible)
    }

    /// Cancel pending travel on a programmatic jump.
    pub fn stop_for_jump(&mut self) {
        // Keep suppressing egui's residual from a line we already consumed.
        self.motion = None;
        self.deferred = None;
    }

    /// Whether this pass still paints the preceding title padding.
    pub fn padding_pending(&self) -> bool {
        self.deferred.is_some()
    }

    /// The logical offset when the title measurement is one frame behind.
    pub fn pending_offset(&self) -> Option<f32> {
        self.deferred.map(|padding| padding.logical)
    }

    fn prepare(&mut self, ui: &Ui) {
        let pass = ui.ctx().cumulative_pass_nr();
        if self.last_pass.is_some_and(|p| pass.wrapping_sub(p) > 1) {
            // A detached list cannot account for intervening input.
            *self = Self::default();
        }
        self.last_pass = Some(pass);
        self.packet = None;
        let key = LineTail::key(ui.ctx());
        let prior = ui.data(|d| d.get_temp::<LineTail>(key));
        let processed = prior.filter(|p| p.pass == pass);
        // Deduct the tail before the first enclosing list classifies a
        // fresh batch. A child or sibling sees the same corrected delta.
        let old = prior
            .filter(|p| pass.wrapping_sub(p.pass) == 1)
            .map_or(0., |p| p.remaining);
        let balance = ui.input_mut(|i| {
            let (amount, raw) = wheel_input(i);
            // Match egui 0.32 InputState::begin_pass. Only remove the
            // outstanding share of a previously claimed line. A fresh
            // touchpad event can arrive while that share is still decaying.
            let factor = if let Some(current) = processed {
                current.factor
            } else if (old + raw).abs() < 1. {
                1.
            } else {
                egui::emath::exponential_smooth_factor(0.9, 0.1, i.stable_dt.min(0.1))
            };
            let due = old * factor;
            let balance = LineTail {
                pass,
                remaining: processed.map_or(old - due, |p| p.remaining),
                factor,
            };
            // A preceding ScrollArea or a modal scrim can clear the
            // smoothed axis while raw events remain. Do not recreate an
            // opposite step. A genuine zero from an equal reversal still
            // needs the old tail removed, including immediate point input.
            let original = (old + raw) * factor + (i.raw_scroll_delta.y - raw);
            let delta = &mut i.smooth_scroll_delta.y;
            if due != 0. && (*delta != 0. || original == 0.) {
                // A bounded child may have spent part of the smoothed
                // step. Two same-direction inputs cannot reverse it.
                let same_direction = due * (original - due) > 0. && due * *delta > 0.;
                *delta -= due;
                if delta.abs() < 0.0001 || (same_direction && due * *delta < 0.) {
                    *delta = 0.;
                }
            }
            // If a previous native scroll is mixed in, keep the whole
            // batch native. A child still gets first refusal in either case.
            if amount != 0. && (*delta - raw * factor).abs() < 0.0001 {
                let mut claimed = balance;
                claimed.remaining += raw - *delta;
                self.packet = Some((amount, claimed));
            } else if i.raw_scroll_delta != egui::Vec2::ZERO || i.pointer.any_pressed() {
                self.stop_for_jump();
            }
            balance
        });
        if old != 0. {
            ui.data_mut(|d| d.insert_temp(key, balance));
        }
    }

    /// Return the offset to lay out now. Use zero title travel and
    /// `glass = false` for an ordinary list.
    pub fn before(&mut self, ui: &Ui, offset: f32, travel: f32, glass: bool) -> f32 {
        if cfg!(target_os = "windows") {
            self.prepare(ui);
        }
        let frame = ui.ctx().cumulative_frame_nr();
        // The offset this pass actually lays out can differ from the
        // caller's post-advance offset by one ulp. An impulse starts from
        // the laid-out value so the animation matches Compose's pixels.
        self.laid_out = Some((frame, offset));
        if let Some(p) = self.deferred
            && p.frame == frame
        {
            return p.measured(ui.pixels_per_point());
        }
        self.deferred = None;
        if self.motion.is_none() {
            return offset;
        }
        let delta = self.tick(ui.input(|i| i.time));
        let visible = self.advance(frame, offset, travel, delta, glass);
        // The final tick is already included in this pass. Only a glass
        // padding handoff or further motion still needs a following frame.
        if self.motion.is_some() || self.deferred.is_some() {
            ui.ctx().request_repaint();
        }
        self.deferred
            .map_or(visible, |p| p.measured(ui.pixels_per_point()))
    }

    /// Return the logical offset after layout. Pass the measured viewport
    /// height as `extent` in points and set `consumed` only when this list
    /// spent vertical wheel input left over by its children.
    pub fn after(
        &mut self,
        ui: &Ui,
        consumed: bool,
        previous: f32,
        current: f32,
        travel: f32,
        extent: f32,
    ) -> f32 {
        let deferred = self.deferred.map(|p| p.logical);
        let offset = deferred.unwrap_or(current);
        if !consumed {
            return offset;
        }
        let frame = ui.ctx().cumulative_frame_nr();
        if self.last_event == Some(frame) {
            self.laid_out = None;
            return offset;
        }
        let Some((amount, claimed)) = self.packet.take() else {
            return title_step(previous, offset, travel);
        };
        // A partial step at the end of a list must not make its parent
        // restart the entire raw line. An already blocked list, on the
        // other hand, leaves the input untouched for its parent.
        ui.input_mut(|i| i.smooth_scroll_delta.y = 0.);
        let key = LineTail::key(ui.ctx());
        ui.data_mut(|d| d.insert_temp(key, claimed));
        self.last_event = Some(frame);
        let animated = ui.style().animation_time > 0.;
        // Compose computes a line from the integral viewport in pixels.
        // An egui logical rectangle may span a fraction of a pixel after
        // layout rounding; it can even change a half-pixel tie on return.
        let extent = viewport_points(extent, ui.pixels_per_point());
        let delta = self.start(ui.input(|i| i.time), amount * extent / 20., animated);
        let origin = deferred.unwrap_or_else(|| {
            self.laid_out
                .filter(|(f, _)| *f == frame)
                .map_or(previous, |(_, offset)| offset)
        });
        let offset = if animated {
            let visible = self.advance(frame, origin, travel, delta, true);
            if visible != origin {
                // ScrollArea reports consumption only after laying out the
                // rows. A list impulse moves them in this frame, unlike a
                // title-only change. Wait for confirmed consumption so a
                // nested control can still claim the event first.
                ui.ctx()
                    .request_discard("Apply the consumed list wheel impulse");
            } else if let Some(p) = &mut self.deferred {
                p.visible = previous;
            }
            self.deferred.map_or(visible, |p| p.logical)
        } else {
            self.deferred = None;
            title_step(origin, origin + delta, travel)
        };
        ui.ctx().request_repaint();
        offset
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delayed_title_padding_rounds_half_pixels_without_drifting() {
        let mut motion = LineWheel::default();
        motion.advance(5, 6., 42., 21.3, true);
        let padding = motion.deferred.unwrap();
        assert_eq!(padding.measured(1.75), 11. / 1.75);
        assert_eq!(padding.measured(1.25), 8. / 1.25);
        assert_eq!(padding.logical, 27.3);
    }

    #[test]
    fn half_pixel_tie_tolerance_ignores_point_rounding_noise() {
        // 36.285717 pt at 1.75x is 63.500004 px: one f32 ulp above the tie
        // Compose measures just below 63.5. It must still round to 63 px.
        let noisy = Padding {
            frame: 1,
            visible: 36.285717,
            logical: 36.285717,
        };
        assert_eq!(noisy.measured(1.75), 63. / 1.75);
    }

    #[test]
    fn terminal_tick_only_requests_a_frame_if_padding_is_still_deferred() {
        use egui::{Context, Id, RawInput, UiBuilder};

        for glass in [false, true] {
            let ctx = Context::default();
            for _ in 0..3 {
                let _ = ctx.run(Default::default(), |_| {});
            }
            let mut wheel = LineWheel::default();
            let first = wheel.start(0., 20., true);
            let input = RawInput {
                time: Some(1.),
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                let ui = Ui::new(ctx.clone(), Id::new("tick"), UiBuilder::new());
                assert!(!ctx.has_requested_repaint());
                let visible = wheel.before(&ui, first, 40., glass);
                assert_eq!(visible, if glass { first } else { 20. });
                assert!(wheel.motion.is_none());
                assert_eq!(wheel.padding_pending(), glass);
                assert_eq!(ctx.has_requested_repaint(), glass);
            });
        }
    }

    #[test]
    fn nested_title_steps_match_recorded_compose_offsets() {
        for (height, scale, lines, y) in [
            (1563., 1.75, 3., [0, 11, 48, 111, 149, 186, 223, 223]),
            (1563., 1.75, 1., [0, 11, 39, 68, 74, 74, 74, 74]),
            (800., 1., 3., [0, 6, 25, 61, 80, 99, 118, 118]),
        ] {
            let mut wheel = LineWheel::default();
            let travel = (42_f32 * scale).round() / scale;
            let mut last = 0.;
            for (frame, want) in y.into_iter().enumerate() {
                let delta = if frame == 0 {
                    wheel.start(0., height * lines / (20. * scale), true)
                } else {
                    wheel.tick(frame as f64 / 60.)
                };
                let visible = wheel.advance(frame as u64, last, travel, delta, true);
                assert_eq!(
                    (visible * scale).round() as i32,
                    want,
                    "height {height} lines {lines} frame {frame}"
                );
                last = wheel.deferred.map_or(visible, |p| p.logical);
            }
        }
    }

    // b461048, 720 x 1563 at 1.75x, three lines at frames 4 and 65.
    // Compare the measured Basic Component displacement, app bar state
    // and LazyListState independently. The latter excludes title padding.
    fn check_trace(glass: bool, reverse: bool, body: [i32; 8]) {
        let scale = 1.75_f32;
        let travel = 74. / scale;
        let extent = viewport_points(893.15625, scale);
        assert_eq!(extent, 1563. / scale);
        let (first, lines, mut offset, title, list) = if reverse {
            (
                65,
                -3.,
                travel + 149.30002 / scale,
                [74., 74., 74., 74., 63.499992, 26.174995, 0., 0.],
                [139, 101, 64, 27, 0, 0, 0, 0],
            )
        } else {
            (
                4,
                3.,
                0.,
                [10.5, 47.825, 74., 74., 74., 74., 74., 74.],
                [0, 0, 0, 37, 75, 112, 149, 149],
            )
        };
        let mut wheel = LineWheel::default();
        for (step, want) in body.into_iter().enumerate() {
            let frame = first + step as u64;
            let now = frame as f64 / 60.;
            let delta = if step == 0 {
                wheel.start(now, lines * extent / 20., true)
            } else {
                wheel.tick(now)
            };
            let visible = wheel.advance(frame, offset, travel, delta, glass || step == 0);
            offset = wheel.deferred.map_or(visible, |p| p.logical);
            assert_eq!(
                (visible * scale).round() as i32,
                want,
                "body, frame {frame}"
            );
            assert!(
                (offset.min(travel) * scale - title[step]).abs() < 0.0001,
                "title, frame {frame}: {offset}"
            );
            assert_eq!(
                ((offset - travel).max(0.) * scale).round() as i32,
                list[step],
                "list, frame {frame}"
            );
            assert_eq!(wheel.motion.is_some(), step < 6, "timer, frame {frame}");
        }
    }

    #[test]
    fn glass_expands_after_reverse_scroll_reaches_the_list_start() {
        check_trace(true, true, [213, 175, 138, 101, 74, 63, 26, 0]);
    }

    #[test]
    fn classic_collapse_measures_padding_on_the_same_tick_after_the_impulse() {
        check_trace(false, false, [0, 48, 74, 111, 149, 186, 223, 223]);
    }

    #[test]
    fn classic_expansion_defers_only_the_handoff_from_list_to_title() {
        check_trace(false, true, [213, 175, 138, 101, 74, 26, 0, 0]);
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn impulse_reflows_rows_immediately_but_remeasurement_does_not_advance_padding() {
        use egui::{Context, Id, RawInput, UiBuilder, vec2};

        for (initial, amount, visible, logical) in [
            (80., 3., 74., 74.), // within the list
            (43., 3., 40., 37.), // list hits its start, title expands
            (0., -3., 0., 6.),   // title alone collapses
        ] {
            let ctx = Context::default();
            let mut wheel = LineWheel::default();
            let mut offset = initial;
            let mut positions = Vec::new();
            let raw = RawInput {
                time: Some(1.),
                events: vec![Event::MouseWheel {
                    unit: MouseWheelUnit::Line,
                    delta: vec2(0., amount),
                    modifiers: Default::default(),
                }],
                ..Default::default()
            };
            let _ = ctx.run(raw, |ctx| {
                let ui = Ui::new(ctx.clone(), Id::new("wheel"), UiBuilder::new());
                let body = wheel.before(&ui, offset, 40., true);
                let consumed = ctx.current_pass_index() == 0;
                offset = wheel.after(&ui, consumed, body, body, 40., 800.);
                positions.push((body, offset));
                if consumed && visible == initial {
                    ctx.request_discard("Unrelated layout change during title collapse");
                }
            });
            assert_eq!(positions, [(initial, logical), (visible, logical)]);
            let key = LineTail::key(&ctx);
            assert_ne!(
                ctx.data(|d| d.get_temp::<LineTail>(key)).unwrap().remaining,
                0.
            );
        }
    }

    #[test]
    fn opposing_input_cancels_pending_travel_without_losing_short_ticks() {
        let mut wheel = LineWheel::default();
        assert_eq!(wheel.start(0., 120., true), 6.);
        assert_eq!(wheel.tick(0.05), 57.);
        assert_eq!(wheel.tick(0.05), 0.);
        assert_eq!(wheel.start(0.05, -3., true), -3.);
        assert_eq!(wheel.tick(0.08), 0.);
        assert_eq!(wheel.start(1., 120., false), 120.);
        assert!(wheel.motion.is_none());
    }
}
