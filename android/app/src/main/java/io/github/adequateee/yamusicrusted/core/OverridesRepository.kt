package io.github.adequateee.yamusicrusted.core

import android.content.Context
import android.net.Uri
import android.provider.OpenableColumns
import android.util.Log
import android.webkit.MimeTypeMap
import java.io.File
import java.io.FileOutputStream
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.yamusic.LocalOverrideDto
import uniffi.yamusic.OverrideSettingsDto
import uniffi.yamusic.OverrideStatusDto
import uniffi.yamusic.getOverrideSettings
import uniffi.yamusic.getOverrideStatus
import uniffi.yamusic.hasLocalTrackOverride
import uniffi.yamusic.listLocalTrackOverrides
import uniffi.yamusic.refreshOverrideSources
import uniffi.yamusic.removeLocalTrackOverride
import uniffi.yamusic.saveOverrideSettings
import uniffi.yamusic.setLocalTrackOverride
import uniffi.yamusic.validateOverrideUrl

object OverridesRepository {
    private const val TAG = "OverridesRepository"
    private const val LOCAL_DIR = "overrides/local"
    private const val MAX_LOCAL_BYTES = 250L * 1024L * 1024L

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)

    private val _settings = MutableStateFlow(defaultSettings())
    val settings: StateFlow<OverrideSettingsDto> = _settings.asStateFlow()

    private val _status = MutableStateFlow(defaultStatus())
    val status: StateFlow<OverrideStatusDto> = _status.asStateFlow()

    private val _localOverrides = MutableStateFlow<List<LocalOverrideDto>>(emptyList())
    val localOverrides: StateFlow<List<LocalOverrideDto>> = _localOverrides.asStateFlow()

    private val _syncing = MutableStateFlow(false)
    val syncing: StateFlow<Boolean> = _syncing.asStateFlow()

    fun load() {
        try {
            _settings.value = getOverrideSettings()
            _status.value = getOverrideStatus()
            _localOverrides.value = listLocalTrackOverrides()
        } catch (t: Throwable) {
            Log.w(TAG, "Failed to load override state", t)
        }
    }

    fun update(transform: (OverrideSettingsDto) -> OverrideSettingsDto) {
        val prev = _settings.value
        val next = transform(prev)
        _settings.value = next
        scope.launch {
            try {
                saveOverrideSettings(next)
                val saved = getOverrideSettings()
                _settings.value = saved
                _status.value = getOverrideStatus()
                val shouldAutoSync = !prev.enabled && saved.enabled && saved.sources.isNotEmpty()
                if (shouldAutoSync) {
                    refreshNowInternal()
                }
            } catch (t: Throwable) {
                Log.w(TAG, "Failed to save override settings", t)
            }
        }
    }

    suspend fun addSource(rawUrl: String): Result<Unit> = withContext(Dispatchers.IO) {
        val valid = try {
            validateOverrideUrl(rawUrl)
        } catch (t: Throwable) {
            return@withContext Result.failure(t)
        } ?: return@withContext Result.failure(IllegalArgumentException("invalid_https_url"))

        val current = _settings.value
        if (current.sources.contains(valid)) {
            return@withContext Result.failure(IllegalArgumentException("duplicate_url"))
        }
        val next = current.copy(sources = current.sources + valid)
        _settings.value = next
        saveOverrideSettings(next)
        refreshNowInternal()
        Result.success(Unit)
    }

    fun removeSource(url: String) {
        val current = _settings.value
        val next = current.copy(sources = current.sources.filterNot { it == url })
        _settings.value = next
        scope.launch {
            try {
                saveOverrideSettings(next)
                if (next.sources.isNotEmpty()) {
                    refreshNowInternal()
                } else {
                    _status.value = getOverrideStatus()
                }
            } catch (t: Throwable) {
                Log.w(TAG, "Failed to remove override source", t)
            }
        }
    }

    fun refreshNow() {
        if (_syncing.value) return
        scope.launch {
            refreshNowInternal()
        }
    }

    private fun refreshNowInternal() {
        if (_syncing.value) return
        _syncing.value = true
        try {
            _status.value = refreshOverrideSources()
        } catch (t: Throwable) {
            Log.w(TAG, "Failed to refresh override sources", t)
        } finally {
            _syncing.value = false
        }
    }

    suspend fun hasLocalOverride(trackId: String): Boolean = withContext(Dispatchers.IO) {
        runCatching { hasLocalTrackOverride(trackId) }.getOrDefault(false)
    }

    suspend fun setLocalOverrideFromUri(
        context: Context,
        trackId: String,
        uri: Uri,
    ): Result<Unit> = withContext(Dispatchers.IO) {
        runCatching {
            val dir = File(context.applicationContext.filesDir, LOCAL_DIR)
            if (!dir.exists() && !dir.mkdirs()) {
                error("Cannot create overrides directory")
            }
            val safeId = sanitizeId(trackId)
            val ext = resolveExtension(context, uri)
            // Удаляем прежние локальные файлы этого трека (если сменилось расширение).
            dir.listFiles()?.forEach { f ->
                if (f.isFile && f.nameWithoutExtension == safeId) {
                    f.delete()
                }
            }
            val target = File(dir, "$safeId.$ext")
            val tmp = File(dir, "$safeId.$ext.tmp")
            val input = context.contentResolver.openInputStream(uri)
                ?: error("Cannot open selected audio file")
            var total = 0L
            try {
                input.use { src ->
                    FileOutputStream(tmp).use { dst ->
                        val buf = ByteArray(64 * 1024)
                        while (true) {
                            val n = src.read(buf)
                            if (n <= 0) break
                            total += n
                            if (total > MAX_LOCAL_BYTES) {
                                error("File exceeds 250 MB limit")
                            }
                            dst.write(buf, 0, n)
                        }
                        dst.fd.sync()
                    }
                }
                if (total <= 0L) {
                    error("Selected audio file is empty")
                }
                if (!tmp.renameTo(target)) {
                    tmp.copyTo(target, overwrite = true)
                    tmp.delete()
                }
            } catch (t: Throwable) {
                tmp.delete()
                throw t
            }
            setLocalTrackOverride(
                trackId = trackId,
                audioPath = target.absolutePath,
                title = null,
                artists = null,
                coverPath = null,
            )
            _localOverrides.value = listLocalTrackOverrides()
            _status.value = getOverrideStatus()
        }
    }

    fun removeLocalOverride(context: Context, trackId: String) {
        scope.launch {
            try {
                removeLocalTrackOverride(trackId)
                val dir = File(context.applicationContext.filesDir, LOCAL_DIR)
                val safeId = sanitizeId(trackId)
                dir.listFiles()?.forEach { f ->
                    if (f.isFile && f.nameWithoutExtension == safeId) {
                        f.delete()
                    }
                }
                _localOverrides.value = listLocalTrackOverrides()
                _status.value = getOverrideStatus()
            } catch (t: Throwable) {
                Log.w(TAG, "Failed to remove local override", t)
            }
        }
    }

    private fun sanitizeId(raw: String): String {
        val cleaned = raw.replace(Regex("[^A-Za-z0-9_-]"), "_")
        return cleaned.ifBlank { "track" }
    }

    private fun resolveExtension(context: Context, uri: Uri): String {
        context.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { c ->
            if (c.moveToFirst()) {
                val name = c.getString(0).orEmpty()
                val dot = name.lastIndexOf('.')
                if (dot >= 0 && dot < name.length - 1) {
                    val ext = name.substring(dot + 1).lowercase().replace(Regex("[^a-z0-9]"), "")
                    if (ext in ALLOWED_EXTENSIONS) return ext
                }
            }
        }
        val mime = context.contentResolver.getType(uri)
        val fromMime = mime?.let { MimeTypeMap.getSingleton().getExtensionFromMimeType(it) }?.lowercase()
        return if (fromMime != null && fromMime in ALLOWED_EXTENSIONS) fromMime else "mp3"
    }

    private val ALLOWED_EXTENSIONS = setOf("mp3", "flac", "m4a", "aac", "ogg", "opus", "wav")

    private fun defaultSettings() = OverrideSettingsDto(
        enabled = true,
        sources = listOf(
            "https://s3.spb.sprinthost.ru/s3-1030490/list_v2.json",
            "https://raw.githubusercontent.com/Hazzz895/FckCensorData/main/list_v2.json",
        ),
        audio = true,
        metadata = true,
        albums = true,
        local = true,
        vkFallback = false,
    )

    private fun defaultStatus() = OverrideStatusDto(
        sourcesLoaded = 0u,
        sourcesTotal = 0u,
        audioCount = 0u,
        metadataCount = 0u,
        albumCount = 0u,
        localCount = 0u,
        lastSyncUnix = 0uL,
        lastError = "",
    )
}
