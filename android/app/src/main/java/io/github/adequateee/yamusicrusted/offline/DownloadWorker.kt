package io.github.adequateee.yamusicrusted.offline

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.util.Log
import androidx.core.app.NotificationCompat
import androidx.work.CoroutineWorker
import androidx.work.Data
import androidx.work.ForegroundInfo
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import io.github.adequateee.yamusicrusted.MainActivity
import io.github.adequateee.yamusicrusted.core.OfflineRepository
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.isActive
import uniffi.yamusic.offlineDownloadTrack
import uniffi.yamusic.offlineSaveCollection
import java.io.File
import java.util.Locale

class DownloadWorker(
    appContext: Context,
    workerParams: WorkerParameters,
) : CoroutineWorker(appContext, workerParams) {

    private var foregroundActive = false

    override suspend fun doWork(): Result {
        val isRu = Locale.getDefault().language == "ru"
        ensureNotificationChannel(applicationContext)

        val mode = inputData.getString(KEY_MODE) ?: MODE_TRACK
        val title = inputData.getString(KEY_TITLE).orEmpty().ifBlank {
            if (isRu) "Загрузка трека" else "Downloading track"
        }
        val quality = inputData.getInt(KEY_QUALITY, 0).coerceIn(0, 2).toUByte()
        val flac = inputData.getBoolean(KEY_FLAC, quality == 0.toUByte())
        val trackIdsFilePath = inputData.getString(KEY_TRACK_IDS_FILE)

        return try {
            when (mode) {
                MODE_COLLECTION -> runCollectionDownload(
                    isRu = isRu,
                    collectionKey = inputData.getString(KEY_COLLECTION_KEY).orEmpty(),
                    title = title,
                    subtitle = inputData.getString(KEY_SUBTITLE).orEmpty(),
                    trackIdsFilePath = trackIdsFilePath,
                    quality = quality,
                    flac = flac,
                )

                else -> runSingleTrackDownload(
                    isRu = isRu,
                    trackId = inputData.getString(KEY_TRACK_ID).orEmpty(),
                    title = title,
                    quality = quality,
                    flac = flac,
                )
            }
        } catch (ce: CancellationException) {
            Log.d(TAG, "Download worker cancelled")
            throw ce
        } finally {
            if (!trackIdsFilePath.isNullOrBlank()) {
                try {
                    File(trackIdsFilePath).delete()
                } catch (_: Throwable) {
                }
            }
            if (!foregroundActive) {
                cancelFallbackNotification()
            }
            OfflineRepository.setProgress(null, 0f)
            OfflineRepository.refresh()
        }
    }

    private suspend fun runSingleTrackDownload(
        isRu: Boolean,
        trackId: String,
        title: String,
        quality: UByte,
        flac: Boolean,
    ): Result {
        if (trackId.isBlank()) {
            return Result.failure()
        }

        val status = if (isRu) "Загрузка: $title" else "Downloading: $title"
        OfflineRepository.setProgress(status, 0f)
        tryStartForeground(title, status, progress = 0, max = 0, isRu = isRu)

        if (isStopped || !currentCoroutineContext().isActive) {
            return Result.failure()
        }

        return try {
            offlineDownloadTrack(trackId, quality, flac)
            OfflineRepository.setProgress(status, 1f)
            Result.success()
        } catch (ce: CancellationException) {
            throw ce
        } catch (t: Throwable) {
            Log.w(TAG, "Failed to download track '$trackId'", t)
            Result.failure()
        }
    }

    private suspend fun runCollectionDownload(
        isRu: Boolean,
        collectionKey: String,
        title: String,
        subtitle: String,
        trackIdsFilePath: String?,
        quality: UByte,
        flac: Boolean,
    ): Result {
        if (collectionKey.isBlank()) {
            return Result.failure()
        }

        val trackIds = resolveTrackIds(trackIdsFilePath)
        if (trackIds.isEmpty()) {
            return Result.failure()
        }

        val total = trackIds.size
        val initialStatus = formatCollectionStatus(title, current = 0, total = total)
        OfflineRepository.setProgress(initialStatus, 0f)
        tryStartForeground(title, initialStatus, progress = 0, max = total, isRu = isRu)

        val downloadedIds = ArrayList<String>(total)
        val refreshStep = if (total <= 20) 1 else 3
        val ctx = currentCoroutineContext()

        for ((index, trackId) in trackIds.withIndex()) {
            if (isStopped || !ctx.isActive) {
                Log.d(TAG, "Collection '$collectionKey' download stopped at $index/$total")
                return Result.failure()
            }

            val stepStatus = formatCollectionStatus(title, current = index + 1, total = total)
            val fraction = index.toFloat() / total.toFloat()
            OfflineRepository.setProgress(stepStatus, fraction)
            updateNotification(title, stepStatus, progress = index, max = total, isRu = isRu)

            try {
                offlineDownloadTrack(trackId, quality, flac)
                downloadedIds.add(trackId)
                if ((index + 1) % refreshStep == 0) {
                    OfflineRepository.refresh()
                }
            } catch (ce: CancellationException) {
                throw ce
            } catch (t: Throwable) {
                Log.w(TAG, "Failed to download track '$trackId' in '$collectionKey'", t)
            }
        }

        if (isStopped || !ctx.isActive) {
            return Result.failure()
        }

        if (downloadedIds.isEmpty()) {
            return Result.failure()
        }

        return try {
            offlineSaveCollection(collectionKey, title, subtitle, downloadedIds)
            val doneStatus = formatCollectionStatus(title, current = total, total = total)
            OfflineRepository.setProgress(doneStatus, 1f)
            updateNotification(title, doneStatus, progress = total, max = total, isRu = isRu)
            Result.success()
        } catch (ce: CancellationException) {
            throw ce
        } catch (t: Throwable) {
            Log.w(TAG, "Failed to save offline collection '$collectionKey'", t)
            Result.failure()
        }
    }

    private fun resolveTrackIds(trackIdsFilePath: String?): List<String> {
        val fromInput = inputData.getStringArray(KEY_TRACK_IDS)
        if (!fromInput.isNullOrEmpty()) {
            return fromInput.filter { it.isNotBlank() }.distinct()
        }
        if (!trackIdsFilePath.isNullOrBlank()) {
            return try {
                val file = File(trackIdsFilePath)
                if (file.isFile) {
                    file.readLines()
                        .map { it.trim() }
                        .filter { it.isNotBlank() }
                        .distinct()
                } else {
                    emptyList()
                }
            } catch (t: Throwable) {
                Log.w(TAG, "Failed to read track IDs file '$trackIdsFilePath'", t)
                emptyList()
            }
        }
        return emptyList()
    }

    private suspend fun tryStartForeground(
        title: String,
        statusText: String,
        progress: Int,
        max: Int,
        isRu: Boolean,
    ) {
        val info = createForegroundInfo(title, statusText, progress, max, isRu)
        try {
            setForeground(info)
            foregroundActive = true
        } catch (ce: CancellationException) {
            throw ce
        } catch (t: Throwable) {
            foregroundActive = false
            Log.w(TAG, "Unable to promote DownloadWorker to foreground service", t)
            postFallbackNotification(info.notification)
        }
    }

    private fun updateNotification(
        title: String,
        statusText: String,
        progress: Int,
        max: Int,
        isRu: Boolean,
    ) {
        val notification = buildNotification(title, statusText, progress, max, isRu)
        postFallbackNotification(notification)
    }

    private fun postFallbackNotification(notification: Notification) {
        try {
            val manager = applicationContext.getSystemService(Context.NOTIFICATION_SERVICE)
                as? NotificationManager ?: return
            manager.notify(NOTIFICATION_ID, notification)
        } catch (t: Throwable) {
            Log.w(TAG, "Failed to update download notification", t)
        }
    }

    private fun cancelFallbackNotification() {
        try {
            val manager = applicationContext.getSystemService(Context.NOTIFICATION_SERVICE)
                as? NotificationManager ?: return
            manager.cancel(NOTIFICATION_ID)
        } catch (_: Throwable) {
        }
    }

    private fun createForegroundInfo(
        title: String,
        statusText: String,
        progress: Int,
        max: Int,
        isRu: Boolean,
    ): ForegroundInfo {
        val notification = buildNotification(title, statusText, progress, max, isRu)
        return if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            ForegroundInfo(
                NOTIFICATION_ID,
                notification,
                ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC,
            )
        } else {
            ForegroundInfo(NOTIFICATION_ID, notification)
        }
    }

    private fun buildNotification(
        title: String,
        statusText: String,
        progress: Int,
        max: Int,
        isRu: Boolean,
    ): Notification {
        val launchIntent = Intent(applicationContext, MainActivity::class.java).apply {
            flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
        }
        val contentIntent = PendingIntent.getActivity(
            applicationContext,
            0,
            launchIntent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        val cancelIntent = WorkManager.getInstance(applicationContext).createCancelPendingIntent(id)
        val cancelText = if (isRu) "Отмена" else "Cancel"

        return NotificationCompat.Builder(applicationContext, CHANNEL_ID)
            .setSmallIcon(android.R.drawable.stat_sys_download)
            .setContentTitle(title)
            .setContentText(statusText)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setSilent(true)
            .setProgress(max.coerceAtLeast(0), progress.coerceAtLeast(0), max <= 0)
            .setContentIntent(contentIntent)
            .addAction(android.R.drawable.ic_menu_close_clear_cancel, cancelText, cancelIntent)
            .build()
    }

    private fun formatCollectionStatus(
        title: String,
        current: Int,
        total: Int,
    ): String {
        val safeCurrent = current.coerceIn(0, total)
        return "$title ($safeCurrent/$total)"
    }

    companion object {
        const val TAG = "offline_download_worker"
        const val CHANNEL_ID = "offline_downloads"
        private const val NOTIFICATION_ID = 4102

        const val KEY_MODE = "mode"
        const val MODE_TRACK = "track"
        const val MODE_COLLECTION = "collection"

        const val KEY_TRACK_ID = "track_id"
        const val KEY_TRACK_IDS = "track_ids"
        const val KEY_TRACK_IDS_FILE = "track_ids_file"
        const val KEY_COLLECTION_KEY = "collection_key"
        const val KEY_TITLE = "title"
        const val KEY_SUBTITLE = "subtitle"
        const val KEY_QUALITY = "quality"
        const val KEY_FLAC = "flac"

        private const val INLINE_TRACK_IDS_LIMIT = 300
        private const val PENDING_IDS_DIR = "offline_pending"

        fun ensureNotificationChannel(context: Context) {
            val manager = context.getSystemService(Context.NOTIFICATION_SERVICE)
                as? NotificationManager ?: return
            if (manager.getNotificationChannel(CHANNEL_ID) != null) return

            val isRu = Locale.getDefault().language == "ru"
            val name = if (isRu) "Загрузки офлайн" else "Offline downloads"
            val channel = NotificationChannel(
                CHANNEL_ID,
                name,
                NotificationManager.IMPORTANCE_LOW,
            ).apply {
                setShowBadge(false)
            }
            manager.createNotificationChannel(channel)
        }

        fun prepareCollectionInputData(
            context: Context,
            collectionKey: String,
            title: String,
            subtitle: String,
            trackIds: List<String>,
            quality: UByte,
            flac: Boolean,
        ): Data {
            val builder = Data.Builder()
                .putString(KEY_MODE, MODE_COLLECTION)
                .putString(KEY_COLLECTION_KEY, collectionKey)
                .putString(KEY_TITLE, title)
                .putString(KEY_SUBTITLE, subtitle)
                .putInt(KEY_QUALITY, quality.toInt())
                .putBoolean(KEY_FLAC, flac)

            if (trackIds.size <= INLINE_TRACK_IDS_LIMIT) {
                builder.putStringArray(KEY_TRACK_IDS, trackIds.toTypedArray())
            } else {
                val safeKey = collectionKey.replace(Regex("""[^A-Za-z0-9._-]"""), "_")
                val dir = File(context.applicationContext.filesDir, PENDING_IDS_DIR)
                dir.mkdirs()
                val file = File(dir, "$safeKey.ids")
                file.writeText(trackIds.joinToString("\n"))
                builder.putString(KEY_TRACK_IDS_FILE, file.absolutePath)
            }

            return builder.build()
        }
    }
}
