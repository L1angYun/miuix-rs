// SPDX-License-Identifier: GPL-3.0-only

use super::{Duration, Instant, Repaint};

#[test]
fn deadlines_start_at_render_and_an_idle_view_can_sleep() {
    let mut view = Repaint::default();
    let start = Instant::now();
    let period = Duration::from_millis(20);
    view.presented(start, period, false);
    assert_eq!(view.next, Some(start + period));
    // A frame that took longer than its interval is due immediately.
    let finished = start + period + Duration::from_millis(1);
    assert!(view.next.unwrap() < finished);
    view.presented(finished, Duration::ZERO, false);
    assert_eq!(view.next, Some(finished));
    view.presented(finished, Duration::MAX, false);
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
    view.timed_out(timeout, (out, true));
    let retry = timeout + Duration::from_millis(33);
    for ms in [1, 12, 32] {
        view.request(timeout + Duration::from_millis(ms), false);
        assert_eq!(view.next, Some(retry));
    }
    assert!(!view.wait_for_retry(retry));
    let (out, popup) = view.pending.take().unwrap().output;
    assert!(popup);
    assert_eq!(out.textures_delta.free, [texture]);
    // Even idle saved output needs a fresh pass for any queued input.
    view.presented(retry, Duration::MAX, true);
    assert_eq!(view.next, Some(retry));
    view.presented(retry, Duration::MAX, false);
    assert_eq!(view.next, None);
}

#[test]
fn window_checks_run_during_backoff_without_reacquiring_the_surface() {
    let mut view = Repaint::default();
    let timeout = Instant::now();
    view.timed_out(timeout, (egui::FullOutput::default(), false));
    let check = timeout + Duration::from_millis(5);
    view.request(check, true);
    assert_eq!(view.next, Some(check));
    // After processing focus or a vetoed close, observe the original deadline.
    assert!(view.wait_for_retry(check));
    let retry = timeout + Duration::from_millis(33);
    assert_eq!(view.next, Some(retry));
    assert!(!view.wait_for_retry(retry));
    let frame = view.pending.take().unwrap().output;
    let second_timeout = retry + Duration::from_millis(7);
    view.timed_out(second_timeout, frame);
    assert_eq!(view.next, Some(second_timeout + Duration::from_millis(33)));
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
    view.timed_out(now, (previous, true));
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
