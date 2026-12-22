//! Slint-обёртка шрифтов и SVG-спрайта поверх `yamusic_core::data::assets`.

use std::cell::Cell;
use std::collections::HashMap;
use yamusic_core::config::log;
use yamusic_core::data::assets::{woff_to_sfnt, Source, FONTS};

/// Зарегистрировать встроенные OFL-шрифты кинетики (контурные и постерный с полной кириллицей).
pub fn register_kinetic_fonts() {
    use slint::fontique_012::fontique;
    const KINETIC_OUTLINE: &[u8] = include_bytes!("../assets/fonts/KineticOutline-Regular.ttf");
    const KINETIC_DISPLAY: &[u8] = include_bytes!("../assets/fonts/KineticDisplay-Regular.ttf");
    const KINETIC_SERIF_OUTLINE: &[u8] = include_bytes!("../assets/fonts/KineticSerifOutline-Regular.ttf");

    let mut collection = slint::fontique_012::shared_collection();
    for bytes in [KINETIC_OUTLINE, KINETIC_DISPLAY, KINETIC_SERIF_OUTLINE] {
        collection.register_fonts(fontique::Blob::new(std::sync::Arc::new(bytes.to_vec())), None);
    }
}

/// Зарегистрировать шрифты YS Text в общей коллекции fontique.
pub fn register_fonts(src: &mut Source) -> bool {
    use slint::fontique_012::fontique;
    let mut collection = slint::fontique_012::shared_collection();
    let mut ok = false;
    for name in FONTS {
        let Some(sfnt) = src.read(&format!("app/fonts/{name}.woff")).and_then(|w| woff_to_sfnt(&w)) else {
            log(format!("шрифт {name} не найден"));
            continue;
        };
        collection.register_fonts(fontique::Blob::new(std::sync::Arc::new(sfnt)), None);
        ok = true;
    }
    ok
}

/// Спрайт с рендерингом символов в `slint::Image`.
/// Сетевой добор отсутствующих иконок из `Source::web()` выполняется в фоне (`shell.rs`), не блокируя UI.
pub struct Sprite {
    main: yamusic_core::data::assets::Sprite,
    fallback: Option<yamusic_core::data::assets::Sprite>,
    from_asar: bool,
    missing: Cell<bool>,
}

impl Sprite {
    pub fn load(src: &mut Source) -> Option<Sprite> {
        let from_asar = matches!(src, Source::Asar(_));
        Some(Sprite {
            main: yamusic_core::data::assets::Sprite::load(src)?,
            fallback: None,
            from_asar,
            missing: Cell::new(false),
        })
    }

    pub fn with_fallback(mut self, fallback: yamusic_core::data::assets::Sprite) -> Self {
        self.fallback = Some(fallback);
        self
    }

    pub fn needs_web_fallback(&self) -> bool {
        self.from_asar && self.fallback.is_none() && self.missing.get()
    }

    pub fn image(&self, id: &str, vars: &HashMap<&str, &str>) -> slint::Image {
        self.main
            .svg(id, vars)
            .or_else(|| {
                self.missing.set(true);
                self.fallback.as_ref()?.svg(id, vars)
            })
            .and_then(|s| slint::Image::load_from_svg_data(s.as_bytes()).ok())
            .unwrap_or_else(|| {
                log(format!("иконка {id} не найдена"));
                slint::Image::default()
            })
    }
}
