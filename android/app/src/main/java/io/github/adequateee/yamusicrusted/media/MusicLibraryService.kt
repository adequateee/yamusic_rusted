package io.github.adequateee.yamusicrusted.media

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.net.wifi.WifiManager
import android.os.Build
import android.os.Bundle
import android.os.PowerManager
import android.util.Log
import androidx.annotation.OptIn
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.util.UnstableApi
import androidx.media3.session.CommandButton
import androidx.media3.session.DefaultMediaNotificationProvider
import androidx.media3.session.LibraryResult
import androidx.media3.session.MediaLibraryService
import androidx.media3.session.MediaSession
import androidx.media3.session.SessionCommand
import androidx.media3.session.SessionResult
import com.google.common.collect.ImmutableList
import com.google.common.util.concurrent.Futures
import com.google.common.util.concurrent.ListenableFuture
import io.github.adequateee.yamusicrusted.MainActivity
import io.github.adequateee.yamusicrusted.R
import io.github.adequateee.yamusicrusted.core.PlayerRepository
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch
import uniffi.yamusic.PlayerSnapshot
import java.util.Locale

@OptIn(UnstableApi::class)
class MusicLibraryService : MediaLibraryService() {

    private val serviceScope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)

    private lateinit var audioFocusController: AudioFocusController
    private lateinit var playerAdapter: RustPlayerAdapter
    private var mediaLibrarySession: MediaLibrarySession? = null

    private var wakeLock: PowerManager.WakeLock? = null
    private var wifiLock: WifiManager.WifiLock? = null

    private var lastLayoutLiked: Boolean? = null
    private var lastLayoutDisliked: Boolean? = null

    private val sessionCallback = object : MediaLibrarySession.Callback {
        override fun onConnect(
            session: MediaSession,
            controller: MediaSession.ControllerInfo,
        ): MediaSession.ConnectionResult {
            val sessionCommands =
                MediaSession.ConnectionResult.DEFAULT_SESSION_AND_LIBRARY_COMMANDS.buildUpon()
                    .add(LIKE_COMMAND)
                    .add(DISLIKE_COMMAND)
                    .build()
            return MediaSession.ConnectionResult.AcceptedResultBuilder(session)
                .setAvailableSessionCommands(sessionCommands)
                .build()
        }

        override fun onCustomCommand(
            session: MediaSession,
            controller: MediaSession.ControllerInfo,
            customCommand: SessionCommand,
            args: Bundle,
        ): ListenableFuture<SessionResult> {
            return when (customCommand.customAction) {
                ACTION_LIKE -> {
                    PlayerRepository.toggleLike()
                    Futures.immediateFuture(SessionResult(SessionResult.RESULT_SUCCESS))
                }

                ACTION_DISLIKE -> {
                    PlayerRepository.toggleDislike()
                    Futures.immediateFuture(SessionResult(SessionResult.RESULT_SUCCESS))
                }

                else -> super.onCustomCommand(session, controller, customCommand, args)
            }
        }

        override fun onGetLibraryRoot(
            session: MediaLibrarySession,
            browser: MediaSession.ControllerInfo,
            params: LibraryParams?,
        ): ListenableFuture<LibraryResult<MediaItem>> {
            val rootItem = MediaItem.Builder()
                .setMediaId(LIBRARY_ROOT_ID)
                .setMediaMetadata(
                    MediaMetadata.Builder()
                        .setTitle(getString(R.string.app_name))
                        .setIsBrowsable(true)
                        .setIsPlayable(false)
                        .setMediaType(MediaMetadata.MEDIA_TYPE_FOLDER_MIXED)
                        .build(),
                )
                .build()
            return Futures.immediateFuture(LibraryResult.ofItem(rootItem, params))
        }

        override fun onGetChildren(
            session: MediaLibrarySession,
            browser: MediaSession.ControllerInfo,
            parentId: String,
            page: Int,
            pageSize: Int,
            params: LibraryParams?,
        ): ListenableFuture<LibraryResult<ImmutableList<MediaItem>>> {
            return Futures.immediateFuture(LibraryResult.ofItemList(ImmutableList.of(), params))
        }
    }

    override fun onCreate() {
        super.onCreate()
        PlayerRepository.initialize(this)
        ensureNotificationChannel()
        setMediaNotificationProvider(
            DefaultMediaNotificationProvider.Builder(this)
                .setChannelId(PLAYBACK_CHANNEL_ID)
                .build(),
        )

        initLocks()

        audioFocusController = AudioFocusController(this) {
            val snap = PlayerRepository.snapshot.value
            snap != null && snap.playing && !snap.paused
        }
        playerAdapter = RustPlayerAdapter(audioFocusController)

        val sessionActivityIntent = Intent(this, MainActivity::class.java).apply {
            flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
        }
        val sessionActivity = PendingIntent.getActivity(
            this,
            0,
            sessionActivityIntent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )

        val session = MediaLibrarySession.Builder(this, playerAdapter, sessionCallback)
            .setSessionActivity(sessionActivity)
            .build()
        mediaLibrarySession = session

        updateCustomLayout(session, liked = false, disliked = false)

        serviceScope.launch {
            PlayerRepository.snapshot.collect { snapshot ->
                onSnapshotUpdated(snapshot)
            }
        }
    }

    override fun onGetSession(controllerInfo: MediaSession.ControllerInfo): MediaLibrarySession? =
        mediaLibrarySession

    override fun onTaskRemoved(rootIntent: Intent?) {
        val snap = PlayerRepository.snapshot.value
        val active = snap != null && (snap.playing || snap.loading) && !snap.paused
        if (!active) {
            stopSelf()
        }
    }

    override fun onDestroy() {
        serviceScope.cancel()
        PlayerRepository.leave()
        releaseLocks()
        if (::audioFocusController.isInitialized) {
            audioFocusController.release()
        }
        if (::playerAdapter.isInitialized) {
            playerAdapter.close()
        }
        mediaLibrarySession?.release()
        mediaLibrarySession = null
        super.onDestroy()
    }

    private fun onSnapshotUpdated(snapshot: PlayerSnapshot?) {
        val keepAwake = snapshot != null && (snapshot.playing || snapshot.loading) && !snapshot.paused
        if (keepAwake) {
            acquireLocks()
        } else {
            releaseLocks()
        }

        val session = mediaLibrarySession ?: return
        val liked = snapshot?.liked == true
        val disliked = snapshot?.disliked == true
        updateCustomLayout(session, liked = liked, disliked = disliked)
    }

    private fun updateCustomLayout(
        session: MediaLibrarySession,
        liked: Boolean,
        disliked: Boolean,
    ) {
        if (lastLayoutLiked == liked && lastLayoutDisliked == disliked) return
        lastLayoutLiked = liked
        lastLayoutDisliked = disliked

        val isRu = Locale.getDefault().language.equals("ru", ignoreCase = true)
        val likeLabel = if (isRu) {
            if (liked) "Убрать лайк" else "Нравится"
        } else {
            if (liked) "Unlike" else "Like"
        }
        val dislikeLabel = if (isRu) "Не нравится" else "Dislike"

        val likeIconConst = if (liked) {
            CommandButton.ICON_HEART_FILLED
        } else {
            CommandButton.ICON_HEART_UNFILLED
        }
        val likeIconRes = if (liked) {
            R.drawable.ic_media_liked
        } else {
            R.drawable.ic_media_like
        }

        val likeButton = CommandButton.Builder(likeIconConst)
            .setDisplayName(likeLabel)
            .setCustomIconResId(likeIconRes)
            .setSessionCommand(LIKE_COMMAND)
            .build()

        val dislikeButton = CommandButton.Builder(CommandButton.ICON_UNDEFINED)
            .setDisplayName(dislikeLabel)
            .setCustomIconResId(R.drawable.ic_media_dislike)
            .setSessionCommand(DISLIKE_COMMAND)
            .build()

        session.setCustomLayout(listOf(likeButton, dislikeButton))
    }

    private fun ensureNotificationChannel() {
        val manager = getSystemService(Context.NOTIFICATION_SERVICE) as? NotificationManager ?: return
        val isRu = Locale.getDefault().language.equals("ru", ignoreCase = true)
        val channelName = if (isRu) "Воспроизведение" else "Playback"
        val channel = NotificationChannel(
            PLAYBACK_CHANNEL_ID,
            channelName,
            NotificationManager.IMPORTANCE_LOW,
        ).apply {
            setShowBadge(false)
        }
        manager.createNotificationChannel(channel)
    }

    private fun initLocks() {
        try {
            val powerManager = getSystemService(Context.POWER_SERVICE) as? PowerManager
            wakeLock = powerManager?.newWakeLock(
                PowerManager.PARTIAL_WAKE_LOCK,
                "$packageName:playback",
            )?.apply {
                setReferenceCounted(false)
            }
        } catch (t: Throwable) {
            Log.w(TAG, "Failed to create WakeLock", t)
        }

        try {
            val wifiManager = applicationContext.getSystemService(Context.WIFI_SERVICE) as? WifiManager
            val wifiMode = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                WifiManager.WIFI_MODE_FULL_LOW_LATENCY
            } else {
                @Suppress("DEPRECATION")
                WifiManager.WIFI_MODE_FULL_HIGH_PERF
            }
            wifiLock = wifiManager?.createWifiLock(wifiMode, "$packageName:playback_wifi")?.apply {
                setReferenceCounted(false)
            }
        } catch (t: Throwable) {
            Log.w(TAG, "Failed to create WifiLock", t)
        }
    }

    private fun acquireLocks() {
        try {
            wakeLock?.let { lock ->
                if (!lock.isHeld) lock.acquire(MAX_WAKE_LOCK_MS)
            }
        } catch (t: Throwable) {
            Log.w(TAG, "Failed to acquire WakeLock", t)
        }

        try {
            wifiLock?.let { lock ->
                if (!lock.isHeld) lock.acquire()
            }
        } catch (t: Throwable) {
            Log.w(TAG, "Failed to acquire WifiLock", t)
        }
    }

    private fun releaseLocks() {
        try {
            wakeLock?.let { lock ->
                if (lock.isHeld) lock.release()
            }
        } catch (_: Throwable) {
        }

        try {
            wifiLock?.let { lock ->
                if (lock.isHeld) lock.release()
            }
        } catch (_: Throwable) {
        }
    }

    companion object {
        private const val TAG = "MusicLibraryService"
        private const val PLAYBACK_CHANNEL_ID = "music_playback"
        private const val LIBRARY_ROOT_ID = "root"
        private const val MAX_WAKE_LOCK_MS = 12L * 60L * 60L * 1_000L

        const val ACTION_LIKE = "io.github.adequateee.yamusicrusted.ACTION_LIKE"
        const val ACTION_DISLIKE = "io.github.adequateee.yamusicrusted.ACTION_DISLIKE"

        private val LIKE_COMMAND = SessionCommand(ACTION_LIKE, Bundle.EMPTY)
        private val DISLIKE_COMMAND = SessionCommand(ACTION_DISLIKE, Bundle.EMPTY)
    }
}
