// SPDX-License-Identifier: GPL-3.0-only
// Scoped acquisition adapted from RuntimeShaderCache.kt (Apache-2.0).

use super::Target;
use crate::{RuntimeShader, ShaderError};
use egui::Ui;
use miuix::{LocalRuntimeShaderCache, RenderDevice};
use std::sync::Arc;

type Programs = LocalRuntimeShaderCache<Arc<str>, RuntimeShader>;

impl RuntimeShader {
    /// Obtain a validated WGSL program inside the native UI callback.
    /// Resolves the nearest `LocalRuntimeShaderCache<Arc<str>, RuntimeShader>`
    /// on each call. Without a provider, viewports of one egui context share
    /// its 16-entry default. The full source is the key. Pass an `Arc<str>`
    /// to avoid allocating a new key each frame.
    ///
    /// Each caller gets independent uniforms and texture bindings. GPU
    /// pipelines remain shared by device, source and output format. Share
    /// a provider only across contexts using one device. Its next lookup
    /// on a replacement device drops the previous generation's entries.
    /// A busy cache falls back to direct validation without waiting for
    /// the lock. With no live native target this returns
    /// [ShaderError::Unavailable]. Use [Self::new] before installation.
    ///
    /// ```
    /// use miuix_tauri::{RuntimeShader, ShaderError, egui, miuix::LocalRuntimeShaderCache};
    /// use std::sync::Arc;
    /// type Programs = LocalRuntimeShaderCache<Arc<str>, RuntimeShader>;
    /// // Keep one Programs::default() in the pane's application state.
    /// fn preview(ui: &mut egui::Ui, pane: &Programs, source: &Arc<str>) -> Result<(), ShaderError> {
    ///     pane.scope(ui, |ui| {
    ///         let mut shader = RuntimeShader::cached(ui, source.clone())?;
    ///         shader.set_color("tint", egui::Color32::LIGHT_BLUE)?;
    ///         shader.as_brush()?.paint(ui.painter(), ui.max_rect())
    ///     }).inner
    /// }
    /// ```
    pub fn cached(ui: &Ui, wgsl: impl Into<Arc<str>>) -> Result<Self, ShaderError> {
        let source = wgsl.into();
        let target = Target::current(ui.ctx()).ok_or(ShaderError::Unavailable)?;
        let device = target
            .generation
            .upgrade()
            .ok_or(ShaderError::Unavailable)?;
        obtain(ui, &device, source)
    }
}

fn obtain(
    ui: &Ui,
    device: &Arc<RenderDevice>,
    source: Arc<str>,
) -> Result<RuntimeShader, ShaderError> {
    let local = Programs::of(ui);
    let shader = if let Some(mut cache) = local.try_lock() {
        cache
            .get_or_try_compile(device, source, |text| RuntimeShader::new(text))?
            .ok_or(ShaderError::Unavailable)?
            .clone()
    } else {
        RuntimeShader::new(&source)?
    };
    // Validate the context again after parsing, outside the provider lock.
    // A replacement can have the same capabilities as the previous device.
    device
        .is_installed(ui.ctx())
        .then_some(shader)
        .ok_or(ShaderError::Unavailable)
}

#[cfg(test)]
mod tests;
