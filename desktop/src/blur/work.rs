// SPDX-License-Identifier: GPL-3.0-only

//! Benchmark instrumentation for the blur targets and encoded filter draws.
//! The normal renderer specializes the recorder to `()` at compile time.

use super::{Blur, LayerFilters};

#[derive(Clone, Copy)]
pub(in crate::gpu) enum Filter {
    Shared,
    Screen,
    // The same fixed-radius levels serve navigation, inset and masked layers.
    Fixed,
    Progressive,
}

pub(in crate::gpu) trait Recorder {
    fn draw(&mut self, filter: Filter, extent: [u32; 2]);
    fn upload(&mut self, _jobs: &[egui::ClippedPrimitive]) {}
    fn scene(&mut self, _prefix: usize, _reused: Option<usize>) {}
}

impl Recorder for () {
    #[inline]
    fn draw(&mut self, _: Filter, _: [u32; 2]) {}
}

pub(super) fn pixels([width, height]: [u32; 2]) -> u64 {
    u64::from(width) * u64::from(height)
}

#[derive(Default)]
struct Draws {
    count: u64,
    pixels: u64,
}

#[derive(Default)]
pub(in crate::gpu) struct Counts {
    texture_pixels: u64,
    mesh_jobs: u64,
    mesh_vertices: u64,
    mesh_indices: u64,
    scene_requests: u64,
    scene_resumes: u64,
    scene_prefix_jobs: u64,
    scene_reused_jobs: u64,
    shared: Draws,
    screen: Draws,
    fixed: Draws,
    progressive: Draws,
}

impl Recorder for Counts {
    // Mirror egui-wgpu's update_buffers totals. A mesh is uploaded once,
    // even when its scissor is empty or multiple passes reuse its prefix.
    fn upload(&mut self, jobs: &[egui::ClippedPrimitive]) {
        for job in jobs {
            if let egui::epaint::Primitive::Mesh(mesh) = &job.primitive {
                self.mesh_jobs += 1;
                self.mesh_vertices += mesh.vertices.len() as u64;
                self.mesh_indices += mesh.indices.len() as u64;
            }
        }
    }

    // Draw-list lengths, before the GPU-specific clip and batching decisions.
    // Do not traverse meshes or read any textures to compute these counters.
    fn scene(&mut self, prefix: usize, reused: Option<usize>) {
        self.scene_requests += 1;
        self.scene_resumes += u64::from(reused.is_some());
        self.scene_prefix_jobs += prefix as u64;
        self.scene_reused_jobs += reused.unwrap_or_default() as u64;
    }

    fn draw(&mut self, filter: Filter, extent: [u32; 2]) {
        let draws = match filter {
            Filter::Shared => &mut self.shared,
            Filter::Screen => &mut self.screen,
            Filter::Fixed => &mut self.fixed,
            Filter::Progressive => &mut self.progressive,
        };
        draws.count += 1;
        draws.pixels += pixels(extent);
    }
}

impl Counts {
    /// Inspect the live blur attachments after the fence. The scene and
    /// source are views of one texture, as are sampled navigation groups.
    /// The final output, egui atlas and independent About fields are excluded.
    pub fn snapshot(&mut self, blur: Option<&Blur>) {
        let Some(t) = blur.and_then(|blur| blur.targets.as_ref()) else {
            self.texture_pixels = 0;
            return;
        };
        let screen = pixels(t.size);
        let mut total = screen * (1 + t.groups.len() as u64 + u64::from(t.scratch.is_some()));
        if t.shared.is_some() {
            total += 2 * pixels(t.size.map(|n| n.div_ceil(2)));
        }
        for layer in &t.layers {
            total += pixels(layer.size);
            if layer.mask.is_some() {
                total += screen;
            }
            total += match &layer.passes {
                LayerFilters::Screen(_) => 0,
                LayerFilters::Foreground(levels) => levels.image_pixels(),
                LayerFilters::Progressive(levels) => levels.image_pixels(),
            };
        }
        self.texture_pixels = total;
    }

    pub fn fields(&self) -> [(&'static str, u64); 16] {
        [
            ("blur_texture_pixels", self.texture_pixels),
            ("shared_draws", self.shared.count),
            ("shared_pixels", self.shared.pixels),
            ("screen_draws", self.screen.count),
            ("screen_pixels", self.screen.pixels),
            ("fixed_draws", self.fixed.count),
            ("fixed_pixels", self.fixed.pixels),
            ("progressive_draws", self.progressive.count),
            ("progressive_pixels", self.progressive.pixels),
            ("scene_requests", self.scene_requests),
            ("scene_resumes", self.scene_resumes),
            ("scene_prefix_jobs", self.scene_prefix_jobs),
            ("scene_reused_jobs", self.scene_reused_jobs),
            ("mesh_jobs", self.mesh_jobs),
            ("mesh_vertices", self.mesh_vertices),
            ("mesh_indices", self.mesh_indices),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gpu::{Gpu, Result};
    use egui::{Color32, Pos2, Rect, pos2, vec2};

    #[test]
    fn one_mesh_upload_counts_both_quads_regardless_of_capture_replays() {
        let mut mesh = egui::Mesh::default();
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(10., 20.));
        mesh.add_colored_rect(rect, Color32::WHITE);
        mesh.add_colored_rect(rect, Color32::BLACK);
        let mut counts = Counts::default();
        counts.upload(&[egui::ClippedPrimitive {
            clip_rect: Rect::ZERO,
            primitive: egui::epaint::Primitive::Mesh(mesh),
        }]);
        counts.scene(1, None);
        counts.scene(1, Some(1));
        assert_eq!(
            &counts.fields()[13..],
            &[("mesh_jobs", 1), ("mesh_vertices", 8), ("mesh_indices", 12)]
        );
    }

    #[test]
    fn scissors_count_each_draw_in_its_own_filter() {
        let mut counts = Counts::default();
        counts.scene(12, None);
        counts.scene(14, Some(12));
        counts.scene(14, Some(14));
        counts.scene(9, None);
        counts.draw(Filter::Shared, [3, 5]);
        counts.draw(Filter::Shared, [3, 7]);
        counts.draw(Filter::Screen, [12, 5]);
        counts.draw(Filter::Fixed, [8, 10]);
        counts.draw(Filter::Progressive, [65536, 65536]);
        assert_eq!(
            counts.fields().map(|(_, n)| n),
            [
                0,
                2,
                36,
                1,
                60,
                1,
                80,
                1,
                1_u64 << 32,
                4,
                2,
                49,
                26,
                0,
                0,
                0
            ]
        );
    }

    #[test]
    #[ignore = "requires a wgpu adapter"]
    fn shared_targets_count_odd_extents_once_and_release_on_plain_frames() -> Result<()> {
        let mut gpu = pollster::block_on(Gpu::new(None))?;
        let size = [101, 203];
        let output = super::super::target_texture(
            &gpu.device,
            "Benchmark counter test",
            size,
            wgpu::TextureFormat::Rgba8Unorm,
        );
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(101., 203.));
        for glass in [true, true, false] {
            let frame = ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| {
                    if glass {
                        ctx.layer_painter(egui::LayerId::background()).image(
                            super::super::BACKDROP,
                            screen,
                            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                            Color32::WHITE,
                        );
                    }
                },
            );
            let mut counts = Counts::default();
            gpu.paint_with(&output, size, &ctx, frame, &mut counts);
            gpu.device.poll(wgpu::PollType::Wait)?;
            counts.snapshot(gpu.blur.as_ref());
            if glass {
                assert_eq!(counts.texture_pixels, 101 * 203 + 2 * 51 * 102);
                assert_eq!(counts.shared.count, 2);
                assert_eq!(counts.shared.pixels, 2 * 51 * 102);
            } else {
                assert_eq!(counts.fields().map(|(_, n)| n), [0; 16]);
            }
        }
        Ok(())
    }
}
