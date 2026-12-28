package io.github.adequateee.yamusicrusted.core

import android.content.Context
import android.util.Log
import androidx.work.Constraints
import androidx.work.Data
import androidx.work.ExistingWorkPolicy
import androidx.work.NetworkType
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.WorkManager
import io.github.adequateee.yamusicrusted.offline.DownloadWorker
import io.github.adequateee.yamusicrusted.offline.MediaStoreExporter
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.yamusic.OfflineCollectionDto
import uniffi.yamusic.OfflineTrackDto
import uniffi.yamusic.RecognizedTrackDto
import uniffi.yamusic.offlineClearAll
import uniffi.yamusic.offlineDeleteCollection
import uniffi.yamusic.offlineDeleteTrack
import uniffi.yamusic.offlineIsSaved
import uniffi.yamusic.offlineListCollections
import uniffi.yamusic.offlineListTracks
import uniffi.yamusic.offlinePlayCollection
import uniffi.yamusic.offlineStorageBytes
import uniffi.yamusic.recognizePcmI16

object OfflineRepository {
    private const val TAG = "OfflineRepository"
    private const val PREFS_NAME = "yamusic_offline"
    private const val KEY_WIFI_ONLY = "wifi_only"

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)

    private val _tracks = MutableStateFlow<List<OfflineTrackDto>>(emptyList())
    val tracks: StateFlow<List<OfflineTrackDto>> = _tracks.asStateFlow()

    private val _collections = MutableStateFlow<List<OfflineCollectionDto>>(emptyList())
    val collections: StateFlow<List<OfflineCollectionDto>> = _collections.asStateFlow()

    private val _storageBytes = MutableStateFlow(0L)
    val storageBytes: StateFlow<Long> = _storageBytes.asStateFlow()

    private val _wifiOnly = MutableStateFlow(true)
    val wifiOnly: StateFlow<Boolean> = _wifiOnly.asStateFlow()

    private val _activeStatus = MutableStateFlow<String?>(null)
    val activeStatus: StateFlow<String?> = _activeStatus.asStateFlow()

    private val _activeProgress = MutableStateFlow(0f)
    val activeProgress: StateFlow<Float> = _activeProgress.asStateFlow()

    fun init(context: Context) {
        loadWifiOnly(context)
        refresh()
    }

    fun loadWifiOnly(context: Context) {
        val prefs = context.applicationContext.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        _wifiOnly.value = prefs.getBoolean(KEY_WIFI_ONLY, _wifiOnly.value)
    }

    fun setWifiOnly(context: Context, enabled: Boolean) {
        _wifiOnly.value = enabled
        val prefs = context.applicationContext.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        prefs.edit().putBoolean(KEY_WIFI_ONLY, enabled).apply()
    }

    fun setProgress(status: String?, progress: Float) {
        _activeStatus.value = status
        _activeProgress.value = if (progress.isFinite()) progress.coerceIn(0f, 1f) else 0f
    }

    fun refresh() {
        scope.launch {
            refreshSync()
        }
    }

    private fun refreshSync() {
        try {
            val loadedTracks = offlineListTracks()
            val loadedCollections = offlineListCollections()
            val loadedBytes = offlineStorageBytes()
                .coerceAtMost(Long.MAX_VALUE.toULong())
                .toLong()
            _tracks.value = loadedTracks
            _collections.value = loadedCollections
            _storageBytes.value = loadedBytes
        } catch (t: Throwable) {
            Log.w(TAG, "Failed to refresh offline library", t)
        }
    }

    fun enqueueDownloadTrack(
        context: Context,
        trackId: String,
        title: String,
    ) {
        if (trackId.isBlank()) return
        val appContext = context.applicationContext
        val quality = SettingsRepository.settings.value.quality
        val flac = quality == 0.toUByte()
        val constraints = buildConstraints(appContext)

        val inputData = Data.Builder()
            .putString(DownloadWorker.KEY_MODE, DownloadWorker.MODE_TRACK)
            .putString(DownloadWorker.KEY_TRACK_ID, trackId)
            .putString(DownloadWorker.KEY_TITLE, title)
            .putInt(DownloadWorker.KEY_QUALITY, quality.toInt())
            .putBoolean(DownloadWorker.KEY_FLAC, flac)
            .build()

        val request = OneTimeWorkRequestBuilder<DownloadWorker>()
            .addTag(DownloadWorker.TAG)
            .setConstraints(constraints)
            .setInputData(inputData)
            .build()

        WorkManager.getInstance(appContext).enqueueUniqueWork(
            "offline_track_$trackId",
            ExistingWorkPolicy.KEEP,
            request,
        )
    }

    fun enqueueDownloadCollection(
        context: Context,
        key: String,
        title: String,
        subtitle: String,
        trackIds: List<String>,
    ) {
        val cleanedIds = trackIds.filter { it.isNotBlank() }.distinct()
        if (key.isBlank() || cleanedIds.isEmpty()) return

        val appContext = context.applicationContext
        val quality = SettingsRepository.settings.value.quality
        val flac = quality == 0.toUByte()
        val constraints = buildConstraints(appContext)

        val inputData = DownloadWorker.prepareCollectionInputData(
            context = appContext,
            collectionKey = key,
            title = title,
            subtitle = subtitle,
            trackIds = cleanedIds,
            quality = quality,
            flac = flac,
        )

        val request = OneTimeWorkRequestBuilder<DownloadWorker>()
            .addTag(DownloadWorker.TAG)
            .setConstraints(constraints)
            .setInputData(inputData)
            .build()

        WorkManager.getInstance(appContext).enqueueUniqueWork(
            "offline_collection_$key",
            ExistingWorkPolicy.REPLACE,
            request,
        )
    }

    fun cancelDownloads(context: Context) {
        WorkManager.getInstance(context.applicationContext).cancelAllWorkByTag(DownloadWorker.TAG)
        setProgress(null, 0f)
    }

    fun deleteTrack(trackId: String) {
        if (trackId.isBlank()) return
        scope.launch {
            try {
                offlineDeleteTrack(trackId)
                refreshSync()
            } catch (t: Throwable) {
                Log.w(TAG, "Failed to delete offline track '$trackId'", t)
            }
        }
    }

    fun deleteCollection(key: String, removeExclusive: Boolean) {
        if (key.isBlank()) return
        scope.launch {
            try {
                offlineDeleteCollection(key, removeExclusive)
                refreshSync()
            } catch (t: Throwable) {
                Log.w(TAG, "Failed to delete offline collection '$key'", t)
            }
        }
    }

    fun clearAll() {
        scope.launch {
            try {
                offlineClearAll()
                refreshSync()
            } catch (t: Throwable) {
                Log.w(TAG, "Failed to clear offline storage", t)
            }
        }
    }

    fun playCollection(
        key: String,
        title: String,
        trackIds: List<String>,
        startIndex: Int,
    ) {
        if (trackIds.isEmpty()) return
        val safeIndex = startIndex.coerceAtLeast(0).toUInt()
        scope.launch {
            try {
                offlinePlayCollection(key, title, trackIds, safeIndex)
            } catch (t: Throwable) {
                Log.w(TAG, "Failed to play offline collection '$key'", t)
            }
        }
    }

    fun isSaved(trackId: String): Boolean {
        if (trackId.isBlank()) return false
        return try {
            offlineIsSaved(trackId)
        } catch (t: Throwable) {
            Log.w(TAG, "offlineIsSaved failed for '$trackId'", t)
            false
        }
    }

    suspend fun exportTrackToMusic(
        context: Context,
        trackId: String,
        title: String,
        artist: String,
        album: String,
    ): Result<String> = withContext(Dispatchers.IO) {
        val quality = SettingsRepository.settings.value.quality
        val flac = quality == 0.toUByte()
        MediaStoreExporter.exportTrack(
            context = context.applicationContext,
            trackId = trackId,
            title = title,
            artist = artist,
            album = album,
            quality = quality,
            flac = flac,
        )
    }

    suspend fun recognize(
        samples: ShortArray,
        sampleRate: Int,
    ): RecognizedTrackDto? = withContext(Dispatchers.IO) {
        if (samples.isEmpty() || sampleRate <= 0) return@withContext null
        recognizePcmI16(samples.toList(), sampleRate.toUInt())
    }

    private fun buildConstraints(context: Context): Constraints {
        val prefs = context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        val unmeteredOnly = prefs.getBoolean(KEY_WIFI_ONLY, _wifiOnly.value)
        _wifiOnly.value = unmeteredOnly
        val networkType = if (unmeteredOnly) {
            NetworkType.UNMETERED
        } else {
            NetworkType.CONNECTED
        }
        return Constraints.Builder()
            .setRequiredNetworkType(networkType)
            .build()
    }
}
