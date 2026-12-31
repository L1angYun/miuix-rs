// SPDX-License-Identifier: GPL-3.0-only

//! CPU copies of textures this crate generates in memory (symbol masks and
//! other procedurally rendered surfaces). The software backdrop rasterizer
//! cannot read GPU textures, so hosts can merge these images into the texture
//! resolver passed to [`crate::glass_effect::StyledGlassMaterialRequest::texture_with`].

use egui::{ColorImage, TextureId};
use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, LazyLock, Mutex},
};

const CAPACITY: usize = 256;
type StoredImage = (TextureId, Arc<ColorImage>);
type ImageQueue = Mutex<VecDeque<StoredImage>>;
static IMAGES: LazyLock<ImageQueue> = LazyLock::new(|| Mutex::new(VecDeque::new()));
pub(crate) fn remember(id: TextureId, image: ColorImage) {
    store(id, Arc::new(image));
}

pub(crate) fn remember_arc(id: TextureId, image: Arc<ColorImage>) {
    store(id, image);
}

fn store(id: TextureId, image: Arc<ColorImage>) {
    let mut images = IMAGES.lock().unwrap_or_else(|err| err.into_inner());
    images.retain(|(known, _)| *known != id);
    images.push_back((id, image));
    while images.len() > CAPACITY {
        images.pop_front();
    }
}

/// Remove an image before mutating its backing page, so the page can update
/// its CPU copy in place. Call [`remember_arc`] afterwards.
pub(crate) fn take(id: TextureId) -> Option<Arc<ColorImage>> {
    let mut images = IMAGES.lock().unwrap_or_else(|err| err.into_inner());
    let index = images.iter().position(|(known, _)| *known == id)?;
    images.remove(index).map(|(_, image)| image)
}

/// CPU images of the generated textures still retained by this process.
pub fn generated_texture_images() -> HashMap<TextureId, Arc<ColorImage>> {
    IMAGES
        .lock()
        .unwrap_or_else(|err| err.into_inner())
        .iter()
        .cloned()
        .collect()
}
