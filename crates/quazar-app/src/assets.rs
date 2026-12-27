//! Embedded sprites and icons (compiled in with `include_bytes!`), plus a
//! small runtime cache for attachment images shown in the Markdown preview.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use macroquad::prelude::{FilterMode, ImageFormat, Texture2D};

macro_rules! sprite_list {
    ($(($sprite_name:literal, $file:literal)),+ $(,)?) => {
        pub const SPRITES: &[(&str, &[u8])] = &[
            $(($sprite_name, include_bytes!(concat!("../../../assets/sprites/", $file)) as &[u8])),+
        ];
    };
}

macro_rules! icon_list {
    ($($icon_name:literal),+ $(,)?) => {
        pub const ICONS: &[(&str, &[u8])] = &[
            $(($icon_name, include_bytes!(concat!("../../../assets/icons/", $icon_name, ".png")) as &[u8])),+
        ];
    };
}

sprite_list! {
    ("blackhole", "blackhole.png"),
    ("planet_terran", "planet_terran.png"),
    ("planet_ringed", "planet_ringed.png"),
    ("planet_ice", "planet_ice.png"),
    ("comet", "comet.png"),
    ("asteroid_a", "asteroid_a.png"),
    ("asteroid_b", "asteroid_b.png"),
    ("asteroid_c", "asteroid_c.png"),
    ("nebula_a", "nebula_a.png"),
    ("nebula_b", "nebula_b.png"),
    ("sparkle", "sparkle.png"),
    ("logo", "logo.png"),
}

icon_list! {
    "note", "journal", "plan", "task", "event", "diary", "knowledge", "list",
    "calendar", "search", "missions", "projects", "universes", "settings", "tasks",
    "attachment", "clock", "lock", "save", "edit", "eye", "trash", "link", "plus",
    "close", "minimize", "maximize", "prev", "next", "back", "check", "star",
    "planet", "folder", "import", "export", "backup", "refresh", "volume", "mute",
    "palette", "help", "info",
}

/// All embedded sprites and icons, uploaded to the GPU once at startup.
pub struct Assets {
    sprites: HashMap<&'static str, Texture2D>,
    icons: HashMap<&'static str, Texture2D>,
    runtime_images: RefCell<HashMap<PathBuf, Option<Texture2D>>>,
}

fn load_png(bytes: &[u8]) -> Option<Texture2D> {
    let tex = Texture2D::from_file_with_format(bytes, Some(ImageFormat::Png));
    tex.set_filter(FilterMode::Nearest);
    Some(tex)
}

impl Assets {
    /// Decode and upload every embedded sprite and icon.
    pub fn load() -> Assets {
        let mut sprites = HashMap::new();
        for (name, bytes) in SPRITES {
            match load_png(bytes) {
                Some(t) => {
                    sprites.insert(*name, t);
                }
                None => log::warn!("failed to load embedded sprite {name}"),
            }
        }
        let mut icons = HashMap::new();
        for (name, bytes) in ICONS {
            match load_png(bytes) {
                Some(t) => {
                    icons.insert(*name, t);
                }
                None => log::warn!("failed to load embedded icon {name}"),
            }
        }
        log::info!("loaded {} sprites and {} icons", sprites.len(), icons.len());
        Assets {
            sprites,
            icons,
            runtime_images: RefCell::new(HashMap::new()),
        }
    }

    pub fn sprite(&self, name: &str) -> Option<&Texture2D> {
        self.sprites.get(name)
    }

    pub fn icon(&self, name: &str) -> Option<&Texture2D> {
        self.icons.get(name)
    }

    /// Load an image file from disk (attachment preview) with caching.
    /// Decode failures are cached as `None` and never panic.
    pub fn runtime_image(&self, path: &Path) -> Option<Texture2D> {
        if let Some(hit) = self.runtime_images.borrow().get(path) {
            return hit.clone();
        }
        let result = std::fs::read(path).ok().and_then(|bytes| {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let tex = Texture2D::from_file_with_format(&bytes, None);
                tex.set_filter(FilterMode::Nearest);
                tex
            }))
            .ok()
        });
        if result.is_none() {
            log::warn!("could not decode image {}", path.display());
        }
        let mut cache = self.runtime_images.borrow_mut();
        if cache.len() > 64 {
            cache.clear();
        }
        cache.insert(path.to_path_buf(), result.clone());
        result
    }
}
