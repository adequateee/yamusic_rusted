//! Экспорт разделённых стемов в 16-bit PCM WAV (44.1 кГц стерео).

use super::download::rename_replace;
use super::mixer::StemBuffers;
use super::STEM_SAMPLE_RATE;
use crate::api::Track;
use crate::audio::stem_types::StemKind;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

// ---------------------------------------------------------------------------
// Экспорт стемов в WAV (16-bit PCM, 44.1 кГц стерео)
// ---------------------------------------------------------------------------

static WAV_PART_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn write_wav_16bit(path: &Path, samples: &[i16], peak_scale: f32) -> Result<(), String> {
    let seq = WAV_PART_SEQ.fetch_add(1, Ordering::Relaxed);
    let part = path.with_extension(format!("{}.{seq}.wav.part", std::process::id()));
    let mut f = io::BufWriter::new(File::create(&part).map_err(|e| format!("создание WAV: {e}"))?);
    let data_bytes = (samples.len() * 2) as u32;
    let riff_size = 36u32.saturating_add(data_bytes);
    let sample_rate = STEM_SAMPLE_RATE;
    let channels: u16 = 2;
    let bits_per_sample: u16 = 16;
    let byte_rate = sample_rate * u32::from(channels) * u32::from(bits_per_sample / 8);
    let block_align = channels * (bits_per_sample / 8);

    let mut hdr = [0u8; 44];
    hdr[0..4].copy_from_slice(b"RIFF");
    hdr[4..8].copy_from_slice(&riff_size.to_le_bytes());
    hdr[8..12].copy_from_slice(b"WAVE");
    hdr[12..16].copy_from_slice(b"fmt ");
    hdr[16..20].copy_from_slice(&16u32.to_le_bytes());
    hdr[20..22].copy_from_slice(&1u16.to_le_bytes()); // PCM
    hdr[22..24].copy_from_slice(&channels.to_le_bytes());
    hdr[24..28].copy_from_slice(&sample_rate.to_le_bytes());
    hdr[28..32].copy_from_slice(&byte_rate.to_le_bytes());
    hdr[32..34].copy_from_slice(&block_align.to_le_bytes());
    hdr[34..36].copy_from_slice(&bits_per_sample.to_le_bytes());
    hdr[36..40].copy_from_slice(b"data");
    hdr[40..44].copy_from_slice(&data_bytes.to_le_bytes());
    f.write_all(&hdr).map_err(|e| format!("запись WAV: {e}"))?;

    if (peak_scale - 1.0).abs() < 1e-6 {
        for &s in samples {
            f.write_all(&s.to_le_bytes()).map_err(|e| format!("запись WAV: {e}"))?;
        }
    } else {
        let scale = peak_scale / 32767.0;
        for &s in samples {
            let v = (s as f32 * scale).clamp(-1.0, 1.0);
            let q = (v * 32767.0).round() as i16;
            f.write_all(&q.to_le_bytes()).map_err(|e| format!("запись WAV: {e}"))?;
        }
    }
    f.flush().map_err(|e| format!("запись WAV: {e}"))?;
    drop(f);
    rename_replace(&part, path).map_err(|e| format!("сохранение WAV: {e}"))?;
    Ok(())
}

/// Экспортирует один стем (`Some(ui_idx)`) или все 6 стемов (`None`) в `<base_dir>/Stems/<sanitized_track>/`.
pub fn export_stems_wav(
    buffers: &StemBuffers,
    track: &Track,
    base_dir: &Path,
    stem: Option<usize>,
) -> Result<PathBuf, String> {
    let raw_name = if track.artists.is_empty() {
        track.title.clone()
    } else {
        format!("{} - {}", track.artists, track.title)
    };
    let folder_name = crate::data::save::file_name_max(&raw_name, 120);
    let dir = base_dir.join("Stems").join(&folder_name);
    fs::create_dir_all(&dir).map_err(|e| format!("папка Stems: {e}"))?;

    match stem {
        Some(idx) => {
            let kind = StemKind::from_ui_index(idx).ok_or_else(|| "некорректный индекс стема".to_string())?;
            let path = dir.join(format!("{}.wav", kind.file_suffix()));
            write_wav_16bit(&path, &buffers.stems[idx], buffers.peak_scale)?;
            Ok(path)
        }
        None => {
            for kind in StemKind::ALL {
                let path = dir.join(format!("{}.wav", kind.file_suffix()));
                write_wav_16bit(&path, &buffers.stems[kind.ui_index()], buffers.peak_scale)?;
            }
            Ok(dir)
        }
    }
}

