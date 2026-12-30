// SPDX-License-Identifier: GPL-3.0-only

use super::{ControlFlow, Duration, FrameWake, Instant, Repaint, StartCause, Visibility};

#[test]
fn each_egui_cursor_maps_to_a_distinct_native_request() {
    use super::native_cursor;
    use egui::CursorIcon as E;
    use tauri::CursorIcon as T;

    assert_eq!(native_cursor(E::None), None);
    assert_eq!(native_cursor(E::Default), Some(T::Default));
    assert_eq!(native_cursor(E::Text), Some(T::Text));
    assert_eq!(native_cursor(E::Crosshair), Some(T::Crosshair));
    assert_eq!(native_cursor(E::NotAllowed), Some(T::NotAllowed));
    let requests: std::collections::HashSet<_> = E::ALL.into_iter().map(native_cursor).collect();
    assert_eq!(requests.len(), E::ALL.len());
}

#[test]
fn idle_observation_includes_delayed_repaints_but_excludes_acquisition_retries() {
    let now = Instant::now();
    let mut repaint = Repaint::default();
    assert!(repaint.can_observe_idle(now));
    repaint.next = Some(now + Duration::from_secs(1));
    assert!(repaint.can_observe_idle(now));
    assert!(!repaint.can_observe_idle(now + Duration::from_secs(1)));
    repaint.timed_out(now, (Default::default(), false), None);
    assert!(!repaint.can_observe_idle(now));
}

#[test]
fn due_animation_wakes_once_without_turning_the_next_timer_into_a_poll() {
    let mut wake = FrameWake::default();
    let start = Instant::now();
    let due = Repaint::deadline(start, Duration::ZERO).unwrap();
    let timer = start + Duration::from_millis(33);
    for now in [start, start + Duration::from_millis(8)] {
        let mut flow = wake.schedule(due.min(timer), now, |_| unreachable!());
        if cfg!(windows) {
            assert_eq!(flow, ControlFlow::Poll);
            assert!(wake.consume_poll(&StartCause::Poll, &mut flow));
            assert_eq!(flow, ControlFlow::Wait);
        } else {
            assert_eq!(flow, ControlFlow::WaitUntil(due));
        }
        // A different window's retry must still sleep until its deadline.
        assert_eq!(
            wake.schedule(timer, now, |_| unreachable!()),
            ControlFlow::WaitUntil(timer)
        );
        let mut external = ControlFlow::Poll;
        assert!(!wake.consume_poll(&StartCause::Poll, &mut external));
        assert_eq!(external, ControlFlow::Poll);
    }
}

#[test]
fn frame_wakes_never_override_startup_or_an_exit() {
    let mut wake = FrameWake::default();
    let now = Instant::now();
    let mut flow = wake.schedule(now, now, |_| false);
    assert!(!wake.consume_poll(&StartCause::Init, &mut flow));
    assert!(!wake.consume_poll(&StartCause::Poll, &mut flow));
    wake.schedule(now, now, |_| false);
    flow = ControlFlow::ExitWithCode(5);
    assert!(!wake.consume_poll(&StartCause::Poll, &mut flow));
    assert_eq!(flow, ControlFlow::ExitWithCode(5));
}

#[cfg(windows)]
#[test]
fn sustained_frames_share_one_wake_without_repeated_timer_cancellation() {
    use super::Message;

    let mut wake = FrameWake::default();
    let now = Instant::now();
    let mut flow = wake.schedule(now, now, |_| unreachable!());
    assert_eq!(flow, ControlFlow::Poll);
    assert!(wake.consume_poll(&StartCause::Poll, &mut flow));

    for _ in 0..120 {
        let mut queued = None;
        let flow = wake.schedule(now, now, |message| {
            queued = Some(message);
            true
        });
        assert_eq!(flow, ControlFlow::Wait);
        // A peer draws before the queued task arrives. It must not post a
        // second wake or consume an unrelated lifecycle notification.
        assert_eq!(
            wake.schedule(now, now, |_| unreachable!()),
            ControlFlow::Wait
        );
        let mut external = ControlFlow::Poll;
        assert!(!wake.consume_poll(&StartCause::Poll, &mut external));
        let Some(Message::Task(ack)) = queued else {
            panic!("missing frame acknowledgement");
        };
        assert_eq!(std::mem::size_of_val(&*ack), 0);
        ack();
    }
    // The animated owner can be minimized before delivery. Its late wake
    // must not turn a peer's surface retry into another immediate frame.
    let mut pending = None;
    let flow = wake.schedule(now, now, |message| {
        pending = Some(message);
        true
    });
    assert_eq!(flow, ControlFlow::Wait);
    let retry = now + Duration::from_millis(33);
    assert_eq!(
        wake.schedule(retry, now, |_| unreachable!()),
        ControlFlow::WaitUntil(retry)
    );
    let Some(Message::Task(ack)) = pending else {
        panic!("missing final wake");
    };
    ack();
    assert_eq!(
        wake.schedule(retry, now, |_| unreachable!()),
        ControlFlow::WaitUntil(retry)
    );
    // Restarting animation must cancel a real pending timer again.
    assert_eq!(
        wake.schedule(now, now, |_| unreachable!()),
        ControlFlow::Poll
    );
}

#[cfg(windows)]
#[test]
fn failed_proxy_wake_falls_back_to_poll_and_allows_another_post() {
    let mut wake = FrameWake::default();
    let now = Instant::now();
    let mut flow = wake.schedule(now, now, |_| unreachable!());
    assert!(wake.consume_poll(&StartCause::Poll, &mut flow));
    for _ in 0..2 {
        let mut attempted = false;
        let mut flow = wake.schedule(now, now, |_| {
            attempted = true;
            false
        });
        assert!(attempted);
        assert_eq!(flow, ControlFlow::Poll);
        assert!(wake.consume_poll(&StartCause::Poll, &mut flow));
        assert_eq!(flow, ControlFlow::Wait);
    }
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
fn repeated_acquisition_failures_back_off_per_window_and_keep_the_last_frame() {
    let mut blocked = Repaint::default();
    let mut peer = Repaint::default();
    let mut now = Instant::now();
    let mut output = egui::FullOutput::default();
    let texture = egui::TextureId::Managed(17);
    output.textures_delta.free.push(texture);
    let mut frame = (output, true);
    for delay in [33, 66, 132, 264, 528, 1000, 1000] {
        blocked.timed_out(now, frame, None);
        now += Duration::from_millis(delay);
        assert_eq!(blocked.next, Some(now));
        assert!(blocked.wait_for_retry(now - Duration::from_millis(1)));
        assert!(!blocked.wait_for_retry(now));
        let pending = blocked.pending.take().unwrap();
        assert_eq!(pending.after_present, None);
        frame = pending.output;
    }
    assert!(frame.1);
    assert_eq!(frame.0.textures_delta.free, [texture]);
    // The peer is animating. Its own retry clock stays independent, even
    // once the deadline passes and the next egui pass is already overdue.
    let deadline = Some(now + Repaint::RETRY);
    for _ in 0..3 {
        peer.timed_out(now, (egui::FullOutput::default(), false), deadline);
        now += Repaint::RETRY;
        assert_eq!(peer.next, Some(now));
        assert_eq!(peer.pending.take().unwrap().after_present, deadline);
    }
}

#[test]
fn a_saved_animation_deadline_cannot_keep_failed_acquisitions_at_full_rate() {
    let mut view = Repaint::default();
    let mut now = Instant::now();
    let deadline = Some(now);
    let texture = egui::TextureId::Managed(71);
    let mut output = egui::FullOutput::default();
    output.textures_delta.free.push(texture);
    let mut frame = (output, true);
    for delay in [33, 33, 33, 66, 132, 264, 528, 1000, 1000] {
        view.timed_out(now, frame, deadline);
        now += Duration::from_millis(delay);
        assert_eq!(view.next, Some(now));
        let saved = view.pending.take().unwrap();
        assert_eq!(saved.after_present, deadline);
        frame = saved.output;
    }
    // Prolonged failure must not roll the counter around to fast retries.
    view.retry_count = u32::MAX;
    view.timed_out(now, frame, deadline);
    assert_eq!(view.next, Some(now + Repaint::MAX_RETRY));
    let input = now + Duration::from_millis(5);
    view.request(input, false);
    let retry = input + Repaint::RETRY;
    assert_eq!(view.next, Some(retry));
    let saved = view.pending.take().unwrap();
    assert_eq!(saved.after_present, Some(input));
    assert!(saved.output.1);
    assert_eq!(saved.output.0.textures_delta.free, [texture]);
    view.timed_out(retry, saved.output, saved.after_present);
    assert_eq!(view.next, Some(retry + Repaint::RETRY));
}

#[test]
fn delayed_repaint_advances_one_retry_without_cancelling_backoff() {
    let start = Instant::now();
    for (timer, expected) in [(200, 200), (170, 198)] {
        let mut view = Repaint::default();
        let deadline = Repaint::deadline(start, Duration::from_millis(timer));
        let mut now = start;
        let mut output = (egui::FullOutput::default(), false);
        // At 165 ms the next retry would be 297 ms. Accommodate the timer
        // once while retaining a minimum of 33 ms between failed attempts.
        for elapsed in [33, 66, 99, 165, expected, expected + 264] {
            view.timed_out(now, output, deadline);
            now = start + Duration::from_millis(elapsed);
            assert_eq!(view.next, Some(now));
            assert!(!view.wait_for_retry(now));
            let saved = view.pending.take().unwrap();
            assert_eq!(saved.after_present, deadline);
            output = saved.output;
        }
    }
}

#[test]
fn resizing_a_blocked_window_cannot_postpone_its_first_fresh_layout() {
    use super::{WindowEvent, dispatch};
    let mut view = Repaint {
        retry_count: 8,
        ..Default::default()
    };
    let start = Instant::now();
    view.timed_out(start, (egui::FullOutput::default(), true), None);
    assert_eq!(view.next, Some(start + Repaint::MAX_RETRY));
    let mut size = [480, 800];
    let mut scale = 1.;
    let retry = start + Duration::from_millis(1) + Repaint::RETRY;
    for (ms, width) in [(1, 500), (6, 510), (30, 520)] {
        let event = WindowEvent::Resized(tauri::PhysicalSize::new(width, 800));
        assert!(dispatch::update_viewport(
            false, &event, &mut size, &mut scale
        ));
        view.invalidate_layout();
        let now = start + Duration::from_millis(ms);
        view.request(now, true);
        assert_eq!(view.next, Some(now));
        assert!(view.wait_for_retry(now));
        assert_eq!(view.next, Some(retry));
    }
    assert!(!view.wait_for_retry(retry));
    assert_eq!(size, [520, 800]);
    let saved = view.pending.take().unwrap();
    assert!(saved.stale);
    let output = saved.refresh((egui::FullOutput::default(), false));
    view.timed_out(retry, output, None);
    assert_eq!(view.next, Some(retry + Repaint::RETRY));
    assert!(!view.pending.unwrap().stale);
}

#[test]
fn visible_exposure_and_input_shorten_only_extended_retries() {
    for check in [None, Some(false), Some(true)] {
        let mut view = Repaint::default();
        let start = Instant::now();
        view.timed_out(start, (egui::FullOutput::default(), true), None);
        let prior = view.pending.take().unwrap();
        view.timed_out(prior.retry_at, prior.output, prior.after_present);
        let wake = view.next;
        let event = prior.retry_at + Duration::from_millis(5);
        view.expose(event, false, true);
        assert_eq!(view.next, wake);
        let soon = event + Repaint::RETRY;
        if let Some(check_window) = check {
            if check_window {
                view.invalidate_layout();
            }
            view.request(event, check_window);
            assert_eq!(view.next, Some(if check_window { event } else { soon }));
        } else {
            view.expose(event, true, true);
            assert_eq!(view.next, Some(soon));
        }
        // A later OS paint must not postpone recovery or replace a DPI change.
        view.expose(event + Duration::from_millis(1), true, true);
        assert!(view.wait_for_retry(event));
        assert_eq!(view.next, Some(soon));
        assert!(!view.wait_for_retry(soon));
        let saved = view.pending.take().unwrap();
        assert_eq!(saved.stale, check == Some(true));
        assert_eq!(saved.after_present, check.map(|_| event));
        view.timed_out(soon, saved.output, saved.after_present);
        assert_eq!(view.next, Some(soon + Repaint::RETRY));
    }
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

#[test]
fn expired_masks_are_not_uploaded_when_a_stale_surface_recovers() {
    use egui::{Color32, ColorImage, FullOutput, TextureId, TextureOptions, epaint::ImageDelta};

    let mut view = Repaint::default();
    let mut frame = (FullOutput::default(), false);
    for n in 1..=32 {
        let mut current = FullOutput::default();
        let id = TextureId::Managed(n);
        let pixel = || ColorImage::filled([1, 1], Color32::WHITE);
        current.textures_delta.set.extend([
            (id, ImageDelta::full(pixel(), TextureOptions::LINEAR)),
            (
                id,
                ImageDelta::partial([0, 0], pixel(), TextureOptions::LINEAR),
            ),
        ]);
        if n > 1 {
            // The prior scale's icon may still be referenced by this pass.
            current.textures_delta.free.push(TextureId::Managed(n - 1));
        }
        view.timed_out(Instant::now(), frame, None);
        view.invalidate_layout();
        frame = view.pending.take().unwrap().refresh((current, false));
        let uploads = &frame.0.textures_delta.set;
        assert_eq!(uploads.len(), if n == 1 { 2 } else { 4 });
        assert_eq!(uploads[0].0, TextureId::Managed(n.saturating_sub(1).max(1)));
        assert_eq!(uploads.last().unwrap().0, id);
    }
    // No new uploads. The last old scale is now safe to discard too.
    view.timed_out(Instant::now(), frame, None);
    view.invalidate_layout();
    let retry = view.pending.take().unwrap();
    let (out, _) = retry.refresh((FullOutput::default(), false));
    let delta = out.textures_delta;
    assert_eq!(delta.set.len(), 2);
    assert!(
        delta
            .set
            .iter()
            .all(|(id, _)| *id == TextureId::Managed(32))
    );
    assert_eq!(
        delta.free,
        (1..32).map(TextureId::Managed).collect::<Vec<_>>()
    );
}

#[cfg(feature = "demo")]
#[test]
fn launch_appearance_initializes_the_font_atlas_once() {
    use super::{Gallery, Input};
    use std::sync::Arc;
    for (dark, system, fixed, expected) in [
        (false, Some(tauri::Theme::Dark), false, true),
        (true, Some(tauri::Theme::Light), false, true),
        (false, Some(tauri::Theme::Light), false, false),
        (true, Some(tauri::Theme::Dark), false, true),
        (false, Some(tauri::Theme::Dark), true, false),
        (true, Some(tauri::Theme::Light), true, true),
        (false, None, false, false),
        (true, None, false, true),
    ] {
        let ctx = egui::Context::default();
        let mut gallery = Gallery::new(&ctx, dark);
        let mut demo = crate::demo::Demo::new(0, dark, false);
        if fixed {
            demo.fixed_theme();
        }
        demo.native_launch();
        gallery.demo = Some(demo);
        let mut input = Input::for_window(system);
        let mut atlas = None;
        let mut builds = 0;
        for tick in 0..3 {
            let raw = input.take([420, 840], 1., tick as f64 / 60.);
            if tick == 0 {
                gallery
                    .demo
                    .as_ref()
                    .unwrap()
                    .prime_font_coverage(&ctx, raw.system_theme);
            }
            let _ = ctx.run(raw, |ctx| {
                let current = ctx.fonts(|fonts| fonts.texture_atlas());
                if atlas
                    .as_ref()
                    .is_none_or(|previous| !Arc::ptr_eq(previous, &current))
                {
                    builds += 1;
                }
                atlas = Some(current);
                gallery.show(ctx);
            });
            assert_eq!(ctx.style().visuals.dark_mode, expected);
        }
        assert_eq!(builds, 1, "dark={dark} system={system:?} fixed={fixed}");
    }
}
