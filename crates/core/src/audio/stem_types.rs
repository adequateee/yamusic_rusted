//! Лёгкие типы состояния и микшера стемов без тяжёлых зависимостей (доступны и без фичи `stems`).

use std::path::PathBuf;

/// Количество стемов модели BS-RoFormer-SW.
pub const STEM_COUNT: usize = 6;

/// Максимальная длительность трека для разделения на стемы (15 минут).
pub const MAX_STEM_DURATION_SECS: u64 = 900;

/// Максимальное число PCM-кадров при 44.1 кГц (15 минут).
pub const MAX_STEM_FRAMES: usize = (MAX_STEM_DURATION_SECS as usize) * 44_100;

/// Шесть стемов в порядке отображения в UI.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StemKind {
    Vocals = 0,
    Drums = 1,
    Bass = 2,
    Guitar = 3,
    Piano = 4,
    Other = 5,
}

impl StemKind {
    /// Все стемы в порядке UI.
    pub const ALL: [StemKind; STEM_COUNT] = [
        StemKind::Vocals,
        StemKind::Drums,
        StemKind::Bass,
        StemKind::Guitar,
        StemKind::Piano,
        StemKind::Other,
    ];

    /// Индекс в UI (`0..6`).
    pub const fn ui_index(self) -> usize {
        self as usize
    }

    /// Индекс в выходном тензоре модели `htdemucs_6s`:
    /// `[0: Drums, 1: Bass, 2: Other, 3: Vocals, 4: Guitar, 5: Piano]`.
    pub const fn model_index(self) -> usize {
        match self {
            StemKind::Vocals => 3,
            StemKind::Drums => 0,
            StemKind::Bass => 1,
            StemKind::Guitar => 4,
            StemKind::Piano => 5,
            StemKind::Other => 2,
        }
    }

    pub const fn from_ui_index(i: usize) -> Option<Self> {
        match i {
            0 => Some(StemKind::Vocals),
            1 => Some(StemKind::Drums),
            2 => Some(StemKind::Bass),
            3 => Some(StemKind::Guitar),
            4 => Some(StemKind::Piano),
            5 => Some(StemKind::Other),
            _ => None,
        }
    }

    pub const fn from_model_index(i: usize) -> Option<Self> {
        match i {
            0 => Some(StemKind::Drums),
            1 => Some(StemKind::Bass),
            2 => Some(StemKind::Other),
            3 => Some(StemKind::Vocals),
            4 => Some(StemKind::Guitar),
            5 => Some(StemKind::Piano),
            _ => None,
        }
    }

    /// Отображаемая подпись канала.
    pub const fn label(self) -> &'static str {
        match self {
            StemKind::Vocals => "Вокал",
            StemKind::Drums => "Ударные",
            StemKind::Bass => "Бас",
            StemKind::Guitar => "Гитара",
            StemKind::Piano => "Пианино",
            StemKind::Other => "Остальное",
        }
    }

    /// Суффикс имени файла при экспорте `.wav`.
    pub const fn file_suffix(self) -> &'static str {
        match self {
            StemKind::Vocals => "vocals",
            StemKind::Drums => "drums",
            StemKind::Bass => "bass",
            StemKind::Guitar => "guitar",
            StemKind::Piano => "piano",
            StemKind::Other => "other",
        }
    }
}

/// Ускоритель инференса ONNX Runtime.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum StemProvider {
    DirectMl,
    #[default]
    Cpu,
}

impl StemProvider {
    pub const fn label(self) -> &'static str {
        match self {
            StemProvider::DirectMl => "DirectML GPU",
            StemProvider::Cpu => "CPU",
        }
    }
}

/// Быстрые пресеты 6-канального микшера.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StemPreset {
    All,
    Karaoke,
    Acapella,
    NoDrums,
}

/// Снапшот настроек 6-канального микшера (в UI-порядке [`StemKind::ALL`]).
#[derive(Clone, PartialEq, Debug)]
pub struct StemMixSnapshot {
    pub gains: [f32; STEM_COUNT],
    pub muted: [bool; STEM_COUNT],
    pub solo: [bool; STEM_COUNT],
}

impl Default for StemMixSnapshot {
    fn default() -> Self {
        Self {
            gains: [1.0; STEM_COUNT],
            muted: [false; STEM_COUNT],
            solo: [false; STEM_COUNT],
        }
    }
}

impl StemMixSnapshot {
    /// Итоговые коэффициенты усиления с учётом `Mute` и `Solo`.
    pub fn effective_gains(&self) -> [f32; STEM_COUNT] {
        let any_solo = self.solo.iter().any(|&s| s);
        let mut out = [0.0f32; STEM_COUNT];
        for i in 0..STEM_COUNT {
            let active = if any_solo { self.solo[i] && !self.muted[i] } else { !self.muted[i] };
            out[i] = if active { self.gains[i].clamp(0.0, 1.0) } else { 0.0 };
        }
        out
    }

    pub fn set_gain(&mut self, idx: usize, val: f32) {
        if idx < STEM_COUNT && val.is_finite() {
            self.gains[idx] = val.clamp(0.0, 1.0);
        }
    }

    pub fn toggle_mute(&mut self, idx: usize) {
        if idx < STEM_COUNT {
            self.muted[idx] = !self.muted[idx];
            if self.muted[idx] {
                self.solo[idx] = false;
            }
        }
    }

    pub fn toggle_solo(&mut self, idx: usize) {
        if idx < STEM_COUNT {
            self.solo[idx] = !self.solo[idx];
            if self.solo[idx] {
                self.muted[idx] = false;
            }
        }
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn apply_preset(&mut self, preset: StemPreset) {
        self.reset();
        match preset {
            StemPreset::All => {}
            StemPreset::Karaoke => {
                self.muted[StemKind::Vocals.ui_index()] = true;
            }
            StemPreset::Acapella => {
                self.solo[StemKind::Vocals.ui_index()] = true;
            }
            StemPreset::NoDrums => {
                self.muted[StemKind::Drums.ui_index()] = true;
            }
        }
    }
}

/// Состояние подсистемы разделения на стемы.
#[derive(Clone, PartialEq, Debug, Default)]
pub enum StemState {
    #[default]
    Unsupported,
    NotInstalled,
    Downloading {
        stage: String,
        done_bytes: u64,
        total_bytes: u64,
    },
    Idle {
        provider: StemProvider,
    },
    Running {
        stage: String,
        done_chunks: usize,
        total_chunks: usize,
        progress: f32,
    },
    Ready {
        track_id: String,
        provider: StemProvider,
        bypass: bool,
    },
    Failed {
        message: String,
        retry_download: bool,
    },
}

/// Коллбэк завершения фонового экспорта `.wav` (возвращает путь к файлу или папке со стемами).
pub type StemExportDone = Box<dyn FnOnce(Result<PathBuf, String>) + Send>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_and_ui_index_mapping_is_bijective() {
        let mut seen_model = [false; STEM_COUNT];
        for (ui, &kind) in StemKind::ALL.iter().enumerate() {
            assert_eq!(kind.ui_index(), ui);
            assert_eq!(StemKind::from_ui_index(ui), Some(kind));
            let m = kind.model_index();
            assert_eq!(StemKind::from_model_index(m), Some(kind));
            assert!(!seen_model[m]);
            seen_model[m] = true;
        }
        assert!(seen_model.iter().all(|&s| s));
        assert_eq!(StemKind::Vocals.model_index(), 3);
        assert_eq!(StemKind::Drums.model_index(), 0);
        assert_eq!(StemKind::Bass.model_index(), 1);
        assert_eq!(StemKind::Guitar.model_index(), 4);
        assert_eq!(StemKind::Piano.model_index(), 5);
        assert_eq!(StemKind::Other.model_index(), 2);
    }

    #[test]
    fn mix_snapshot_mute_solo_and_presets() {
        let mut mix = StemMixSnapshot::default();
        assert_eq!(mix.effective_gains(), [1.0; STEM_COUNT]);

        mix.set_gain(0, 0.5);
        assert_eq!(mix.effective_gains()[0], 0.5);

        mix.toggle_mute(0);
        assert_eq!(mix.effective_gains()[0], 0.0);
        assert_eq!(mix.effective_gains()[1], 1.0);

        // Включение Solo снимает Mute с того же канала и глушит остальные.
        mix.toggle_solo(0);
        assert!(!mix.muted[0]);
        assert!(mix.solo[0]);
        assert_eq!(mix.effective_gains(), [0.5, 0.0, 0.0, 0.0, 0.0, 0.0]);

        // Пресеты.
        mix.apply_preset(StemPreset::Karaoke);
        assert_eq!(mix.effective_gains(), [0.0, 1.0, 1.0, 1.0, 1.0, 1.0]);

        mix.apply_preset(StemPreset::Acapella);
        assert_eq!(mix.effective_gains(), [1.0, 0.0, 0.0, 0.0, 0.0, 0.0]);

        mix.apply_preset(StemPreset::NoDrums);
        assert_eq!(mix.effective_gains(), [1.0, 0.0, 1.0, 1.0, 1.0, 1.0]);

        mix.apply_preset(StemPreset::All);
        assert_eq!(mix.effective_gains(), [1.0; STEM_COUNT]);
    }
}
