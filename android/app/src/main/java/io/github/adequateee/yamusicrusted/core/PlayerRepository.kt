package io.github.adequateee.yamusicrusted.core

import android.content.Context
import android.media.AudioManager
import android.util.Log
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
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
import uniffi.yamusic.RepeatDto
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

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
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

    // Strong reference prevents GC while Rust holds the callback interface handle.
    private val observer = object : PlayerObserver {
        override fun onStateChanged(snapshot: PlayerSnapshot) {
            _snapshot.value = snapshot
        }
    }

    fun initialize(context: Context) {
        if (!initialized.compareAndSet(false, true)) return

        val appContext = context.applicationContext
        try {
            setPlayerObserver(observer)
        } catch (t: Throwable) {
            Log.w(TAG, "Failed to register player observer", t)
        }

        try {
            _snapshot.value = playerSnapshot()
        } catch (t: Throwable) {
            Log.w(TAG, "Failed to read initial player snapshot", t)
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

    fun playPause() = dispatch("playPause") { playerPlayPause() }

    fun play() = dispatch("play") { playerPlay() }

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

    fun startWave() = dispatch("startWave") { playerStartWave() }

    fun startVkMix() = dispatch("startVkMix") { playerStartVkMix() }

    fun startMixedWave() = dispatch("startMixedWave") { playerStartMixedWave() }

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
