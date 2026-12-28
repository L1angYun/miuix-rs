// SPDX-License-Identifier: GPL-3.0-only

use egui::{Mesh, text::Galley};
use std::{
    cell::RefCell,
    collections::HashMap,
    sync::{Arc, Weak},
};

thread_local! {
    static CAPTURE: RefCell<Option<MeshLabels>> = const { RefCell::new(None) };
}

/// Opt-in diagnostics for hosts that inspect text in egui's paint list.
/// A subpixel-rendered line is a mesh, so it has no `Shape::Text` metadata.
/// Only the first mesh of a run is labelled. Match against the final shapes
/// and their clips, since a discarded layout pass may also have painted.
///
/// Collects on the thread drawing the UI. Ordinary frames keep no label index.
#[derive(Default)]
pub struct MeshLabels {
    entries: HashMap<usize, (Weak<Mesh>, Arc<Galley>)>,
}

impl MeshLabels {
    /// Run a frame and return its mesh labels alongside the original result.
    /// Nested captures are independent and a panic restores the outer scope.
    pub fn capture<R>(frame: impl FnOnce() -> R) -> (R, Self) {
        struct Restore(Option<MeshLabels>);
        impl Drop for Restore {
            fn drop(&mut self) {
                CAPTURE.set(self.0.take());
            }
        }
        let _restore = Restore(CAPTURE.replace(Some(Self::default())));
        let result = frame();
        (result, CAPTURE.take().expect("active label capture"))
    }

    /// The logical paragraph associated with this unmodified mesh, if any.
    /// A replacement or a copy made by a layer transform is a different mesh.
    pub fn get(&self, mesh: &Arc<Mesh>) -> Option<&Galley> {
        let (source, galley) = self.entries.get(&(Arc::as_ptr(mesh) as usize))?;
        (source.as_ptr() == Arc::as_ptr(mesh)).then_some(galley)
    }
}

pub(super) fn record(mesh: &Arc<Mesh>, galley: &Arc<Galley>) {
    CAPTURE.with_borrow_mut(|capture| {
        if let Some(labels) = capture {
            labels.entries.insert(
                Arc::as_ptr(mesh) as usize,
                (Arc::downgrade(mesh), galley.clone()),
            );
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn captures_use_identity_and_restore_the_outer_scope() {
        let ctx = egui::Context::default();
        let _ = ctx.run(Default::default(), |ctx| {
            let text = ctx.fonts(|fonts| {
                fonts.layout_no_wrap(
                    "label".into(),
                    egui::FontId::default(),
                    egui::Color32::WHITE,
                )
            });
            let first = Arc::new(Mesh::default());
            let other = Arc::new(Mesh::default());
            let ((), outer) = MeshLabels::capture(|| {
                let ((), inner) = MeshLabels::capture(|| record(&first, &text));
                assert_eq!(inner.get(&first).unwrap().text(), "label");
                assert!(inner.get(&other).is_none());
                record(&other, &text);
            });
            assert!(outer.get(&first).is_none());
            assert_eq!(outer.get(&other).unwrap().text(), "label");
            let (_, next) = MeshLabels::capture(|| {});
            assert!(next.get(&other).is_none());
        });
    }
}
