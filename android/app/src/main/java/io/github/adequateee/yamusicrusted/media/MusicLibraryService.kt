package io.github.adequateee.yamusicrusted.media

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.net.Uri
import android.net.wifi.WifiManager
import android.os.Build
import android.os.Bundle
import android.os.PowerManager
import android.util.Log
import androidx.annotation.OptIn
import androidx.media3.common.HeartRating
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.Rating
import androidx.media3.common.util.BitmapLoader
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.DataSourceBitmapLoader
import androidx.media3.session.CacheBitmapLoader
import androidx.media3.session.CommandButton
import androidx.media3.session.DefaultMediaNotificationProvider
import androidx.media3.session.LibraryResult
import androidx.media3.session.MediaLibraryService
import androidx.media3.session.MediaSession
import androidx.media3.session.SessionCommand
import androidx.media3.session.SessionError
import androidx.media3.session.SessionResult
import com.google.common.collect.ImmutableList
import com.google.common.util.concurrent.Futures
import com.google.common.util.concurrent.ListenableFuture
import com.google.common.util.concurrent.SettableFuture
import io.github.adequateee.yamusicrusted.MainActivity
import io.github.adequateee.yamusicrusted.R
import io.github.adequateee.yamusicrusted.core.PlayerRepository
import io.github.adequateee.yamusicrusted.widget.WidgetUpdater
import kotlinx.coroutines.CancellationException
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
    private val browseTree by lazy {
        AutoBrowseTree(rootTitle = getString(R.string.app_name))
    }

    private var wakeLock: PowerManager.WakeLock? = null
    private var wifiLock: WifiManager.WifiLock? = null

    private var lastLayoutLiked: Boolean? = null
    private var lastLayoutDisliked: Boolean? = null
    private var wasActivelyPlaying = false

    private val sessionCallback = object : MediaLibrarySession.Callback {
        override fun onConnect(
            session: MediaSession,
            controller: MediaSession.ControllerInfo,
        ): MediaSession.ConnectionResult {
            val sessionCommands =
                MediaSession.ConnectionResult.DEFAULT_SESSION_AND_LIBRARY_COMMANDS.buildUpon()
                    .add(SessionCommand(SessionCommand.COMMAND_CODE_SESSION_SET_RATING))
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

        override fun onSetRating(
            session: MediaSession,
            controller: MediaSession.ControllerInfo,
            rating: Rating,
        ): ListenableFuture<SessionResult> = applyHeartRating(rating)

        override fun onSetRating(
            session: MediaSession,
            controller: MediaSession.ControllerInfo,
            mediaId: String,
            rating: Rating,
        ): ListenableFuture<SessionResult> {
            val currentId = PlayerRepository.snapshot.value?.track?.id
            if (currentId != null && mediaId != currentId) {
                return Futures.immediateFuture(SessionResult(SessionError.ERROR_NOT_SUPPORTED))
            }
            return applyHeartRating(rating)
        }

        override fun onGetLibraryRoot(
            session: MediaLibrarySession,
            browser: MediaSession.ControllerInfo,
            params: LibraryParams?,
        ): ListenableFuture<LibraryResult<MediaItem>> {
            return Futures.immediateFuture(LibraryResult.ofItem(browseTree.rootItem(), params))
        }

        override fun onGetChildren(
            session: MediaLibrarySession,
            browser: MediaSession.ControllerInfo,
            parentId: String,
            page: Int,
            pageSize: Int,
            params: LibraryParams?,
        ): ListenableFuture<LibraryResult<ImmutableList<MediaItem>>> {
            val future = SettableFuture.create<LibraryResult<ImmutableList<MediaItem>>>()
            serviceScope.launch(Dispatchers.IO) {
                try {
                    val items = browseTree.getChildren(parentId)
                    future.set(LibraryResult.ofItemList(ImmutableList.copyOf(items), params))
                } catch (e: CancellationException) {
                    future.cancel(true)
                    throw e
                } catch (t: Throwable) {
                    Log.w(TAG, "Auto onGetChildren failed for $parentId", t)
                    future.set(LibraryResult.ofItemList(ImmutableList.of(), params))
                }
            }
            return future
        }

        override fun onGetItem(
            session: MediaLibrarySession,
            browser: MediaSession.ControllerInfo,
            mediaId: String,
        ): ListenableFuture<LibraryResult<MediaItem>> {
            val future = SettableFuture.create<LibraryResult<MediaItem>>()
            serviceScope.launch(Dispatchers.IO) {
                try {
                    val item = browseTree.getItem(mediaId)
                    if (item != null) {
                        future.set(LibraryResult.ofItem(item, null))
                    } else {
                        future.set(LibraryResult.ofError(SessionError.ERROR_BAD_VALUE))
                    }
                } catch (e: CancellationException) {
                    future.cancel(true)
                    throw e
                } catch (t: Throwable) {
                    Log.w(TAG, "Auto onGetItem failed for $mediaId", t)
                    future.set(LibraryResult.ofError(SessionError.ERROR_UNKNOWN))
                }
            }
            return future
        }

        override fun onSearch(
            session: MediaLibrarySession,
            browser: MediaSession.ControllerInfo,
            query: String,
            params: LibraryParams?,
        ): ListenableFuture<LibraryResult<Void>> {
            val future = SettableFuture.create<LibraryResult<Void>>()
            serviceScope.launch(Dispatchers.IO) {
                try {
                    val results = browseTree.search(query)
                    session.notifySearchResultChanged(browser, query, results.size, params)
                    future.set(LibraryResult.ofVoid(params))
                } catch (e: CancellationException) {
                    future.cancel(true)
                    throw e
                } catch (t: Throwable) {
                    Log.w(TAG, "Auto onSearch failed for $query", t)
                    session.notifySearchResultChanged(browser, query, 0, params)
                    future.set(LibraryResult.ofVoid(params))
                }
            }
            return future
        }

        override fun onGetSearchResult(
            session: MediaLibrarySession,
            browser: MediaSession.ControllerInfo,
            query: String,
            page: Int,
            pageSize: Int,
            params: LibraryParams?,
        ): ListenableFuture<LibraryResult<ImmutableList<MediaItem>>> {
            val future = SettableFuture.create<LibraryResult<ImmutableList<MediaItem>>>()
            serviceScope.launch(Dispatchers.IO) {
                try {
                    val results = browseTree.search(query)
                    future.set(LibraryResult.ofItemList(ImmutableList.copyOf(results), params))
                } catch (e: CancellationException) {
                    future.cancel(true)
                    throw e
                } catch (t: Throwable) {
                    Log.w(TAG, "Auto onGetSearchResult failed for $query", t)
                    future.set(LibraryResult.ofItemList(ImmutableList.of(), params))
                }
            }
            return future
        }

        override fun onAddMediaItems(
            mediaSession: MediaSession,
            controller: MediaSession.ControllerInfo,
            mediaItems: MutableList<MediaItem>,
        ): ListenableFuture<MutableList<MediaItem>> {
            val firstId = mediaItems.firstOrNull()?.mediaId.orEmpty()
            if (firstId.isNotBlank()) {
                serviceScope.launch(Dispatchers.IO) {
                    try {
                        browseTree.playMediaId(firstId)
                    } catch (e: CancellationException) {
                        throw e
                    } catch (t: Throwable) {
                        Log.w(TAG, "Auto playMediaId failed for $firstId", t)
                    }
                }
            }
            return Futures.immediateFuture(mediaItems)
        }

        override fun onSetMediaItems(
            mediaSession: MediaSession,
            controller: MediaSession.ControllerInfo,
            mediaItems: MutableList<MediaItem>,
            startIndex: Int,
            startPositionMs: Long,
        ): ListenableFuture<MediaSession.MediaItemsWithStartPosition> {
            val targetId = mediaItems.getOrNull(startIndex)?.mediaId
                ?: mediaItems.firstOrNull()?.mediaId.orEmpty()
            if (targetId.isNotBlank()) {
                serviceScope.launch(Dispatchers.IO) {
                    try {
                        browseTree.playMediaId(targetId)
                    } catch (e: CancellationException) {
                        throw e
                    } catch (t: Throwable) {
                        Log.w(TAG, "Auto setMediaItems failed for $targetId", t)
                    }
                }
            }
            val safeIndex = if (mediaItems.isEmpty()) 0 else startIndex.coerceIn(0, mediaItems.lastIndex)
            return Futures.immediateFuture(
                MediaSession.MediaItemsWithStartPosition(
                    mediaItems,
                    safeIndex,
                    startPositionMs.coerceAtLeast(0L),
                ),
            )
        }
    }

    override fun onCreate() {
        super.onCreate()
        PlayerRepository.initialize(this)
        ensureNotificationChannel()
        setMediaNotificationProvider(
            DefaultMediaNotificationProvider.Builder(this)
                .setChannelId(PLAYBACK_CHANNEL_ID)
                .build()
                .apply {
                    setSmallIcon(R.drawable.ic_notification_music)
                },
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

        val fallbackBitmapLoader = CacheBitmapLoader(DataSourceBitmapLoader(this))
        val sessionBitmapLoader = object : BitmapLoader {
            override fun supportsMimeType(mimeType: String): Boolean =
                fallbackBitmapLoader.supportsMimeType(mimeType)

            override fun decodeBitmap(data: ByteArray): ListenableFuture<Bitmap> {
                playerAdapter.getCachedBitmap(data)?.let { return Futures.immediateFuture(it) }
                return fallbackBitmapLoader.decodeBitmap(data)
            }

            override fun loadBitmap(uri: Uri): ListenableFuture<Bitmap> {
                playerAdapter.getCachedBitmap(uri)?.let { return Futures.immediateFuture(it) }
                return fallbackBitmapLoader.loadBitmap(uri)
            }
        }

        val session = MediaLibrarySession.Builder(this, playerAdapter, sessionCallback)
            .setId("yamusic_rusted")
            .setBitmapLoader(sessionBitmapLoader)
            .setSessionActivity(sessionActivity)
            .build()
        mediaLibrarySession = session
        addSession(session)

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
        val activeLocal = snapshot != null && (snapshot.playing || snapshot.loading) && !snapshot.paused
        if (::audioFocusController.isInitialized) {
            if (activeLocal && !audioFocusController.hasAudioFocus()) {
                val granted = audioFocusController.requestFocus()
                if (!granted) {
                    PlayerRepository.pause()
                }
            } else if (!activeLocal && wasActivelyPlaying && !audioFocusController.willResumeOnFocusGain()) {
                audioFocusController.abandonFocus()
            }
        }
        val previouslyActive = wasActivelyPlaying
        wasActivelyPlaying = activeLocal

        if (activeLocal) {
            acquireLocks()
        } else {
            releaseLocks()
        }

        val session = mediaLibrarySession ?: return
        val liked = snapshot?.liked == true
        val disliked = snapshot?.disliked == true
        updateCustomLayout(session, liked = liked, disliked = disliked)
        if (activeLocal && !previouslyActive) {
            onUpdateNotification(session, true)
        }
        WidgetUpdater.requestUpdate(this)
    }

    private fun applyHeartRating(rating: Rating): ListenableFuture<SessionResult> {
        val heart = rating as? HeartRating
            ?: return Futures.immediateFuture(SessionResult(SessionError.ERROR_NOT_SUPPORTED))
        val desired = heart.isRated && heart.isHeart
        val currentlyLiked = PlayerRepository.snapshot.value?.liked == true
        if (desired != currentlyLiked) {
            PlayerRepository.toggleLike()
        }
        return Futures.immediateFuture(SessionResult(SessionResult.RESULT_SUCCESS))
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
