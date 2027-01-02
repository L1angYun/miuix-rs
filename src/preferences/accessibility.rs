// SPDX-License-Identifier: GPL-3.0-only
// AccessKit semantics for preference labels, embedded controls and sliders.

use crate::controls::SliderScale;
use egui::{
    Context, Id, Rect, Response, Ui,
    accesskit::{Action, ActionData, Affine, Node, Orientation, Role, Toggled},
};

#[cfg(test)]
mod tests;

fn enabled(ctx: &Context) -> bool {
    ctx.viewport(|v| v.this_pass.accesskit_state.is_some())
}

// The egui root already scales points to device pixels. A layer transform
// also moves the editor's native TextRun children. Query it before taking
// the node builder's context lock.
fn transform(response: &Response) -> Option<Affine> {
    let t = response.ctx.layer_transform_to_global(response.layer_id)?;
    let s = f64::from(t.scaling);
    Some(Affine::new([
        s,
        0.,
        0.,
        s,
        t.translation.x.into(),
        t.translation.y.into(),
    ]))
}

fn caption<'a>(title: &'a str, summary: Option<&'a str>) -> (&'a str, Option<&'a str>) {
    if title.is_empty() {
        (summary.unwrap_or_default(), None)
    } else {
        (title, summary.filter(|s| !s.is_empty() && *s != title))
    }
}

pub(crate) fn editor(
    response: &Response,
    bounds: Rect,
    title: &str,
    placeholder: &str,
    read_only: bool,
) {
    let ctx = &response.ctx;
    if !enabled(ctx) {
        return;
    }
    let transform = transform(response);
    let focused = response.has_focus();
    // Keep TextEdit's role, masked value and active selection, including
    // when the only output event in this pass was a selection change.
    ctx.accesskit_node_builder(response.id, |node| {
        node.set_label(if title.is_empty() { placeholder } else { title });
        if title.is_empty() || placeholder.is_empty() || placeholder == title {
            node.clear_placeholder();
        } else {
            node.set_placeholder(placeholder);
        }
        // The tappable title and padding focus this editor. A trailing
        // visibility action remains a separate control outside these bounds.
        node.set_bounds(egui::accesskit::Rect::new(
            bounds.left().into(),
            bounds.top().into(),
            bounds.right().into(),
            bounds.bottom().into(),
        ));
        if let Some(transform) = transform {
            node.set_transform(transform);
        }
        if read_only {
            node.set_read_only();
        }
        if !focused {
            node.clear_text_selection();
        }
        if response.enabled() {
            node.add_action(Action::Click);
            node.add_action(Action::Focus);
            node.add_action(Action::SetTextSelection);
            if !read_only {
                node.add_action(Action::SetValue);
                node.add_action(Action::ReplaceSelectedText);
            }
        } else {
            node.set_disabled();
            node.clear_actions();
        }
    });
}

pub(super) fn switch(
    response: &Response,
    control: Id,
    title: &str,
    summary: Option<&str>,
    checked: bool,
) {
    let ctx = &response.ctx;
    if !enabled(ctx) {
        return;
    }
    let transform = transform(response);
    let (label, description) = caption(title, summary);
    // The row and its draggable switch are independent focus targets. A
    // row click occurs after the embedded control wrote its WidgetInfo.
    for id in [response.id, control] {
        ctx.accesskit_node_builder(id, |node| {
            node.set_role(Role::Switch);
            node.set_label(label);
            if let Some(description) = description {
                node.set_description(description);
            }
            node.set_toggled(if checked {
                Toggled::True
            } else {
                Toggled::False
            });
            if let Some(transform) = transform {
                node.set_transform(transform);
            }
            if !response.enabled() {
                node.set_disabled();
                node.clear_actions();
            }
        });
    }
}

pub(super) fn track_label(ctx: &Context, id: Id, (title, summary): (&str, Option<&str>)) {
    let (label, description) = caption(title, summary);
    if label.is_empty() {
        return;
    }
    // RangeSlider's layout ID has no accessible node. Name its existing
    // thumb nodes without creating an additional, inert track.
    let Some(range) = ctx.viewport(|v| {
        let tree = v.this_pass.accesskit_state.as_ref()?;
        if tree.nodes.contains_key(&id.with(0_usize)) {
            Some(true)
        } else {
            tree.nodes.contains_key(&id).then_some(false)
        }
    }) else {
        return;
    };
    let apply = |node: &mut Node| {
        if let Some(thumb) = node.label().filter(|s| !s.is_empty()) {
            node.set_label(format!("{label}, {thumb}"));
        } else {
            node.set_label(label);
        }
        if let Some(description) = description {
            node.set_description(description);
        }
    };
    if range {
        for index in 0_usize..2 {
            ctx.accesskit_node_builder(id.with(index), apply);
        }
    } else {
        ctx.accesskit_node_builder(id, apply);
    }
}

/// Match Slider.kt setProgress. Input arrives in value units, independently
/// of RTL, visual reversal, pointer magnets and keyboard focus.
pub(crate) fn slider_action(
    ui: &Ui,
    response: &Response,
    scale: SliderScale,
    value: f32,
    limits: [f32; 2],
) -> Option<f32> {
    if !ui
        .ctx()
        .viewport(|v| v.this_pass.accesskit_state.is_some() && !v.input.events.is_empty())
        || !ui.memory(|m| m.allows_interaction(response.layer_id))
    {
        return None;
    }
    let mut edit = None;
    let direction = if scale.max > scale.min { 1 } else { -1 };
    ui.input_mut(|input| {
        input.consume_accesskit_action_requests(response.id, |request| {
            let current = edit.unwrap_or(value);
            let next = match request.action {
                Action::Increment => scale.shifted(current, direction),
                Action::Decrement => scale.shifted(current, -direction),
                Action::SetValue => {
                    let Some(ActionData::NumericValue(target)) = &request.data else {
                        return true;
                    };
                    if !target.is_finite() {
                        return true;
                    }
                    // Snap against the entire track before constraining the
                    // result to an off-grid opposite thumb.
                    let clamped =
                        (*target as f32).clamp(scale.min.min(scale.max), scale.min.max(scale.max));
                    if scale.steps == 0 {
                        clamped
                    } else {
                        scale.value(scale.fraction(clamped))
                    }
                }
                _ => return false,
            };
            edit = Some(next.clamp(limits[0], limits[1]));
            true
        });
    });
    edit
}

pub(crate) fn slider_node(
    response: &Response,
    scale: SliderScale,
    limits: [f32; 2],
    vertical: bool,
) {
    let ctx = &response.ctx;
    if !enabled(ctx) {
        return;
    }
    let transform = transform(response);
    ctx.accesskit_node_builder(response.id, |node| {
        node.remove_action(Action::Click);
        node.set_orientation(if vertical {
            Orientation::Vertical
        } else {
            Orientation::Horizontal
        });
        if let Some(transform) = transform {
            node.set_transform(transform);
        }
        if !scale.min.is_finite() || !scale.max.is_finite() || scale.min == scale.max {
            node.clear_numeric_value();
            node.set_disabled();
            node.clear_actions();
            return;
        }
        let step_count = if scale.steps == 0 {
            100.
        } else {
            f64::from(scale.steps) + 1.
        };
        let step = (f64::from(scale.max) - f64::from(scale.min)).abs() / step_count;
        node.set_min_numeric_value(limits[0].into());
        node.set_max_numeric_value(limits[1].into());
        node.set_numeric_value_step(step);
        if !response.enabled() || node.is_disabled() {
            node.clear_actions();
            return;
        }
        node.add_action(Action::SetValue);
        let Some(value) = node.numeric_value() else {
            return;
        };
        if value > f64::from(limits[0]) {
            node.add_action(Action::Decrement);
        }
        if value < f64::from(limits[1]) {
            node.add_action(Action::Increment);
        }
    });
}
