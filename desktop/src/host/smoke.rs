// SPDX-License-Identifier: GPL-3.0-only

//! Advance only on actual presentations and native Destroyed events.

use super::{COLORS, MAIN};
use std::time::{Duration, Instant};
use tauri_runtime_wry::tao::event::WindowEvent;

/// Never forward real keyboard or pointer events to a hidden editor. Some
/// key combinations read the clipboard before egui receives the event.
pub(super) fn accepts_event(event: &WindowEvent<'_>) -> bool {
    matches!(
        event,
        WindowEvent::Moved(_)
            | WindowEvent::Resized(_)
            | WindowEvent::ScaleFactorChanged { .. }
            | WindowEvent::Resumed
    )
}

pub(super) fn check_hidden(window: &tauri::Window) -> crate::Result<()> {
    if window.is_visible()? || window.is_focused()? {
        return Err(format!("Smoke window {} became visible or focused", window.label()).into());
    }
    Ok(())
}

pub(super) fn check_output(output: &egui::PlatformOutput) -> crate::Result<()> {
    if !output.commands.is_empty() {
        return Err("Unexpected platform command in hidden smoke test".into());
    }
    Ok(())
}

// GTK applies a queued resize in a later configure event. AppKit can
// likewise report the old backing scale during a monitor change. Use the
// surface retry clock, with one fixed deadline for the whole alignment.
const ALIGN_TIMEOUT: Duration = Duration::from_secs(5);

/// The original menu probe still requires immediate restoration on Escape.
fn popup(ctx: &egui::Context, open: &mut bool) {
    let saved = ctx.style();
    ctx.style_mut(|style| style.animation_time = 0.);
    let id = egui::Id::new("miuix-native-popup-smoke");
    let ui = egui::Ui::new(ctx.clone(), id, egui::UiBuilder::new());
    let anchor = ui.interact(
        egui::Rect::from_min_size(egui::pos2(24., 72.), egui::vec2(220., 40.)),
        id.with("anchor"),
        egui::Sense::click(),
    );
    let _ = miuix::ListPopup::new(&anchor)
        .open(open)
        .window(true)
        .show(|ui| {
            ui.label("Native popup");
        });
    ctx.set_style(saved);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Menu,
    CloseMenu,
    Enter,
    CloseDialog,
    Exit,
    Complete,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Action {
    /// Request a real Wry Close and wait for its corresponding Escape.
    Close,
    /// Present another animation sample without advancing the owner's counter.
    Animate,
    /// An owner frame was successfully presented after dismissal.
    Restored,
}

/// Each native owner has its own probe. A pending swapchain retry reuses the
/// observations from the original egui pass until presentation succeeds.
pub(super) struct Probe {
    stage: Stage,
    align_deadline: Option<Instant>,
    close_received: bool,
    open: bool,
    started: Option<f64>,
    previous_rect: Option<egui::Rect>,
    previous_time: Option<f64>,
    rect: Option<egui::Rect>,
    live: bool,
    dismissed: bool,
    finished: bool,
    exiting: bool,
}

impl Probe {
    pub fn new() -> Self {
        Self {
            stage: Stage::Menu,
            align_deadline: None,
            close_received: false,
            open: true,
            started: None,
            previous_rect: None,
            previous_time: None,
            rect: None,
            live: false,
            dismissed: false,
            finished: false,
            exiting: false,
        }
    }

    pub fn waiting_for_close(&self) -> bool {
        matches!(self.stage, Stage::CloseMenu | Stage::CloseDialog)
    }

    pub fn receive_close(&mut self) -> bool {
        self.waiting_for_close() && !std::mem::replace(&mut self.close_received, true)
    }

    pub fn waiting_for_alignment(&self) -> bool {
        self.align_deadline.is_some()
    }

    fn aligned(&mut self, now: Instant, matches: bool, asynchronous: bool) -> crate::Result<bool> {
        if matches {
            self.align_deadline = None;
            return Ok(true);
        }
        if asynchronous && now < *self.align_deadline.get_or_insert(now + ALIGN_TIMEOUT) {
            return Ok(false);
        }
        Err("Popup did not reach its owner's client geometry".into())
    }

    pub fn check_popup(
        &mut self,
        owner: &tauri::Window,
        popup: &tauri::Window,
        size: [u32; 2],
        scale: f32,
    ) -> crate::Result<bool> {
        let actual: [u32; 2] = popup.inner_size()?.into();
        let dpi = popup.scale_factor()? as f32;
        if owner.is_visible()? || popup.is_visible()? {
            return Err("Smoke popup or owner became visible during alignment".into());
        }
        if cfg!(windows) && popup.inner_position()? != owner.inner_position()? {
            return Err("Hidden popup and owner have different client origins".into());
        }
        self.aligned(
            Instant::now(),
            actual == size && dpi == scale,
            cfg!(any(target_os = "linux", target_os = "macos")),
        )
        .map_err(|err| {
            format!("{err}: expected {size:?} scale {scale}, got {actual:?} scale {dpi}").into()
        })
    }

    pub fn begin(&mut self, raw: &mut egui::RawInput) {
        // A slow adapter can block longer than the entire exit duration.
        // Limit simulation steps so at least one retained frame is inspected.
        if let Some(now) = raw.time {
            let t = self.previous_time.map_or(now, |prev| now.min(prev + 0.06));
            raw.time = Some(t);
            self.previous_time = Some(t);
        }
        self.dismissed = false;
        self.finished = false;
        self.live = false;
        self.rect = None;
    }

    pub fn show(&mut self, ctx: &egui::Context) {
        if matches!(self.stage, Stage::Menu | Stage::CloseMenu) {
            popup(ctx, &mut self.open);
            return;
        }
        let result = miuix::Dialog::new("Window dialog")
            .id(egui::Id::new("miuix-native-dialog-smoke"))
            .window(true)
            .show_open(ctx, &mut self.open, |ui| {
                ui.label("Animated dismissal");
            });
        // A second layout pass can follow the pass consuming Escape or the
        // final animation tick, so preserve one-shot events across the run.
        self.rect = result.rect;
        self.live |= result.inner.is_some();
        self.dismissed |= result.dismiss_requested;
        self.finished |= result.finished;
    }

    pub fn presented(&mut self, ctx: &egui::Context, popup: bool) -> crate::Result<Action> {
        let now = ctx.input(|i| i.time);
        match self.stage {
            Stage::Menu if self.open && popup => {
                self.stage = Stage::CloseMenu;
                self.close_received = false;
                Ok(Action::Close)
            }
            Stage::CloseMenu if self.close_received && !self.open && !popup => {
                self.stage = Stage::Enter;
                self.open = true;
                Ok(Action::Restored)
            }
            Stage::Enter if self.open && popup && self.live && !self.finished => {
                let rect = self.rect.ok_or("Missing opening window dialog")?;
                let elapsed = now - *self.started.get_or_insert(now);
                let stable = self.previous_rect.replace(rect).is_some_and(|last| {
                    last.min.distance(rect.min) < 0.5 && last.max.distance(rect.max) < 0.5
                });
                if elapsed >= 0.5
                    && stable
                    && rect.is_positive()
                    && ctx.screen_rect().contains_rect(rect)
                {
                    self.stage = Stage::CloseDialog;
                    self.close_received = false;
                    Ok(Action::Close)
                } else {
                    Ok(Action::Animate)
                }
            }
            Stage::CloseDialog
                if self.close_received && self.dismissed && !self.open && popup && !self.finished =>
            {
                self.stage = Stage::Exit;
                Ok(Action::Animate)
            }
            Stage::Exit if !self.open && !self.live && !self.dismissed => {
                if !self.finished && popup && self.rect.is_some() {
                    self.exiting = true;
                    return Ok(Action::Animate);
                }
                if self.exiting && self.finished && !popup && self.rect.is_none() {
                    self.stage = Stage::Complete;
                    return Ok(Action::Restored);
                }
                Err("Window dialog lost its retained exit or failed to restore its owner".into())
            }
            _ => Err(format!(
                "Unexpected native popup state in {:?}: open={}, window={popup}, live={}, dismissed={}, finished={}",
                self.stage, self.open, self.live, self.dismissed, self.finished
            ).into()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Single,
    Pair,
    ClosingColors { next: u64 },
    AfterColors { next: u64 },
    Idle { pair: bool },
    ClosingMain,
    Complete,
}

/// Request a physical resize after the initial owner presentation. The next
/// menu must align with the resized client and return to a resized swapchain.
struct Resize {
    original: [u32; 2],
    requested: [u32; 2],
    observed: Option<[u32; 2]>,
    peer: Option<[u32; 2]>,
}

impl Resize {
    fn new(original: [u32; 2], scale: f32, peer: Option<[u32; 2]>) -> Self {
        let [width, height] = original;
        // GTK accepts only whole logical units, even for PhysicalSize.
        let scale = f64::from(scale);
        let logical = (f64::from(width) / scale).round();
        let logical = if logical > super::MIN_WIDTH {
            ((super::MIN_WIDTH + logical) / 2.).floor()
        } else {
            super::DEMO_SIZE.0
        };
        let width = (logical * scale).round() as u32;
        Self {
            original,
            requested: [width, height],
            observed: None,
            peer,
        }
    }

    fn observe(&mut self, slot: usize, dialog: bool, size: [u32; 2]) {
        if slot == MAIN && !dialog && size == self.requested {
            self.observed = Some(size);
        }
    }

    fn verify(&self, actual: [u32; 2], peer: Option<[u32; 2]>) -> crate::Result<()> {
        if self.observed != Some(self.requested) || actual != self.requested || peer != self.peer {
            return Err(format!(
                "Hidden resize {:?} -> {:?}, event {:?}, client {actual:?}, peer {:?} -> {peer:?}",
                self.original, self.requested, self.observed, self.peer,
            )
            .into());
        }
        Ok(())
    }
}

const TIMEOUT: Duration = Duration::from_secs(60);
const SAMPLE: Duration = Duration::from_secs(10);

/// Last resort if a driver or native dispatch blocks the event-loop deadline.
/// Dropping the sender cancels this thread without posting a Tao event.
#[cfg(any(feature = "demo", test))]
pub(super) fn watchdog() -> std::sync::mpsc::Sender<()> {
    use std::sync::mpsc::{RecvTimeoutError, channel};
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        if let Err(RecvTimeoutError::Timeout) = rx.recv_timeout(TIMEOUT + Duration::from_secs(5)) {
            std::process::exit(1);
        }
    });
    tx
}

#[derive(Default)]
pub(super) struct Idle {
    until: Option<Instant>,
    pub submits: [u64; 2],
    pub wakes: u64,
    pub exposes: u64,
    immediate: u64,
    delayed: u64,
    asleep: u64,
}

impl Idle {
    // Count the merged root request once per newly generated output, even
    // when the host needs more than one acquire attempt to present it.
    pub fn request(&mut self, delay: Duration) {
        match delay {
            Duration::ZERO => self.immediate += 1,
            Duration::MAX => self.asleep += 1,
            _ => self.delayed += 1,
        }
    }
}

pub(super) struct Smoke {
    phase: Phase,
    resize: Option<Resize>,
    idle: Option<Idle>,
    pub deadline: Instant,
}

impl Smoke {
    #[cfg(any(feature = "demo", test))]
    pub fn new(pair: bool) -> Self {
        Self {
            phase: if pair { Phase::Pair } else { Phase::Single },
            resize: None,
            idle: None,
            deadline: Instant::now() + TIMEOUT,
        }
    }

    #[cfg(any(feature = "demo", test))]
    pub fn with_idle(mut self, enabled: bool) -> Self {
        self.idle = enabled.then(Idle::default);
        self
    }

    pub fn observing_idle(&self) -> bool {
        self.idle.is_some()
    }

    // Preserve each final scripted frame's real egui deadline, including
    // the first owner to finish while its peer is still animating.
    pub fn force_pacing(&self, frames: u64) -> bool {
        match self.phase {
            Phase::Idle { .. } => false,
            Phase::Pair if self.observing_idle() => frames < 3,
            Phase::Single | Phase::AfterColors { .. } if self.observing_idle() => {
                frames < self.target()
            }
            _ => true,
        }
    }

    pub fn counts(&mut self, now: Instant) -> Option<&mut Idle> {
        self.idle
            .as_mut()
            .filter(|idle| idle.until.is_some_and(|end| now < end))
    }

    pub fn next_deadline(&self) -> Instant {
        self.idle
            .as_ref()
            .and_then(|idle| idle.until)
            .map_or(self.deadline, |end| self.deadline.min(end))
    }

    // Arm one host timeout at the first natural sleep. Never change the
    // view's repaint state or restart the interval after a wake.
    pub fn observe(
        &mut self,
        now: Instant,
        sleeping: [bool; 2],
        main_frames: u64,
    ) -> Option<usize> {
        let Phase::Idle { pair } = self.phase else {
            return None;
        };
        let idle = self.idle.as_mut()?;
        if sleeping[MAIN] && (!pair || sleeping[COLORS]) && idle.until.is_none() {
            idle.until = Some(now + SAMPLE);
        }
        if now < idle.until? {
            return None;
        }
        println!(
            "Tauri native idle window_ms={} submits={} egui_immediate={} egui_delayed={} egui_no_request={} exposes={} tao_wakes={} hidden_owners={} main_submits={} color_submits={}",
            SAMPLE.as_millis(),
            idle.submits.iter().sum::<u64>(),
            idle.immediate,
            idle.delayed,
            idle.asleep,
            idle.exposes,
            idle.wakes,
            if pair { 2 } else { 1 },
            idle.submits[MAIN],
            idle.submits[COLORS],
        );
        *idle = Idle::default();
        if pair {
            // More than three frames may have been presented by now. Still
            // require a fresh owner presentation after Color's destruction.
            self.phase = Phase::ClosingColors {
                next: main_frames + 1,
            };
            Some(COLORS)
        } else {
            self.phase = Phase::ClosingMain;
            Some(MAIN)
        }
    }

    pub fn waiting_for_resize(&self, slot: usize) -> bool {
        slot == MAIN && self.resize.as_ref().is_some_and(|r| r.observed.is_none())
    }

    pub fn resized(&mut self, slot: usize, dialog: bool, size: [u32; 2]) {
        if let Some(resize) = &mut self.resize {
            resize.observe(slot, dialog, size);
        }
    }

    pub fn check_resize(&mut self, views: &[Option<Box<super::View>>; 2]) -> crate::Result<()> {
        let Some(main) = &views[MAIN] else {
            return Ok(());
        };
        let client_size = |view: &super::View| -> crate::Result<[u32; 2]> {
            let actual = view.window.inner_size()?.into();
            if actual != view.size {
                return Err(format!("Stale client size on {}", view.window.label()).into());
            }
            Ok(actual)
        };
        if main.frames == 1 && self.resize.is_none() {
            let size = client_size(main)?;
            let peer = views[COLORS].as_deref().map(client_size).transpose()?;
            let resize = Resize::new(size, main.scale, peer);
            let [width, height] = resize.requested;
            self.resize = Some(resize);
            main.window
                .set_size(tauri::PhysicalSize::new(width, height))?;
            check_hidden(&main.window)?;
        } else if main.frames == 2
            && let Some(resize) = self.resize.take()
        {
            let size = client_size(main)?;
            let peer = views[COLORS].as_deref().map(client_size).transpose()?;
            resize.verify(size, peer)?;
            println!(
                "Tauri native smoke test: hidden client resized from {:?} to {size:?}",
                resize.original
            );
        }
        Ok(())
    }

    /// Ordinary smoke synchronizes at three frames. Idle probes let both
    /// views keep their own deadlines until the shared sample is complete.
    pub fn target(&self) -> u64 {
        match self.phase {
            Phase::Pair if self.observing_idle() => u64::MAX,
            Phase::Single | Phase::Pair => 3,
            Phase::AfterColors { next } => next,
            Phase::Idle { .. } => u64::MAX,
            _ => 0,
        }
    }

    /// Which window should be closed at this checkpoint, if any?
    pub fn after_present(&mut self, frames: [u64; 2]) -> Option<usize> {
        match (self.phase, frames) {
            (Phase::Pair, [main, colors]) if self.observing_idle() && main >= 3 && colors >= 3 => {
                self.phase = Phase::Idle { pair: true };
                None
            }
            (Phase::Pair, [3, 3]) => {
                self.phase = Phase::ClosingColors { next: 4 };
                Some(COLORS)
            }
            (Phase::Single | Phase::AfterColors { .. }, [main, 0]) if main == self.target() => {
                if self.observing_idle() {
                    self.phase = Phase::Idle { pair: false };
                    return None;
                }
                self.phase = Phase::ClosingMain;
                Some(MAIN)
            }
            _ => None,
        }
    }

    pub fn destroyed(&mut self, slot: usize) {
        self.phase = match (self.phase, slot) {
            (Phase::ClosingColors { next }, COLORS) => Phase::AfterColors { next },
            (Phase::ClosingMain, MAIN) => Phase::Complete,
            // An unexpected destruction cannot lead to a successful test.
            _ => {
                self.deadline = Instant::now();
                return;
            }
        };
    }

    pub fn complete(&self) -> bool {
        self.phase == Phase::Complete
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asynchronous_geometry_waits_once_and_cannot_extend_its_deadline() {
        let mut probe = Probe::new();
        let start = Instant::now();
        assert!(probe.aligned(start, false, false).is_err());
        assert!(!probe.waiting_for_alignment());
        assert!(!probe.aligned(start, false, true).unwrap());
        assert!(probe.waiting_for_alignment());
        assert!(
            !probe
                .aligned(start + ALIGN_TIMEOUT / 2, false, true)
                .unwrap()
        );
        assert!(probe.aligned(start + ALIGN_TIMEOUT, false, true).is_err());
        let mut probe = Probe::new();
        assert!(!probe.aligned(start, false, true).unwrap());
        assert!(
            probe
                .aligned(start + ALIGN_TIMEOUT / 2, true, true)
                .unwrap()
        );
        assert!(!probe.waiting_for_alignment());
        assert_eq!(probe.stage, Stage::Menu);
    }

    #[test]
    fn a_physical_resize_survives_a_gtk_logical_round_trip() {
        let resize = Resize::new([1922, 1280], 2., None);
        let [width, height] = resize.requested;
        let size = tauri::PhysicalSize::new(width, height);
        assert_eq!(size.to_logical::<i32>(2.).to_physical::<u32>(2.), size);
    }

    #[test]
    fn smoke_rejects_clipboard_and_link_commands_without_executing_them() {
        let mut output = egui::PlatformOutput::default();
        check_output(&output).unwrap();
        for command in [
            egui::OutputCommand::CopyText("sample".into()),
            egui::OutputCommand::OpenUrl(egui::OpenUrl::new_tab("https://example.invalid/")),
        ] {
            output.commands = vec![command];
            assert!(check_output(&output).is_err());
        }
    }

    #[test]
    fn hidden_windows_only_forward_geometry_to_the_input_adapter() {
        use tauri_runtime_wry::tao::keyboard::ModifiersState;
        let mut size = tauri::PhysicalSize::new(840, 1680);
        assert!(accepts_event(&WindowEvent::Resized(size)));
        assert!(accepts_event(&WindowEvent::ScaleFactorChanged {
            scale_factor: 2.,
            new_inner_size: &mut size,
        }));
        assert!(!accepts_event(&WindowEvent::ReceivedImeText("输入".into())));
        assert!(!accepts_event(&WindowEvent::ModifiersChanged(
            ModifiersState::SHIFT
        )));
        assert!(!accepts_event(&WindowEvent::Focused(false)));
        assert!(!accepts_event(&WindowEvent::DecorationsClick));
    }

    #[test]
    fn resize_waits_for_the_main_client_and_leaves_the_peer_unchanged() {
        use super::super::{DEMO_SIZE, MIN_WIDTH};
        for scale in [1., 1.25, 1.75, 2.] {
            let min = (MIN_WIDTH * scale).ceil() as u32;
            let peer = [(DEMO_SIZE.0 * scale) as u32, (DEMO_SIZE.1 * scale) as u32];
            for width in [min, peer[0]] {
                let mut test = Smoke::new(true);
                let before = [width, peer[1]];
                let probe = Resize::new(before, scale as f32, Some(peer));
                let after = probe.requested;
                assert_ne!(before, after);
                assert!(after[0] >= min);
                assert_eq!(after[1], before[1]);
                assert!(probe.verify(after, Some(peer)).is_err());
                test.resize = Some(probe);
                test.resized(MAIN, true, after);
                test.resized(COLORS, false, after);
                test.resized(MAIN, false, before);
                test.resized(MAIN, false, [after[0] + 1, after[1]]);
                test.resized(MAIN, false, [0, 0]);
                assert!(test.waiting_for_resize(MAIN));
                assert!(!test.waiting_for_resize(COLORS));
                test.resized(MAIN, false, after);
                assert!(!test.waiting_for_resize(MAIN));
                let probe = test.resize.unwrap();
                assert!(probe.verify(before, Some(peer)).is_err());
                assert!(probe.verify(after, None).is_err());
                assert!(probe.verify(after, Some([peer[0] + 1, peer[1]])).is_err());
                probe.verify(after, Some(peer)).unwrap();
            }
        }
    }

    #[test]
    fn slow_frames_retain_the_dialog_until_the_exit_finishes() {
        for size in [egui::vec2(420., 840.), egui::vec2(1024., 720.)] {
            let ctx = egui::Context::default();
            let mut probe = Probe::new();
            let mut restored = 0;
            let mut retained = 0;
            for i in 0..40 {
                let mut input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                    // Longer than the entire dialog exit, as on a stalled GPU.
                    time: Some(f64::from(i) * 0.4),
                    ..Default::default()
                };
                let waiting = probe.waiting_for_close();
                if waiting {
                    assert!(probe.receive_close());
                    assert!(!probe.receive_close());
                    super::super::dialog::send_escape(&mut input);
                } else {
                    assert!(!probe.receive_close());
                }
                probe.begin(&mut input);
                let before = probe.stage;
                let first_pass = ctx.cumulative_pass_nr();
                let _ = ctx.run(input, |ctx| {
                    probe.show(ctx);
                    if matches!(before, Stage::CloseDialog | Stage::Exit)
                        && ctx.cumulative_pass_nr() == first_pass
                    {
                        ctx.request_discard("verify one-shot dialog events across layout passes");
                    }
                });
                let popup = miuix::take_window_popup(&ctx);
                assert!(!ctx.input(|i| i.key_down(egui::Key::Escape)));
                let action = probe.presented(&ctx, popup).unwrap();
                if before == Stage::CloseDialog {
                    assert_eq!(action, Action::Animate);
                    assert!(popup && !probe.open && probe.dismissed);
                }
                if before == Stage::Exit && popup {
                    assert!(!probe.live && probe.rect.is_some());
                    retained += 1;
                }
                match action {
                    Action::Restored => {
                        restored += 1;
                        assert!(!popup);
                    }
                    Action::Close => assert!(popup && probe.waiting_for_close()),
                    Action::Animate => assert!(popup && !probe.waiting_for_close()),
                }
                if probe.stage == Stage::Complete {
                    break;
                }
            }
            assert!(retained > 0);
            assert_eq!(restored, 2);
            assert_eq!(probe.stage, Stage::Complete);
        }
    }

    #[test]
    fn popup_request_is_consumed_once_and_native_close_releases_escape() {
        let ctx = egui::Context::default();
        let mut open = true;
        let _ = ctx.run(Default::default(), |ctx| popup(ctx, &mut open));
        assert!(open && miuix::take_window_popup(&ctx));
        assert!(!miuix::take_window_popup(&ctx));
        let mut input = egui::RawInput::default();
        super::super::dialog::send_escape(&mut input);
        let _ = ctx.run(input, |ctx| popup(ctx, &mut open));
        assert!(!open && !miuix::take_window_popup(&ctx));
        assert!(!ctx.input(|i| i.key_down(egui::Key::Escape)));
    }

    #[test]
    fn only_the_last_layout_pass_selects_the_popup_surface() {
        for requested_pass in [0, 1] {
            let ctx = egui::Context::default();
            let initial = ctx.cumulative_pass_nr();
            let mut open = true;
            let _ = ctx.run(Default::default(), |ctx| {
                let pass = ctx.cumulative_pass_nr() - initial;
                if pass == requested_pass {
                    popup(ctx, &mut open);
                }
                if pass == 0 {
                    ctx.request_discard("remeasure desktop popup");
                }
            });
            assert_eq!(ctx.cumulative_pass_nr() - initial, 2);
            assert_eq!(miuix::take_window_popup(&ctx), requested_pass == 1);
            assert!(!miuix::take_window_popup(&ctx));
        }
    }

    #[test]
    fn wait_for_both_surfaces_then_require_a_present_after_child_destruction() {
        let mut test = Smoke::new(true);
        assert_eq!(test.target(), 3);
        assert_eq!(test.after_present([3, 2]), None);
        assert_eq!(test.after_present([3, 3]), Some(COLORS));
        assert_eq!(test.target(), 0);
        assert_eq!(test.after_present([3, 3]), None);
        test.destroyed(COLORS);
        assert_eq!(test.target(), 4);
        assert_eq!(test.after_present([3, 0]), None);
        assert_eq!(test.after_present([4, 0]), Some(MAIN));
        assert!(!test.complete());
        test.destroyed(MAIN);
        assert!(test.complete());
    }

    #[test]
    fn idle_observation_preserves_natural_pacing_and_excludes_its_own_wake() {
        let mut test = Smoke::new(false).with_idle(true);
        assert!(test.force_pacing(2));
        assert!(!test.force_pacing(3));
        assert_eq!(test.after_present([3, 0]), None);
        assert_eq!(test.target(), u64::MAX);
        assert!(!test.force_pacing(4));
        let start = Instant::now();
        assert_eq!(test.observe(start, [false; 2], 3), None);
        assert_eq!(test.next_deadline(), test.deadline);
        assert!(test.counts(start).is_none());

        assert_eq!(test.observe(start, [true, false], 3), None);
        let end = start + SAMPLE;
        assert_eq!(test.next_deadline(), end);
        let counts = test.counts(start).unwrap();
        counts.request(Duration::ZERO);
        counts.request(Duration::from_millis(16));
        counts.request(Duration::MAX);
        assert_eq!((counts.immediate, counts.delayed, counts.asleep), (1, 1, 1));
        assert_eq!(
            (counts.submits, counts.wakes, counts.exposes),
            ([0; 2], 0, 0)
        );
        assert_eq!(
            test.observe(start + Duration::from_secs(1), [true, false], 3),
            None
        );
        assert_eq!(test.next_deadline(), end);
        assert!(test.counts(end).is_none());
        assert_eq!(test.observe(end, [false; 2], 4), Some(MAIN));
        assert_eq!(test.next_deadline(), test.deadline);
        assert!(!test.complete());
        test.destroyed(MAIN);
        assert!(test.complete());
    }

    #[test]
    fn live_pair_uses_both_deadlines_and_resets_before_observing_the_survivor() {
        let mut test = Smoke::new(true).with_idle(true);
        let now = Instant::now();
        assert!(test.force_pacing(2));
        assert!(!test.force_pacing(3));
        assert_eq!(test.target(), u64::MAX);
        assert_eq!(test.after_present([3, 2]), None);
        assert_eq!(test.observe(now, [true; 2], 3), None);
        assert!(test.counts(now).is_none());
        assert_eq!(test.after_present([4, 3]), None);
        for waiting in [[true, false], [false, true]] {
            assert_eq!(test.observe(now, waiting, 4), None);
            assert!(test.counts(now).is_none());
        }
        assert_eq!(test.observe(now, [true; 2], 4), None);
        let counts = test.counts(now).unwrap();
        counts.submits = [1, 2];
        counts.wakes = 3;
        counts.request(Duration::ZERO);
        let end = now + SAMPLE;
        assert_eq!(test.next_deadline(), end);
        assert_eq!(test.after_present([5, 5]), None);
        assert!(test.counts(end).is_none());
        assert_eq!(test.observe(end, [false; 2], 5), Some(COLORS));
        assert_eq!(test.target(), 0);
        test.destroyed(COLORS);
        assert_eq!(test.target(), 6);
        assert!(!test.force_pacing(6));
        assert_eq!(test.after_present([5, 0]), None);
        assert_eq!(test.observe(end, [true, false], 5), None);
        assert!(test.counts(end).is_none());
        assert_eq!(test.after_present([6, 0]), None);
        assert_eq!(test.observe(end, [true, false], 6), None);
        let counts = test.counts(end).unwrap();
        assert_eq!(
            (counts.submits, counts.wakes, counts.immediate),
            ([0; 2], 0, 0)
        );
        assert_eq!(test.next_deadline(), end + SAMPLE);
        assert_eq!(test.observe(end + SAMPLE, [true, false], 6), Some(MAIN));
        test.destroyed(MAIN);
        assert!(test.complete());
    }

    #[test]
    fn idle_observation_cannot_extend_smoke_deadline() {
        let mut test = Smoke::new(true).with_idle(true);
        let now = Instant::now();
        assert_eq!(test.after_present([3, 3]), None);
        test.deadline = now + Duration::from_secs(1);
        assert_eq!(test.observe(now, [true; 2], 3), None);
        assert_eq!(test.next_deadline(), test.deadline);
        test.destroyed(MAIN);
        assert!(!test.complete());
    }

    #[test]
    fn single_window_keeps_the_three_frame_contract() {
        let mut test = Smoke::new(false);
        assert_eq!(test.after_present([2, 0]), None);
        assert_eq!(test.after_present([3, 0]), Some(MAIN));
        test.destroyed(MAIN);
        assert!(test.complete());
    }
}
