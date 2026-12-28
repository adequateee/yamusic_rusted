package io.github.adequateee.yamusicrusted.core

import android.content.Context
import android.content.SharedPreferences
import android.util.Log
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import uniffi.yamusic.AppSettingsDto
import uniffi.yamusic.EqPresetDto
import uniffi.yamusic.UpdateInfoDto
import uniffi.yamusic.checkAppUpdate
import uniffi.yamusic.getAppSettings
import uniffi.yamusic.getEqFreqs
import uniffi.yamusic.getEqPresets
import uniffi.yamusic.saveAppSettings
import uniffi.yamusic.setEqLive as nativeSetEqLive

object SettingsRepository {
    private const val TAG = "SettingsRepository"
    private const val SAVE_DEBOUNCE_MS = 400L
    const val EQ_BAND_COUNT = 10
    const val EQ_MIN_DB = -12f
    const val EQ_MAX_DB = 12f
    const val EQ_PREAMP_MIN = 0.5f
    const val EQ_PREAMP_MAX = 1.5f
    const val CROSSFADE_MIN_SECS = 1
    const val CROSSFADE_MAX_SECS = 10
    const val MIX_RATIO_MIN = 10
    const val MIX_RATIO_MAX = 90

    private val defaultFreqs = listOf(
        60f, 170f, 310f, 600f, 1000f, 3000f, 6000f, 12000f, 14000f, 16000f,
    )

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val saveMutex = Mutex()
    private val saveJobLock = Any()
    private var saveJob: Job? = null

    @Volatile
    private var cachedPresets: List<EqPresetDto>? = null

    @Volatile
    private var cachedFreqs: List<Float>? = null

    private val _settings = MutableStateFlow(defaultSettings())
    val settings: StateFlow<AppSettingsDto> = _settings.asStateFlow()

    private const val PREFS_NAME = "ym_ui_prefs"
    private const val KEY_MICRO_CLIPS = "micro_clips_enabled"

    @Volatile
    private var prefs: SharedPreferences? = null

    private val _microClipsEnabled = MutableStateFlow(true)
    val microClipsEnabled: StateFlow<Boolean> = _microClipsEnabled.asStateFlow()

    fun attach(context: Context) {
        val sp = context.applicationContext.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        prefs = sp
        _microClipsEnabled.value = sp.getBoolean(KEY_MICRO_CLIPS, true)
    }

    fun setMicroClipsEnabled(enabled: Boolean) {
        _microClipsEnabled.value = enabled
        prefs?.edit()?.putBoolean(KEY_MICRO_CLIPS, enabled)?.apply()
    }

    fun load() {
        try {
            _settings.value = normalize(getAppSettings())
        } catch (t: Throwable) {
            Log.w(TAG, "Failed to load app settings", t)
        }
    }

    fun update(
        saveImmediately: Boolean = false,
        transform: (AppSettingsDto) -> AppSettingsDto,
    ) {
        _settings.update { current -> normalize(transform(current)) }
        scheduleSave(immediate = saveImmediately)
    }

    fun setEqLive(
        on: Boolean,
        preset: Int,
        preamp: Float,
        gains: List<Float>,
    ) {
        val safePreset = preset.coerceAtLeast(0)
        val safePreamp = sanitizePreamp(preamp)
        val safeGains = sanitizeGains(gains)

        _settings.update { current ->
            current.copy(
                eqOn = on,
                eqPreset = safePreset.toUInt(),
                eqPreamp = safePreamp,
                eqGains = safeGains,
            )
        }

        scope.launch {
            try {
                nativeSetEqLive(on, safePreset.toUInt(), safePreamp, safeGains)
            } catch (t: Throwable) {
                Log.w(TAG, "Failed to apply live EQ settings", t)
            }
        }
        scheduleSave(immediate = false)
    }

    fun getPresets(): List<EqPresetDto> {
        cachedPresets?.let { if (it.isNotEmpty()) return it }
        return try {
            val loaded = getEqPresets()
            if (loaded.isNotEmpty()) {
                cachedPresets = loaded
            }
            loaded
        } catch (t: Throwable) {
            Log.w(TAG, "Failed to load EQ presets", t)
            emptyList()
        }
    }

    fun getFreqs(): List<Float> {
        cachedFreqs?.let { if (it.size == EQ_BAND_COUNT) return it }
        return try {
            val loaded = getEqFreqs()
            if (loaded.size == EQ_BAND_COUNT) {
                cachedFreqs = loaded
                loaded
            } else {
                defaultFreqs
            }
        } catch (t: Throwable) {
            Log.w(TAG, "Failed to load EQ frequencies", t)
            defaultFreqs
        }
    }

    suspend fun checkUpdate(): UpdateInfoDto = withContext(Dispatchers.IO) {
        checkAppUpdate()
    }

    private fun scheduleSave(immediate: Boolean) {
        synchronized(saveJobLock) {
            saveJob?.cancel()
            saveJob = scope.launch {
                if (!immediate) {
                    delay(SAVE_DEBOUNCE_MS)
                }
                val toSave = _settings.value
                saveMutex.withLock {
                    try {
                        saveAppSettings(toSave)
                    } catch (t: Throwable) {
                        Log.w(TAG, "Failed to save app settings", t)
                    }
                }
            }
        }
    }

    private fun normalize(dto: AppSettingsDto): AppSettingsDto {
        val safeTheme = when (dto.theme) {
            "light", "dark", "system" -> dto.theme
            else -> "system"
        }
        val safeLang = when (dto.lang) {
            "ru", "en", "system" -> dto.lang
            else -> "system"
        }
        val safeQuality = dto.quality.toInt().coerceIn(0, 2).toUByte()
        val safeCrossfadeLen = dto.crossfadeLen.toInt()
            .coerceIn(CROSSFADE_MIN_SECS, CROSSFADE_MAX_SECS)
            .toUInt()
        val safeCrossfadeSecs = if (dto.crossfadeSecs == 0u) {
            0u
        } else {
            dto.crossfadeSecs.toInt()
                .coerceIn(CROSSFADE_MIN_SECS, CROSSFADE_MAX_SECS)
                .toUInt()
        }
        val safeMixRatio = dto.mixWaveRatio.toInt()
            .coerceIn(MIX_RATIO_MIN, MIX_RATIO_MAX)
            .toUByte()
        val safeMixPattern = dto.mixWavePattern.toInt().coerceIn(0, 2).toUByte()

        return dto.copy(
            theme = safeTheme,
            lang = safeLang,
            quality = safeQuality,
            crossfadeSecs = safeCrossfadeSecs,
            crossfadeLen = safeCrossfadeLen,
            mixWaveRatio = safeMixRatio,
            mixWavePattern = safeMixPattern,
            eqPreamp = sanitizePreamp(dto.eqPreamp),
            eqGains = sanitizeGains(dto.eqGains),
        )
    }

    private fun sanitizePreamp(value: Float): Float {
        return if (value.isFinite()) value.coerceIn(EQ_PREAMP_MIN, EQ_PREAMP_MAX) else 1.0f
    }

    private fun sanitizeGains(gains: List<Float>): List<Float> {
        return List(EQ_BAND_COUNT) { index ->
            val v = gains.getOrElse(index) { 0f }
            if (v.isFinite()) v.coerceIn(EQ_MIN_DB, EQ_MAX_DB) else 0f
        }
    }

    private fun defaultSettings(): AppSettingsDto = AppSettingsDto(
        theme = "system",
        lang = "ru",
        quality = 0u,
        allowExplicit = true,
        addToEnd = false,
        waveMotion = true,
        crossfadeSecs = 0u,
        crossfadeLen = 6u,
        vkCoverLookup = true,
        coverDiskCache = true,
        mixWaveRatio = 50u,
        mixWavePattern = 0u,
        checkUpdates = true,
        eqOn = false,
        eqPreset = 1u,
        eqPreamp = 1.0f,
        eqGains = List(EQ_BAND_COUNT) { 0f },
        lyricsKinetic = false,
    )
}
