// SPDX-License-Identifier: GPL-3.0-only

use super::{ControlFlow, Duration, FrameWake, Instant, Repaint, StartCause, Visibility};

#[test]
fn due_animation_wakes_once_without_turning_the_next_timer_into_a_poll() {
    let mut wake = FrameWake::default();
    let start = Instant::now();
    let due = Repaint::deadline(start, Duration::ZERO).unwrap();
    let timer = start + Duration::from_millis(33);
    for now in [start, start + Duration::from_millis(8)] {
        let mut flow = wake.schedule(due.min(timer), now);
        if cfg!(windows) {
            assert_eq!(flow, ControlFlow::Poll);
            assert!(wake.consume_poll(&StartCause::Poll, &mut flow));
            assert_eq!(flow, ControlFlow::Wait);
        } else {
            assert_eq!(flow, ControlFlow::WaitUntil(due));
        }
        // A different window's retry must still sleep until its deadline.
        assert_eq!(wake.schedule(timer, now), ControlFlow::WaitUntil(timer));
        let mut external = ControlFlow::Poll;
        assert!(!wake.consume_poll(&StartCause::Poll, &mut external));
        assert_eq!(external, ControlFlow::Poll);
    }
}

#[test]
fn frame_wakes_never_override_startup_or_an_exit() {
    let mut wake = FrameWake::default();
    let now = Instant::now();
    let mut flow = wake.schedule(now, now);
    assert!(!wake.consume_poll(&StartCause::Init, &mut flow));
    assert!(!wake.consume_poll(&StartCause::Poll, &mut flow));
    wake.schedule(now, now);
    flow = ControlFlow::ExitWithCode(5);
    assert!(!wake.consume_poll(&StartCause::Poll, &mut flow));
    assert_eq!(flow, ControlFlow::ExitWithCode(5));
}

#[test]
fn zero_sized_and_hidden_windows_sleep_but_restoration_rechecks_visibility() {
    let mut view = Visibility::default();
    let size = [480, 800];
    assert!(view.update([0, 800], false, || unreachable!()).unwrap());
    assert!(view.update(size, false, || Ok(true)).unwrap());
    assert!(!view.update(size, false, || Ok(false)).unwrap());
    view.checked = false;
    assert!(view.update(size, false, || Ok(true)).unwrap());
    // Smoke exercises intentionally invisible windows, but still needs a surface.
    assert!(!view.update(size, true, || unreachable!()).unwrap());
    assert!(view.update([480, 0], true, || unreachable!()).unwrap());
}

#[cfg(windows)]
#[test]
fn steady_animation_skips_wry_visibility_getters_until_a_window_change() {
    let mut view = Visibility::default();
    let size = [480, 800];
    assert!(!view.update(size, false, || Ok(false)).unwrap());
    for _ in 0..60 {
        assert!(!view.update(size, false, || unreachable!()).unwrap());
    }
    view.checked = false;
    assert!(view.update(size, false, || Ok(true)).unwrap());
    assert!(!view.update(size, false, || Ok(false)).unwrap());
}

#[test]
fn deadlines_start_at_render_and_an_idle_view_can_sleep() {
    let start = Instant::now();
    let period = Duration::from_millis(20);
    let mut view = Repaint {
        next: Repaint::deadline(start, period),
        ..Default::default()
    };
    assert_eq!(view.next, Some(start + period));
    // A frame that took longer than its interval is due immediately.
    let finished = start + period + Duration::from_millis(1);
    assert!(view.next.unwrap() < finished);
    view.next = Repaint::deadline(finished, Duration::ZERO);
    assert_eq!(view.next, Some(finished));
    view.next = Repaint::deadline(finished, Duration::MAX);
    assert_eq!(view.next, None);
    view.request(finished, false);
    assert_eq!(view.next, Some(finished));
}

#[test]
fn input_cannot_shorten_or_extend_the_surface_retry() {
    let mut view = Repaint::default();
    let timeout = Instant::now();
    let mut out = egui::FullOutput::default();
    let texture = egui::TextureId::Managed(42);
    out.textures_delta.free.push(texture);
    view.timed_out(timeout, (out, true), None);
    let retry = timeout + Duration::from_millis(33);
    for ms in [1, 12, 32] {
        view.request(timeout + Duration::from_millis(ms), false);
        assert_eq!(view.next, Some(retry));
    }
    assert!(!view.wait_for_retry(retry));
    let saved = view.pending.take().unwrap();
    let (out, popup) = saved.output;
    assert!(popup);
    assert_eq!(out.textures_delta.free, [texture]);
    // Even idle saved output needs a fresh pass for any queued input.
    assert!(saved.after_present.is_some_and(|next| next <= retry));
    view.next = Repaint::deadline(retry, Duration::MAX);
    assert_eq!(view.next, None);
}

#[test]
fn covered_owner_and_hidden_popup_paints_leave_window_deadlines_alone() {
    let now = Instant::now();
    let mut main = Repaint::default();
    let mut colors = Repaint {
        next: Some(now + Duration::from_secs(1)),
        ..Default::default()
    };
    for _ in 0..60 {
        main.expose(now, false, true);
        colors.expose(now, true, false);
    }
    assert_eq!(main.next, None);
    assert_eq!(colors.next, Some(now + Duration::from_secs(1)));
    main.expose(now, true, true);
    colors.expose(now, false, false);
    assert_eq!(main.next, Some(now));
    assert_eq!(colors.next, Some(now));
}

#[test]
fn repeated_surface_timeouts_and_paints_preserve_sleep_or_the_original_timer() {
    let started = Instant::now();
    for delay in [
        Duration::MAX,
        Duration::from_millis(40),
        Duration::from_secs(1),
    ] {
        let mut view = Repaint::default();
        let deadline = Repaint::deadline(started, delay);
        view.timed_out(started, (egui::FullOutput::default(), false), deadline);
        for _ in 0..3 {
            let wake = view.next.unwrap();
            view.expose(wake - Duration::from_millis(1), false, false);
            assert_eq!(view.next, Some(wake));
            let retry = view.pending.take().unwrap();
            assert_eq!(retry.after_present, deadline);
            view.timed_out(wake, retry.output, retry.after_present);
        }
        // Exposure also restarts an interrupted retry after suspension.
        view.next = None;
        let resume = started + Duration::from_secs(2);
        view.expose(resume, false, false);
        assert_eq!(view.next, Some(resume));
        assert_eq!(view.pending.unwrap().after_present, deadline);
    }
}

#[test]
fn window_checks_run_during_backoff_without_reacquiring_the_surface() {
    let mut view = Repaint::default();
    let timeout = Instant::now();
    view.timed_out(timeout, (egui::FullOutput::default(), false), None);
    let check = timeout + Duration::from_millis(5);
    view.request(check, true);
    assert_eq!(view.next, Some(check));
    // After processing focus or a vetoed close, observe the original deadline.
    assert!(view.wait_for_retry(check));
    let retry = timeout + Duration::from_millis(33);
    assert_eq!(view.next, Some(retry));
    assert!(!view.wait_for_retry(retry));
    let frame = view.pending.take().unwrap();
    let second_timeout = retry + Duration::from_millis(7);
    view.timed_out(second_timeout, frame.output, frame.after_present);
    assert_eq!(view.next, Some(second_timeout + Duration::from_millis(33)));
    assert_eq!(view.pending.unwrap().after_present, Some(check));
}

#[test]
fn stale_retry_keeps_atlas_updates_but_replaces_dpi_and_ime_output() {
    use egui::{Color32, ColorImage, FullOutput, Rect, TextureId, TextureOptions};
    let upload = |id| {
        (
            TextureId::Managed(id),
            egui::epaint::ImageDelta::full(
                ColorImage::filled([1, 1], Color32::WHITE),
                TextureOptions::LINEAR,
            ),
        )
    };
    let mut previous = FullOutput {
        pixels_per_point: 1.25,
        ..Default::default()
    };
    previous.platform_output.ime = Some(egui::output::IMEOutput {
        rect: Rect::EVERYTHING,
        cursor_rect: Rect::ZERO,
    });
    previous.textures_delta.set.push(upload(1));
    previous.textures_delta.free.push(TextureId::Managed(2));
    let mut view = Repaint::default();
    let now = Instant::now();
    view.timed_out(now, (previous, true), None);
    view.invalidate_layout();
    assert!(view.wait_for_retry(now));
    let retry = view.pending.take().unwrap();
    assert!(retry.stale);
    let mut current = FullOutput {
        pixels_per_point: 2.,
        ..Default::default()
    };
    current.textures_delta.set.push(upload(3));
    current.textures_delta.free.push(TextureId::Managed(4));
    let (out, popup) = retry.refresh((current, false));
    assert!(!popup);
    assert_eq!(out.pixels_per_point, 2.);
    assert!(out.platform_output.ime.is_none());
    let textures = out.textures_delta;
    assert_eq!(
        textures.set.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
        [TextureId::Managed(1), TextureId::Managed(3)]
    );
    assert_eq!(
        textures.free,
        [TextureId::Managed(2), TextureId::Managed(4)]
    );
}

#[test]
fn repeated_dpi_retries_keep_only_the_latest_full_atlas_and_its_patches() {
    use egui::{Color32, ColorImage, FullOutput, TextureId, TextureOptions, epaint::ImageDelta};

    let atlas = TextureId::default();
    let icon = TextureId::Managed(1);
    let image = |width| ColorImage::filled([width, 1], Color32::WHITE);
    let full = |width| ImageDelta::full(image(width), TextureOptions::LINEAR);
    let patch = || ImageDelta::partial([0, 0], image(1), TextureOptions::LINEAR);
    let mut view = Repaint::default();
    let mut initial = FullOutput::default();
    initial
        .textures_delta
        .set
        .extend([(atlas, full(1)), (icon, full(1))]);
    let mut frame = (initial, false);
    for width in 2..=64 {
        for delta in [full(width), patch()] {
            view.timed_out(Instant::now(), frame, None);
            view.invalidate_layout();
            let mut current = FullOutput::default();
            current.textures_delta.set.push((atlas, delta));
            frame = view.pending.take().unwrap().refresh((current, true));
        }
        let updates = &frame.0.textures_delta.set;
        assert_eq!(updates.len(), 3);
        assert_eq!(updates[0].0, icon);
        assert_eq!(updates[1].0, atlas);
        assert_eq!(updates[1].1.image.width(), width);
        assert_eq!(updates[1].1.pos, None);
        assert_eq!(updates[2].0, atlas);
        assert_eq!(updates[2].1.pos, Some([0, 0]));
    }
}
