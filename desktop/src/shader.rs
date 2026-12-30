// SPDX-License-Identifier: GPL-3.0-only

//! Runtime WGSL brushes for [crate::NativeWindow], including SDK-only builds.
//!
//! Supply trusted WGSL defining `fn shade(uv: vec2f) -> vec4f`. Coordinates run
//! from (0, 0) at the top left to (1, 1) at the bottom right of the **original**
//! rectangle. Inputs, colors and output are premultiplied sRGB, as in egui.
//! Declare resources in group 0 at distinct bindings 0 through 30. The host
//! reserves binding 31 and names prefixed with `miuix_rt_`.
//!
//! * Up to 11 uniform bindings of at most 16 KiB each, initialized to zero.
//!   Use standalone variables or structs with unique field names. Values may be f32,
//!   i32, their 2–4 component vectors or fixed-size WGSL uniform arrays
//!   (e.g. `array<vec4f, 6>`). Address fields by name, without a struct prefix.
//! * Up to 16 named `texture_2d<f32>` inputs and one optional linear,
//!   clamp-to-edge `sampler`. Every declared texture requires a binding.
//!
//! `RuntimeShader::new` validates the source without a GPU. Actual pipeline
//! creation on the host device is deferred until the first visible paint.
//! For a recorded layer, see [BackdropInput] and [RuntimeShader::with_backdrop].
//!
//! ```
//! use miuix_tauri::{RuntimeShader, ShaderError, egui};
//! fn draw(ui: &egui::Ui) -> Result<(), ShaderError> {
//!     let mut shader = RuntimeShader::new("
//!         struct Style { tint: vec4f }
//!         @group(0) @binding(0) var<uniform> s: Style;
//!         fn shade(uv: vec2f) -> vec4f { return s.tint * uv.x; }
//!     ")?;
//!     shader.set_color("tint", egui::Color32::LIGHT_BLUE)?;
//!     shader.as_brush()?.paint(ui.painter(), ui.max_rect())
//! }
//! ```

use egui::{Color32, ColorImage, Painter, Rect};
use std::{fmt, sync::Arc};
use wgpu::naga::ScalarKind;

mod backdrop;
mod pipeline;
mod program;
mod render;
#[cfg(test)]
mod tests;

pub use backdrop::{BackdropBrush, BackdropInput};
use program::Program;
pub(crate) use render::Target;

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ShaderError {
    /// WGSL syntax, validation or resource layout error.
    Source(String),
    /// Unknown field, incorrect component type or incorrect length.
    Uniform(String),
    /// Unknown or missing texture, malformed image or unsupported dimensions.
    Input(String),
    /// No active native renderer associated with this painter.
    Unavailable,
    /// The native backend rejected a shader or GPU resource.
    Backend(String),
}

impl fmt::Display for ShaderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Source(s) => write!(f, "Invalid brush WGSL: {s}"),
            Self::Uniform(s) => write!(f, "Invalid shader uniform: {s}"),
            Self::Input(s) => write!(f, "Invalid shader input: {s}"),
            Self::Unavailable => f.write_str("A live Miuix native renderer is required"),
            Self::Backend(s) => write!(f, "GPU brush error: {s}"),
        }
    }
}
impl std::error::Error for ShaderError {}

/// Mutable values and child bindings for a validated shader program.
#[derive(Clone)]
pub struct RuntimeShader(Snapshot);

/// An immutable, reusable snapshot of a program, its uniforms and child inputs.
#[derive(Clone)]
pub struct ShaderBrush(Arc<Snapshot>);

#[derive(Clone)]
struct Snapshot {
    program: Arc<Program>,
    bytes: Vec<u8>,
    inputs: Vec<Option<Input>>,
    depth: usize,
    max_input_side: u32,
}

#[derive(Clone)]
enum Input {
    Image(Arc<ColorImage>),
    Backdrop(Arc<dyn backdrop::CapturedView>),
    Brush(ShaderBrush, [u32; 2]),
}

fn valid_image(image: &ColorImage) -> bool {
    let [w, h] = image.size;
    w != 0
        && h != 0
        && w.max(h) <= u32::MAX as usize
        && w.checked_mul(h) == Some(image.pixels.len())
}

impl RuntimeShader {
    pub fn new(wgsl: &str) -> Result<Self, ShaderError> {
        let program = Program::parse(wgsl)?;
        Ok(Self(Snapshot {
            bytes: vec![0; program.size],
            inputs: vec![None; program.textures.len()],
            depth: 0,
            max_input_side: 0,
            program: Arc::new(program),
        }))
    }

    pub fn is_supported(ctx: &egui::Context) -> bool {
        Target::current(ctx).is_some()
    }

    /// Accepts a scalar as `[value]`, a vector or a flattened array.
    pub fn set_float(&mut self, name: &str, values: impl AsRef<[f32]>) -> Result<(), ShaderError> {
        self.write(name, ScalarKind::Float, values.as_ref(), f32::to_le_bytes)
    }

    /// Accepts signed 32-bit values without converting them to floats.
    pub fn set_int(&mut self, name: &str, values: impl AsRef<[i32]>) -> Result<(), ShaderError> {
        self.write(name, ScalarKind::Sint, values.as_ref(), i32::to_le_bytes)
    }

    /// Sets a premultiplied sRGB vec4f. Use [Self::set_float] for arrays.
    pub fn set_color(&mut self, name: &str, color: Color32) -> Result<(), ShaderError> {
        // A one-element array of vec4f has the same component count and
        // scalar type as a single color. Only arrays carry a stride.
        if self
            .0
            .program
            .fields
            .iter()
            .any(|f| f.stride != 0 && f.name == name)
        {
            return Err(ShaderError::Uniform(format!(
                "{name} is an array, set_color requires a vec4f"
            )));
        }
        self.set_float(name, color.to_array().map(|v| f32::from(v) / 255.))
    }

    fn write<T: Copy>(
        &mut self,
        name: &str,
        kind: ScalarKind,
        values: &[T],
        encode: impl Fn(T) -> [u8; 4],
    ) -> Result<(), ShaderError> {
        let field = self
            .0
            .program
            .fields
            .iter()
            .find(|f| f.name == name)
            .ok_or_else(|| ShaderError::Uniform(format!("unknown field {name}")))?;
        if field.kind != kind || field.count * field.width != values.len() {
            return Err(ShaderError::Uniform(format!(
                "{name} expects {} {:?} components",
                field.count * field.width,
                field.kind
            )));
        }
        for (i, &value) in values.iter().enumerate() {
            let offset = field.offset + (i / field.width) * field.stride + (i % field.width) * 4;
            self.0.bytes[offset..offset + 4].copy_from_slice(&encode(value));
        }
        Ok(())
    }

    /// Binds application-owned pixels. Pass the same Arc to reuse a cached upload.
    pub fn set_image(
        &mut self,
        name: &str,
        image: impl Into<Arc<ColorImage>>,
    ) -> Result<(), ShaderError> {
        let image = image.into();
        if !valid_image(&image) {
            return Err(ShaderError::Input(format!("malformed image for {name}")));
        }
        self.bind(name, Input::Image(image))
    }

    /// Rasterize an immutable child into a transparent RGBA8 texture of the
    /// requested physical pixel size, using the same encoder as the parent.
    /// Up to 16 nested child levels are supported.
    pub fn set_input_shader(
        &mut self,
        name: &str,
        brush: &ShaderBrush,
        size: [u32; 2],
    ) -> Result<(), ShaderError> {
        if size.contains(&0) {
            return Err(ShaderError::Input(format!("empty texture for {name}")));
        }
        if brush.0.depth >= 16 {
            return Err(ShaderError::Input("more than 16 child levels".into()));
        }
        self.bind(name, Input::Brush(brush.clone(), size))
    }

    fn bind(&mut self, name: &str, input: Input) -> Result<(), ShaderError> {
        let index = self
            .0
            .program
            .textures
            .iter()
            .position(|(n, _)| n == name)
            .ok_or_else(|| ShaderError::Input(format!("unknown texture {name}")))?;
        self.0.inputs[index] = Some(input);
        Ok(())
    }

    /// Subsequent field edits or image replacements never affect this snapshot.
    pub fn as_brush(&self) -> Result<ShaderBrush, ShaderError> {
        self.clone().into_brush()
    }

    // Per-pass backdrop bindings already own a private copy of the uniforms.
    fn into_brush(self) -> Result<ShaderBrush, ShaderError> {
        if let Some(i) = self.0.inputs.iter().position(Option::is_none) {
            return Err(ShaderError::Input(format!(
                "missing {}",
                self.0.program.textures[i].0
            )));
        }
        let mut snapshot = self.0;
        // Carry the full input tree's requirement into each immutable snapshot.
        // The renderer and its limit may change between construction and paint.
        for input in snapshot.inputs.iter().flatten() {
            let side = match input {
                Input::Image(image) => image.width().max(image.height()) as u32,
                Input::Backdrop(capture) => capture.max_side(),
                Input::Brush(child, [w, h]) => {
                    snapshot.depth = snapshot.depth.max(child.0.depth + 1);
                    child.0.max_input_side.max(*w).max(*h)
                }
            };
            snapshot.max_input_side = snapshot.max_input_side.max(side);
        }
        Ok(ShaderBrush(Arc::new(snapshot)))
    }
}

impl ShaderBrush {
    /// Paint during the native UI callback. Hidden or empty regions are skipped.
    /// Validation and device errors are returned before adding the draw.
    pub fn paint(&self, painter: &Painter, rect: Rect) -> Result<(), ShaderError> {
        self.paint_in(painter, rect, painter.ctx().screen_rect())
    }

    fn paint_in(&self, painter: &Painter, rect: Rect, screen: Rect) -> Result<(), ShaderError> {
        if !rect.is_finite() {
            return Err(ShaderError::Input("non-finite rectangle".into()));
        }
        // The renderer rounds its viewport and scissor to physical pixels.
        // A fractional scissor must not resize or translate a shader's UVs.
        // egui transforms callback rectangles and scissors after recording.
        // Clip in the painter's coordinate system to preserve the original UVs.
        let local_screen = painter
            .ctx()
            .layer_transform_from_global(painter.layer_id())
            .map_or(screen, |inverse| inverse * screen);
        let visible = rect.intersect(local_screen);
        if !visible.intersect(painter.clip_rect()).is_positive()
            || !painter.is_visible()
            || painter.opacity() <= 0.
        {
            return Ok(());
        }
        let target = Target::current(painter.ctx()).ok_or(ShaderError::Unavailable)?;
        let offset = (visible.min - rect.min) / rect.size();
        let scale = visible.size() / rect.size();
        target.paint(
            painter,
            visible,
            self,
            [offset.x, offset.y, scale.x, scale.y],
        )
    }
}
