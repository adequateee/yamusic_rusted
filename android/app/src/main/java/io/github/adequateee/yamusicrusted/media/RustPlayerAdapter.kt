package io.github.adequateee.yamusicrusted.media

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.net.Uri
import android.os.Looper
import android.os.SystemClock
import androidx.annotation.OptIn
import androidx.media3.common.AudioAttributes
import androidx.media3.common.C
import androidx.media3.common.HeartRating
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.Player
import androidx.media3.common.SimpleBasePlayer
import androidx.media3.common.util.UnstableApi
import com.google.common.util.concurrent.Futures
import com.google.common.util.concurrent.ListenableFuture
import io.github.adequateee.yamusicrusted.core.PlayerRepository
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.yamusic.PlayerSnapshot
import uniffi.yamusic.RepeatDto
import uniffi.yamusic.TrackDto

internal fun resolveMedia3PlaybackState(hasTrack: Boolean, loading: Boolean): Pair<Int, Boolean> =
    when {
        !hasTrack -> Player.STATE_IDLE to false
        loading -> Player.STATE_BUFFERING to true
        else -> Player.STATE_READY to false
    }

@OptIn(UnstableApi::class)
class RustPlayerAdapter(
    private val audioFocus: AudioFocusController,
) : SimpleBasePlayer(Looper.getMainLooper()) {

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)

    private var currentSnapshot: PlayerSnapshot? = PlayerRepository.snapshot.value
    private var lastSnapshotPosMs: Long = snapshotPositionMs(currentSnapshot)
    private var lastSnapshotElapsedMs: Long = SystemClock.elapsedRealtime()

    private data class CachedCover(val bytes: ByteArray, val bitmap: Bitmap)

    private val coverCache = object : LinkedHashMap<String, CachedCover>(16, 0.75f, true) {
        override fun removeEldestEntry(eldest: MutableMap.MutableEntry<String, CachedCover>?): Boolean =
            size > MAX_COVER_CACHE_ENTRIES
    }

    private var cachedCoverTrackId: String? = null
    private var cachedCoverUrl: String? = null
    private var cachedCoverBytes: ByteArray? = null
    private var coverJob: Job? = null
    private var pendingCoverTrackId: String? = null
    private var pendingCoverTimeoutJob: Job? = null
    private var prefetchUrl: String? = null
    private var prefetchJob: Job? = null

    init {
        scope.launch {
            PlayerRepository.snapshot
                .filterNotNull()
                .collect { snapshot ->
                    currentSnapshot = snapshot
                    lastSnapshotPosMs = snapshotPositionMs(snapshot)
                    lastSnapshotElapsedMs = SystemClock.elapsedRealtime()
                    prefetchNextCover(snapshot.upcoming.firstOrNull())
                    handleTrackCoverAndInvalidate(snapshot)
                }
        }
    }

    fun getCachedBitmap(data: ByteArray): Bitmap? = synchronized(coverCache) {
        coverCache.values.firstOrNull { it.bytes === data || it.bytes.contentEquals(data) }?.bitmap
    }

    fun getCachedBitmap(uri: Uri): Bitmap? = synchronized(coverCache) {
        coverCache[uri.toString()]?.bitmap
    }

    override fun getState(): State {
        val snap = currentSnapshot
        val currentTrack = snap?.track
        val (playbackState, isLoading) = resolveMedia3PlaybackState(
            hasTrack = currentTrack != null,
            loading = snap?.loading == true,
        )
        val playWhenReady = snap != null && !snap.paused && (snap.playing || snap.loading)
        val repeatMode = when (snap?.repeat) {
            RepeatDto.ALL -> Player.REPEAT_MODE_ALL
            RepeatDto.ONE -> Player.REPEAT_MODE_ONE
            RepeatDto.OFF, null -> Player.REPEAT_MODE_OFF
        }
        val shuffleEnabled = snap?.shuffle == true

        val tracks = if (currentTrack == null) {
            emptyList()
        } else {
            buildList(1 + snap.upcoming.size) {
                add(currentTrack)
                addAll(snap.upcoming)
            }
        }

        val currentDurationMs = resolveDurationMs(currentTrack, snap)
        val playlist = tracks.mapIndexed { index, track ->
            val durationMs = if (index == 0) {
                currentDurationMs
            } else {
                track.durationMs.toLong().takeIf { it > 0L } ?: C.TIME_UNSET
            }
            val artwork = if (index == 0 && track.id == cachedCoverTrackId) {
                cachedCoverBytes
            } else {
                null
            }
            val title = formatTitle(track)
            val metadataBuilder = MediaMetadata.Builder()
                .setTitle(title)
                .setDisplayTitle(title)
                .setArtist(track.artists)
                .setSubtitle(track.artists)
                .setAlbumTitle(track.albumTitle)
                .setIsBrowsable(false)
                .setIsPlayable(true)
            if (index == 0) {
                metadataBuilder.setUserRating(HeartRating(snap?.liked == true))
            }
            if (durationMs != C.TIME_UNSET && durationMs > 0L) {
                metadataBuilder.setDurationMs(durationMs)
            }
            if (artwork != null && artwork.isNotEmpty()) {
                metadataBuilder.setArtworkData(artwork, MediaMetadata.PICTURE_TYPE_FRONT_COVER)
            }
            val coverUrl = track.coverUrl
            if (coverUrl != null && (coverUrl.startsWith("https://") || coverUrl.startsWith("http://"))) {
                metadataBuilder.setArtworkUri(Uri.parse(coverUrl))
            }
            val metadata = metadataBuilder.build()
            val mediaItem = MediaItem.Builder()
                .setMediaId(track.id)
                .setMediaMetadata(metadata)
                .build()
            val durationUs = if (durationMs != C.TIME_UNSET && durationMs > 0L) {
                durationMs * 1_000L
            } else {
                C.TIME_UNSET
            }
            MediaItemData.Builder("${track.id}#$index")
                .setMediaItem(mediaItem)
                .setMediaMetadata(metadata)
                .setDurationUs(durationUs)
                .build()
        }

        val basePosMs = lastSnapshotPosMs
        val baseElapsedMs = lastSnapshotElapsedMs
        val shouldExtrapolate = snap != null && snap.playing && !snap.paused && !snap.loading
        val positionSupplier = PositionSupplier {
            if (!shouldExtrapolate) {
                basePosMs
            } else {
                val elapsed = (SystemClock.elapsedRealtime() - baseElapsedMs).coerceAtLeast(0L)
                val extrapolated = basePosMs + elapsed
                if (currentDurationMs != C.TIME_UNSET && currentDurationMs > 0L) {
                    extrapolated.coerceAtMost(currentDurationMs)
                } else {
                    extrapolated
                }
            }
        }

        val stateBuilder = State.Builder()
            .setAvailableCommands(AVAILABLE_COMMANDS)
            .setAudioAttributes(MEDIA_AUDIO_ATTRIBUTES)
            .setPlaybackState(playbackState)
            .setPlayWhenReady(playWhenReady, Player.PLAY_WHEN_READY_CHANGE_REASON_USER_REQUEST)
            .setIsLoading(isLoading)
            .setVolume(1f)
            .setPlaylist(playlist)
            .setCurrentMediaItemIndex(if (playlist.isEmpty()) C.INDEX_UNSET else 0)
            .setContentPositionMs(positionSupplier)
            .setRepeatMode(repeatMode)
            .setShuffleModeEnabled(shuffleEnabled)
        playlist.firstOrNull()?.mediaMetadata?.let { stateBuilder.setPlaylistMetadata(it) }
        return stateBuilder.build()
    }

    override fun handleSetPlayWhenReady(playWhenReady: Boolean): ListenableFuture<*> {
        if (playWhenReady) {
            if (audioFocus.requestFocus()) {
                PlayerRepository.play()
            }
        } else {
            PlayerRepository.pause()
        }
        return Futures.immediateVoidFuture()
    }

    override fun handleSeek(
        mediaItemIndex: Int,
        positionMs: Long,
        seekCommand: Int,
    ): ListenableFuture<*> {
        when (seekCommand) {
            Player.COMMAND_SEEK_TO_NEXT,
            Player.COMMAND_SEEK_TO_NEXT_MEDIA_ITEM,
            -> PlayerRepository.next()

            Player.COMMAND_SEEK_TO_PREVIOUS,
            Player.COMMAND_SEEK_TO_PREVIOUS_MEDIA_ITEM,
            -> PlayerRepository.prev()

            Player.COMMAND_SEEK_TO_MEDIA_ITEM -> {
                if (mediaItemIndex > 0) {
                    PlayerRepository.jumpQueue(mediaItemIndex - 1)
                } else if (positionMs != C.TIME_UNSET) {
                    PlayerRepository.seek(positionMs.coerceAtLeast(0L) / 1000f)
                }
            }

            else -> {
                if (mediaItemIndex == 0 || mediaItemIndex == C.INDEX_UNSET) {
                    if (positionMs != C.TIME_UNSET) {
                        PlayerRepository.seek(positionMs.coerceAtLeast(0L) / 1000f)
                    }
                } else if (mediaItemIndex > 0) {
                    PlayerRepository.jumpQueue(mediaItemIndex - 1)
                }
            }
        }
        return Futures.immediateVoidFuture()
    }

    override fun handleSetRepeatMode(repeatMode: Int): ListenableFuture<*> {
        val repeat = when (repeatMode) {
            Player.REPEAT_MODE_ALL -> RepeatDto.ALL
            Player.REPEAT_MODE_ONE -> RepeatDto.ONE
            else -> RepeatDto.OFF
        }
        PlayerRepository.setRepeat(repeat)
        return Futures.immediateVoidFuture()
    }

    override fun handleSetShuffleModeEnabled(shuffleModeEnabled: Boolean): ListenableFuture<*> {
        PlayerRepository.setShuffle(shuffleModeEnabled)
        return Futures.immediateVoidFuture()
    }

    override fun handlePrepare(): ListenableFuture<*> {
        return Futures.immediateVoidFuture()
    }

    override fun handleStop(): ListenableFuture<*> {
        PlayerRepository.pause()
        audioFocus.abandonFocus()
        return Futures.immediateVoidFuture()
    }

    fun close() {
        coverJob?.cancel()
        coverJob = null
        pendingCoverTimeoutJob?.cancel()
        pendingCoverTimeoutJob = null
        pendingCoverTrackId = null
        prefetchJob?.cancel()
        prefetchJob = null
        prefetchUrl = null
        synchronized(coverCache) {
            coverCache.clear()
        }
        scope.cancel()
    }

    private fun getCachedCover(url: String?): CachedCover? {
        if (url.isNullOrBlank()) return null
        return synchronized(coverCache) { coverCache[url] }
    }

    private fun putCachedCover(url: String, cover: CachedCover) {
        synchronized(coverCache) {
            coverCache[url] = cover
        }
    }

    private suspend fun fetchAndDecodeCover(url: String): CachedCover? {
        val bytes = PlayerRepository.fetchCoverBytes(url, COVER_SIZE_PX) ?: return null
        if (bytes.isEmpty()) return null
        val bitmap = withContext(Dispatchers.IO) {
            BitmapFactory.decodeByteArray(bytes, 0, bytes.size)
        } ?: return null
        return CachedCover(bytes = bytes, bitmap = bitmap)
    }

    private fun prefetchNextCover(track: TrackDto?) {
        val url = track?.coverUrl
        if (url.isNullOrBlank() || getCachedCover(url) != null || url == prefetchUrl) {
            return
        }
        prefetchJob?.cancel()
        prefetchUrl = url
        prefetchJob = scope.launch {
            val cover = fetchAndDecodeCover(url)
            if (cover != null) {
                putCachedCover(url, cover)
            }
            if (prefetchUrl == url) {
                prefetchUrl = null
            }
        }
    }

    private fun handleTrackCoverAndInvalidate(snapshot: PlayerSnapshot) {
        val track = snapshot.track
        if (track == null) {
            coverJob?.cancel()
            coverJob = null
            pendingCoverTimeoutJob?.cancel()
            pendingCoverTimeoutJob = null
            pendingCoverTrackId = null
            cachedCoverTrackId = null
            cachedCoverUrl = null
            cachedCoverBytes = null
            invalidateState()
            return
        }

        val url = track.coverUrl
        if (track.id == cachedCoverTrackId && url == cachedCoverUrl) {
            if (pendingCoverTrackId == track.id) {
                if (snapshot.paused) {
                    pendingCoverTimeoutJob?.cancel()
                    pendingCoverTimeoutJob = null
                    pendingCoverTrackId = null
                    invalidateState()
                }
                return
            }
            invalidateState()
            return
        }

        cachedCoverTrackId = track.id
        cachedCoverUrl = url

        val cached = getCachedCover(url)
        if (cached != null) {
            coverJob?.cancel()
            coverJob = null
            pendingCoverTimeoutJob?.cancel()
            pendingCoverTimeoutJob = null
            pendingCoverTrackId = null
            cachedCoverBytes = cached.bytes
            invalidateState()
            return
        }

        if (url.isNullOrBlank()) {
            coverJob?.cancel()
            coverJob = null
            pendingCoverTimeoutJob?.cancel()
            pendingCoverTimeoutJob = null
            pendingCoverTrackId = null
            cachedCoverBytes = null
            invalidateState()
            return
        }

        coverJob?.cancel()
        pendingCoverTimeoutJob?.cancel()
        cachedCoverBytes = null
        val trackId = track.id
        pendingCoverTrackId = trackId

        pendingCoverTimeoutJob = scope.launch {
            delay(COVER_WAIT_TIMEOUT_MS)
            if (pendingCoverTrackId == trackId) {
                pendingCoverTrackId = null
                invalidateState()
            }
        }

        coverJob = scope.launch {
            val cover = fetchAndDecodeCover(url)
            if (cover != null) {
                putCachedCover(url, cover)
            }
            if (cachedCoverTrackId == trackId && cachedCoverUrl == url) {
                cachedCoverBytes = cover?.bytes
                pendingCoverTimeoutJob?.cancel()
                pendingCoverTimeoutJob = null
                pendingCoverTrackId = null
                invalidateState()
            }
        }
    }

    private fun formatTitle(track: TrackDto): String =
        if (track.version.isNotBlank()) "${track.title} (${track.version})" else track.title

    private fun snapshotPositionMs(snapshot: PlayerSnapshot?): Long {
        if (snapshot == null) return 0L
        return (snapshot.positionSec.coerceAtLeast(0f) * 1000f).toLong()
    }

    private fun resolveDurationMs(track: TrackDto?, snapshot: PlayerSnapshot?): Long {
        val trackMs = track?.durationMs?.toLong() ?: 0L
        if (trackMs > 0L) return trackMs
        val snapMs = ((snapshot?.durationSec ?: 0f).coerceAtLeast(0f) * 1000f).toLong()
        return if (snapMs > 0L) snapMs else C.TIME_UNSET
    }

    private companion object {
        const val COVER_SIZE_PX = 400
        const val MAX_COVER_CACHE_ENTRIES = 8
        const val COVER_WAIT_TIMEOUT_MS = 700L

        val MEDIA_AUDIO_ATTRIBUTES: AudioAttributes = AudioAttributes.Builder()
            .setUsage(C.USAGE_MEDIA)
            .setContentType(C.AUDIO_CONTENT_TYPE_MUSIC)
            .build()

        val AVAILABLE_COMMANDS: Player.Commands = Player.Commands.Builder()
            .addAll(
                Player.COMMAND_PLAY_PAUSE,
                Player.COMMAND_PREPARE,
                Player.COMMAND_STOP,
                Player.COMMAND_SEEK_TO_DEFAULT_POSITION,
                Player.COMMAND_SEEK_IN_CURRENT_MEDIA_ITEM,
                Player.COMMAND_SEEK_TO_NEXT,
                Player.COMMAND_SEEK_TO_PREVIOUS,
                Player.COMMAND_SEEK_TO_NEXT_MEDIA_ITEM,
                Player.COMMAND_SEEK_TO_PREVIOUS_MEDIA_ITEM,
                Player.COMMAND_SEEK_TO_MEDIA_ITEM,
                Player.COMMAND_GET_CURRENT_MEDIA_ITEM,
                Player.COMMAND_GET_TIMELINE,
                Player.COMMAND_GET_METADATA,
                Player.COMMAND_GET_AUDIO_ATTRIBUTES,
                Player.COMMAND_GET_VOLUME,
                Player.COMMAND_GET_DEVICE_VOLUME,
                Player.COMMAND_SET_SHUFFLE_MODE,
                Player.COMMAND_SET_REPEAT_MODE,
            )
            .build()
    }
}
