package io.github.adequateee.yamusicrusted.core

import android.annotation.SuppressLint
import android.content.Context
import android.content.Intent
import android.media.AudioManager
import android.util.Log
import io.github.adequateee.yamusicrusted.media.MusicLibraryService
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.yamusic.AuthState
import uniffi.yamusic.MeterSnapshot
import uniffi.yamusic.PlayerObserver
import uniffi.yamusic.PlayerSnapshot
import uniffi.yamusic.RemoteObserver
import uniffi.yamusic.RemoteStateDto
import uniffi.yamusic.RepeatDto
import uniffi.yamusic.SourceDto
import uniffi.yamusic.VkPollResult
import uniffi.yamusic.VkQrSessionInfo
import uniffi.yamusic.YandexDeviceCode
import uniffi.yamusic.YandexPollResult
import uniffi.yamusic.authState as nativeAuthState
import uniffi.yamusic.playerCoverBytes
import uniffi.yamusic.playerDuck
import uniffi.yamusic.playerJumpQueue
import uniffi.yamusic.playerLeave
import uniffi.yamusic.playerMeter
import uniffi.yamusic.playerMoveQueue
import uniffi.yamusic.playerNext
import uniffi.yamusic.playerPause
import uniffi.yamusic.playerPlay
import uniffi.yamusic.playerPlayPause
import uniffi.yamusic.playerPrev
import uniffi.yamusic.playerRemoveQueue
import uniffi.yamusic.playerSeek
import uniffi.yamusic.playerSetRepeat
import uniffi.yamusic.playerSetShuffle
import uniffi.yamusic.playerSetSystemVolume
import uniffi.yamusic.playerSnapshot
import uniffi.yamusic.playerStartMixedWave
import uniffi.yamusic.playerStartVkMix
import uniffi.yamusic.playerStartWave
import uniffi.yamusic.playerToggleDislike
import uniffi.yamusic.playerToggleLike
import uniffi.yamusic.setPlayerObserver
import uniffi.yamusic.setRemoteObserver
import uniffi.yamusic.ynisonRemoteJumpQueue
import uniffi.yamusic.ynisonRemoteNext
import uniffi.yamusic.ynisonRemotePlayPause
import uniffi.yamusic.ynisonRemotePrev
import uniffi.yamusic.ynisonRemoteSeek
import uniffi.yamusic.ynisonRemoteSetForeground
import uniffi.yamusic.ynisonRemoteSetRepeat
import uniffi.yamusic.ynisonRemoteSetShuffle
import uniffi.yamusic.ynisonRemoteSetVolume
import uniffi.yamusic.ynisonRemoteState
import uniffi.yamusic.vkLogout as nativeVkLogout
import uniffi.yamusic.vkPollQrLogin as nativeVkPollQrLogin
import uniffi.yamusic.vkStartQrLogin as nativeVkStartQrLogin
import uniffi.yamusic.vkSubmitOtp as nativeVkSubmitOtp
import uniffi.yamusic.yandexLogout as nativeYandexLogout
import uniffi.yamusic.yandexPollLogin as nativeYandexPollLogin
import uniffi.yamusic.yandexStartLogin as nativeYandexStartLogin
import java.util.concurrent.atomic.AtomicBoolean

object PlayerRepository {
    private const val TAG = "PlayerRepository"
    private const val DEFAULT_COVER_SIZE_PX = 400

    @OptIn(ExperimentalCoroutinesApi::class)
    private val commandDispatcher = Dispatchers.IO.limitedParallelism(1)
    private val scope = CoroutineScope(SupervisorJob() + commandDispatcher)
    @SuppressLint("StaticFieldLeak")
    @Volatile
    private var appContext: Context? = null

    private val initialized = AtomicBoolean(false)

    private val _snapshot = MutableStateFlow<PlayerSnapshot?>(null)
    val snapshot: StateFlow<PlayerSnapshot?> = _snapshot.asStateFlow()

    private val _authState = MutableStateFlow(
        AuthState(
            yandexLoggedIn = false,
            yandexLogin = "",
            yandexUid = "",
            hasPlus = false,
            vkLoggedIn = false,
            vkName = "",
        ),
    )
    val authState: StateFlow<AuthState> = _authState.asStateFlow()

    private val _meter = MutableStateFlow(MeterSnapshot(energy = 0f, bass = 0f, beat = 0f))
    val meter: StateFlow<MeterSnapshot> = _meter.asStateFlow()

    private val _remoteState = MutableStateFlow(
        RemoteStateDto(
            connected = false,
            active = false,
            deviceId = "",
            deviceTitle = "",
            deviceKind = "",
            volume = 1f,
            track = null,
            playing = false,
            positionSec = 0f,
            durationSec = 0f,
            repeat = RepeatDto.OFF,
            shuffled = false,
            queue = emptyList(),
            queueIndex = 0u,
            devices = emptyList(),
            updatedAtMs = 0uL,
        ),
    )
    val remoteState: StateFlow<RemoteStateDto> = _remoteState.asStateFlow()

    // Strong reference prevents GC while Rust holds the callback interface handle.
    private val observer = object : PlayerObserver {
        override fun onStateChanged(snapshot: PlayerSnapshot) {
            _snapshot.value = snapshot
        }
    }

    private val remoteObserver = object : RemoteObserver {
        override fun onRemoteChanged(state: RemoteStateDto) {
            _remoteState.value = state
        }
    }

    fun isControllingRemote(
        snap: PlayerSnapshot? = _snapshot.value,
        remote: RemoteStateDto = _remoteState.value,
    ): Boolean {
        if (!remote.active || remote.track == null) return false
        if (snap?.playing == true) return false
        val isLocalVkOrOffline = snap?.source is SourceDto.VkMix ||
            snap?.source is SourceDto.MixedWave ||
            (snap?.source as? SourceDto.List)?.id?.startsWith("offline:") == true ||
            snap?.track?.isVk == true
        return !isLocalVkOrOffline
    }

    fun initialize(context: Context) {
        if (!initialized.compareAndSet(false, true)) return

        val appContext = context.applicationContext
        this.appContext = appContext
        try {
            setPlayerObserver(observer)
        } catch (t: Throwable) {
            Log.w(TAG, "Failed to register player observer", t)
        }

        try {
            setRemoteObserver(remoteObserver)
        } catch (t: Throwable) {
            Log.w(TAG, "Failed to register remote observer", t)
        }

        try {
            _snapshot.value = playerSnapshot()
        } catch (t: Throwable) {
            Log.w(TAG, "Failed to read initial player snapshot", t)
        }

        try {
            _remoteState.value = ynisonRemoteState()
        } catch (t: Throwable) {
            Log.w(TAG, "Failed to read initial remote state", t)
        }

        try {
            _authState.value = nativeAuthState()
        } catch (t: Throwable) {
            Log.w(TAG, "Failed to read initial auth state", t)
        }

        try {
            val audioManager = appContext.getSystemService(Context.AUDIO_SERVICE) as? AudioManager
            if (audioManager != null) {
                val level = audioManager.getStreamVolume(AudioManager.STREAM_MUSIC)
                val max = audioManager.getStreamMaxVolume(AudioManager.STREAM_MUSIC)
                if (max > 0) {
                    playerSetSystemVolume(level, max)
                }
            }
        } catch (t: Throwable) {
            Log.w(TAG, "Failed to sync initial system volume", t)
        }
    }

    fun playPause() {
        ensurePlaybackService()
        dispatch("playPause") { playerPlayPause() }
    }

    fun play() {
        ensurePlaybackService()
        dispatch("play") { playerPlay() }
    }

    fun pause() = dispatch("pause") { playerPause() }

    fun next() = dispatch("next") { playerNext() }

    fun prev() = dispatch("prev") { playerPrev() }

    fun seek(seconds: Float) = dispatch("seek") {
        playerSeek(seconds.coerceAtLeast(0f))
    }

    fun duck(ducked: Boolean) = dispatch("duck") { playerDuck(ducked) }

    fun setSystemVolume(level: Int, max: Int) {
        if (max <= 0) return
        dispatch("setSystemVolume") { playerSetSystemVolume(level, max) }
    }

    fun toggleLike() = dispatch("toggleLike") { playerToggleLike() }

    fun toggleDislike() = dispatch("toggleDislike") { playerToggleDislike() }

    fun startWave() {
        ensurePlaybackService()
        dispatch("startWave") { playerStartWave() }
    }

    fun startVkMix() {
        ensurePlaybackService()
        dispatch("startVkMix") { playerStartVkMix() }
    }

    fun startMixedWave() {
        ensurePlaybackService()
        dispatch("startMixedWave") { playerStartMixedWave() }
    }

    fun setRepeat(repeat: RepeatDto) = dispatch("setRepeat") { playerSetRepeat(repeat) }

    fun setShuffle(enabled: Boolean) = dispatch("setShuffle") { playerSetShuffle(enabled) }

    fun jumpQueue(index: Int) {
        if (index < 0) return
        dispatch("jumpQueue") { playerJumpQueue(index.toUInt()) }
    }

    fun moveQueue(from: Int, to: Int) {
        if (from < 0 || to < 0) return
        dispatch("moveQueue") { playerMoveQueue(from.toUInt(), to.toUInt()) }
    }

    fun removeQueue(index: Int) {
        if (index < 0) return
        dispatch("removeQueue") { playerRemoveQueue(index.toUInt()) }
    }

    fun leave() = dispatch("leave") { playerLeave() }

    fun setRemoteForeground(foreground: Boolean) = dispatch("setRemoteForeground") {
        ynisonRemoteSetForeground(foreground)
    }

    fun setRemoteVolume(deviceId: String, volume: Float) = dispatch("setRemoteVolume") {
        ynisonRemoteSetVolume(deviceId, volume.coerceIn(0f, 1f))
    }

    fun playPauseSmart() {
        if (isControllingRemote()) {
            dispatch("remotePlayPause") { ynisonRemotePlayPause() }
        } else {
            playPause()
        }
    }

    fun nextSmart() {
        if (isControllingRemote()) {
            dispatch("remoteNext") { ynisonRemoteNext() }
        } else {
            next()
        }
    }

    fun prevSmart() {
        if (isControllingRemote()) {
            dispatch("remotePrev") { ynisonRemotePrev() }
        } else {
            prev()
        }
    }

    fun seekSmart(seconds: Float) {
        if (isControllingRemote()) {
            dispatch("remoteSeek") { ynisonRemoteSeek(seconds.coerceAtLeast(0f)) }
        } else {
            seek(seconds)
        }
    }

    fun jumpQueueSmart(index: Int) {
        if (index < 0) return
        if (isControllingRemote()) {
            dispatch("remoteJumpQueue") { ynisonRemoteJumpQueue(index.toUInt()) }
        } else {
            jumpQueue(index)
        }
    }

    fun setRepeatSmart(repeat: RepeatDto) {
        if (isControllingRemote()) {
            dispatch("remoteSetRepeat") { ynisonRemoteSetRepeat(repeat) }
        } else {
            setRepeat(repeat)
        }
    }

    fun setShuffleSmart(enabled: Boolean) {
        if (isControllingRemote()) {
            dispatch("remoteSetShuffle") { ynisonRemoteSetShuffle(enabled) }
        } else {
            setShuffle(enabled)
        }
    }

    suspend fun fetchCoverBytes(
        coverUrl: String,
        sizePx: Int = DEFAULT_COVER_SIZE_PX,
    ): ByteArray? = withContext(Dispatchers.IO) {
        if (coverUrl.isBlank()) return@withContext null
        try {
            playerCoverBytes(coverUrl, sizePx.coerceAtLeast(1).toUInt())
        } catch (t: Throwable) {
            Log.w(TAG, "Failed to fetch cover bytes", t)
            null
        }
    }

    fun pollMeter() {
        try {
            _meter.value = playerMeter()
        } catch (t: Throwable) {
            Log.w(TAG, "Failed to poll audio meter", t)
        }
    }

    suspend fun yandexStartLogin(deviceName: String): YandexDeviceCode =
        withContext(Dispatchers.IO) {
            nativeYandexStartLogin(deviceName)
        }

    suspend fun yandexPollLogin(deviceCode: String): YandexPollResult =
        withContext(Dispatchers.IO) {
            val result = nativeYandexPollLogin(deviceCode)
            if (result is YandexPollResult.Done) {
                refreshAuthStateInternal()
                refreshSnapshotInternal()
            }
            result
        }

    suspend fun yandexLogout() = withContext(Dispatchers.IO) {
        nativeYandexLogout()
        refreshAuthStateInternal()
        refreshSnapshotInternal()
    }

    suspend fun vkStartQrLogin(): VkQrSessionInfo = withContext(Dispatchers.IO) {
        nativeVkStartQrLogin()
    }

    suspend fun vkPollQrLogin(sessionId: String): VkPollResult = withContext(Dispatchers.IO) {
        val result = nativeVkPollQrLogin(sessionId)
        if (result is VkPollResult.Done) {
            refreshAuthStateInternal()
            refreshSnapshotInternal()
        }
        result
    }

    suspend fun vkSubmitOtp(sessionId: String, code: String) = withContext(Dispatchers.IO) {
        nativeVkSubmitOtp(sessionId, code)
    }

    suspend fun vkLogout() = withContext(Dispatchers.IO) {
        nativeVkLogout()
        refreshAuthStateInternal()
        refreshSnapshotInternal()
    }

    suspend fun refreshAuthState(): AuthState = withContext(Dispatchers.IO) {
        refreshAuthStateInternal()
    }

    private fun refreshAuthStateInternal(): AuthState {
        val state = nativeAuthState()
        _authState.value = state
        return state
    }

    private fun refreshSnapshotInternal() {
        try {
            _snapshot.value = playerSnapshot()
        } catch (t: Throwable) {
            Log.w(TAG, "Failed to refresh player snapshot", t)
        }
    }

    private fun ensurePlaybackService() {
        val ctx = appContext ?: return
        try {
            ctx.startService(Intent(ctx, MusicLibraryService::class.java))
        } catch (t: Throwable) {
            Log.d(TAG, "Deferred MusicLibraryService start: ${t.message}")
        }
    }

    private fun dispatch(action: String, block: () -> Unit) {
        scope.launch {
            try {
                block()
            } catch (t: Throwable) {
                Log.w(TAG, "Player command '$action' failed", t)
            }
        }
    }
}
