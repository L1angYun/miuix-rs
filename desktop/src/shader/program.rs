// SPDX-License-Identifier: GPL-3.0-only

use super::ShaderError::{self, Source};
use std::sync::Arc;
use wgpu::naga::{
    self, AddressSpace, ArraySize, ImageClass, ImageDimension, Module, ScalarKind, TypeInner,
    valid::{Capabilities, ValidationFlags, Validator},
};

pub(super) struct Field {
    pub name: String,
    pub kind: ScalarKind,
    pub offset: usize,
    pub width: usize,
    pub count: usize,
    pub stride: usize,
}

pub(super) struct Program {
    pub source: Arc<str>,
    pub fields: Vec<Field>,
    pub size: usize,
    pub uniforms: Vec<(u32, std::ops::Range<usize>)>,
    pub sampler: Option<u32>,
    pub textures: Vec<(String, u32)>,
}

impl Program {
    pub fn parse(source: &str) -> Result<Self, ShaderError> {
        let source = format!("{source}\n{}", include_str!("brush.wgsl"));
        let module =
            naga::front::wgsl::parse_str(&source).map_err(|e| Source(e.emit_to_string(&source)))?;
        Validator::new(ValidationFlags::all(), Capabilities::empty())
            .validate(&module)
            .map_err(|e| Source(e.emit_to_string(&source)))?;
        if module.entry_points.len() != 2 || !module.overrides.is_empty() {
            return Err(Source(
                "provide shade without entry points or overrides".into(),
            ));
        }
        let mut program = Self {
            source: source.into(),
            fields: Vec::new(),
            size: 0,
            uniforms: Vec::new(),
            sampler: None,
            textures: Vec::new(),
        };
        let mut used = [false; 31];
        for (_, var) in module.global_variables.iter() {
            let name = var.name.as_deref().unwrap_or_default();
            if name == "miuix_rt_draw" || var.space == AddressSpace::Private {
                continue;
            }
            let binding = var
                .binding
                .as_ref()
                .filter(|b| b.group == 0 && b.binding < 31)
                .ok_or_else(|| Source(format!("{name} needs group 0, binding 0..30")))?
                .binding;
            if std::mem::replace(&mut used[binding as usize], true) {
                return Err(Source(format!("duplicate binding {binding}")));
            }
            let ty = &module.types[var.ty].inner;
            if var.space == AddressSpace::Uniform {
                let bytes = ty.size(module.to_ctx()) as usize;
                if bytes == 0 || bytes > 16384 || program.uniforms.len() >= 11 {
                    return Err(Source(format!("uniform limit exceeded by {name}")));
                }
                let start = program.size;
                program.size += bytes.next_multiple_of(16);
                program.uniforms.push((binding, start..program.size));
                if let TypeInner::Struct { members, .. } = ty {
                    for m in members {
                        let field_name = m.name.as_deref().unwrap_or_default();
                        program.fields.push(field(
                            &module,
                            field_name,
                            &module.types[m.ty].inner,
                            start + m.offset as usize,
                        )?);
                    }
                } else {
                    program.fields.push(field(&module, name, ty, start)?);
                }
                continue;
            }
            match ty {
                TypeInner::Sampler { comparison: false } if program.sampler.is_none() => {
                    program.sampler = Some(binding);
                }
                TypeInner::Image {
                    dim: ImageDimension::D2,
                    arrayed: false,
                    class:
                        ImageClass::Sampled {
                            kind: ScalarKind::Float,
                            multi: false,
                        },
                } if program.textures.len() < 16 => {
                    program.textures.push((name.to_owned(), binding));
                }
                _ => {
                    return Err(Source(format!(
                        "unsupported resource or exceeded limit: {name}"
                    )));
                }
            }
        }
        let mut names = std::collections::HashSet::new();
        for f in &program.fields {
            if !names.insert(&f.name) {
                return Err(Source(format!("ambiguous uniform {}", f.name)));
            }
        }
        Ok(program)
    }
}

// Naga has resolved explicit @align/@size, array strides and vec3 padding.
fn field(module: &Module, name: &str, ty: &TypeInner, offset: usize) -> Result<Field, ShaderError> {
    let (ty, count, stride) = match ty {
        TypeInner::Array {
            base,
            size: ArraySize::Constant(n),
            stride,
        } => (
            &module.types[*base].inner,
            n.get() as usize,
            *stride as usize,
        ),
        ty => (ty, 1, 0),
    };
    let (scalar, width) = match ty {
        TypeInner::Scalar(s) => (s, 1),
        TypeInner::Vector { scalar, size } => (scalar, *size as usize),
        _ => return Err(Source(format!("unsupported uniform {name}"))),
    };
    if scalar.width != 4 || !matches!(scalar.kind, ScalarKind::Float | ScalarKind::Sint) {
        return Err(Source(format!("{name} requires f32 or i32 components")));
    }
    Ok(Field {
        name: name.to_owned(),
        kind: scalar.kind,
        offset,
        width,
        count,
        stride,
    })
}
