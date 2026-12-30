// SPDX-License-Identifier: GPL-3.0-only

//! Run `cargo run --locked --example variable_symbol` without a window or GPU.
//! The regular SVG goes to stdout and measured mask coverage goes to stderr.

use miuix::{
    Icon,
    egui::{
        self, Color32,
        epaint::{ImageData, Primitive},
    },
    symbols::{SymbolError, SymbolMetrics, SymbolWeights, VariableSymbol},
};

fn main() -> Result<(), SymbolError> {
    // One closed triangle in an 8 × 8 design box, positive Y pointing up.
    // Regular points: (4, 7), (6, 1), (2, 1). At minimum weight the base
    // narrows by one unit on each side. At maximum it widens by one instead.
    let mut peak = VariableSymbol::from_encoded_with_metrics(
        "Peak",
        "L+kg^(n9zQ&!!!+!d!!!:.#P!!!",
        SymbolMetrics {
            advance_width: 8,
            ascent: 8,
            descent: 0,
            ..Default::default()
        },
    )?;
    peak.default_color = Some(Color32::from_rgb(32, 104, 255));

    let ctx = egui::Context::default();
    let thin = coverage(&ctx, &peak, SymbolWeights::MIN);
    let thick = coverage(&ctx, &peak, SymbolWeights::MAX);
    // Triangle areas are 2 × 6 / 2 and 6 × 6 / 2 in a 64-unit box.
    assert!((thin - 6. / 64.).abs() < 0.01);
    assert!((thick - 18. / 64.).abs() < 0.01);
    eprintln!("Mask coverage {thin:.4} -> {thick:.4}");
    println!("{}", peak.to_image_vector(SymbolWeights::REGULAR).to_svg());
    Ok(())
}

fn coverage(ctx: &egui::Context, symbol: &VariableSymbol, weight: f32) -> f32 {
    let output = ctx.run(Default::default(), |ctx| {
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ctx, |ui| {
                ui.add(
                    Icon::from_variable(symbol)
                        .size(32.)
                        .weight(weight)
                        .tint(None),
                );
            });
    });
    // Follow the actual draw's texture ID. The font atlas can also be uploaded.
    let draws = ctx.tessellate(output.shapes, output.pixels_per_point);
    let id = draws
        .iter()
        .find_map(|draw| match &draw.primitive {
            Primitive::Mesh(mesh)
                if !mesh.indices.is_empty()
                    && draw.clip_rect.intersects(mesh.calc_bounds())
                    && mesh
                        .vertices
                        .iter()
                        .all(|v| Some(v.color) == symbol.default_color) =>
            {
                Some(mesh.texture_id)
            }
            _ => None,
        })
        .expect("visible tinted icon mesh");
    // Each weight is drawn for the first time, so both masks are new uploads.
    let (_, upload) = output
        .textures_delta
        .set
        .iter()
        .find(|(key, _)| *key == id)
        .expect("icon texture upload");
    let ImageData::Color(mask) = &upload.image;
    let alpha: f32 = mask.pixels.iter().map(|p| f32::from(p.a())).sum();
    alpha / (255. * mask.pixels.len() as f32)
}
