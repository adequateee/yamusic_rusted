//! Мост распознавания музыки по PCM-аудиофрагменту (Веха 5).

use yamusic_core::audio::recognize::{self, SignatureGenerator};

use crate::auth_bridge::BridgeError;

#[derive(Clone, Debug, uniffi::Record)]
pub struct RecognizedTrackDto {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub cover_url: Option<String>,
    pub search_query: String,
}

/// Строит акустическую сигнатуру из моно `i16` PCM и отправляет её в Shazam discovery v5.
#[uniffi::export]
pub fn recognize_pcm_i16(
    samples: Vec<i16>,
    sample_rate: u32,
) -> Result<Option<RecognizedTrackDto>, BridgeError> {
    if samples.is_empty() || sample_rate == 0 {
        return Ok(None);
    }

    let mut generator = SignatureGenerator::new();
    if sample_rate == recognize::TARGET_SAMPLE_RATE {
        generator.push_s16_16k(&samples);
    } else {
        let mono_f32: Vec<f32> = samples.into_iter().map(|s| f32::from(s) / 32768.0).collect();
        generator.push_f32(&mono_f32, sample_rate, 1);
    }

    let sig = generator.snapshot();
    let recognized = recognize::recognize_signature(&sig).map_err(BridgeError::msg)?;
    Ok(recognized.map(|track| {
        let search_query = track.search_query();
        RecognizedTrackDto {
            title: track.title,
            artist: track.artist,
            album: track.album,
            cover_url: track.cover_url,
            search_query,
        }
    }))
}
