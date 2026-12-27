package io.github.adequateee.yamusicrusted.core

import android.content.Context
import android.os.SystemClock
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import java.util.concurrent.atomic.AtomicBoolean

object SleepTimerManager {
    sealed interface SleepTimerState {
        data object Off : SleepTimerState
        data class Countdown(val remainingSec: Int) : SleepTimerState
        data object AfterTrack : SleepTimerState
    }

    private const val TICK_INTERVAL_MS = 500L

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private val attached = AtomicBoolean(false)

    private val _state = MutableStateFlow<SleepTimerState>(SleepTimerState.Off)
    val state: StateFlow<SleepTimerState> = _state.asStateFlow()

    @Volatile
    private var armedTrackId: String? = null

    private var countdownJob: Job? = null

    fun attach(context: Context) {
        @Suppress("UNUSED_VARIABLE")
        val appContext = context.applicationContext
        if (!attached.compareAndSet(false, true)) return

        scope.launch {
            PlayerRepository.snapshot.collect { snapshot ->
                if (_state.value !is SleepTimerState.AfterTrack) return@collect

                val currentId = snapshot?.track?.id?.takeIf { it.isNotBlank() }
                val expectedId = armedTrackId

                if (expectedId == null) {
                    if (currentId != null) {
                        armedTrackId = currentId
                    }
                    return@collect
                }

                if (currentId != expectedId) {
                    armedTrackId = null
                    _state.value = SleepTimerState.Off
                    PlayerRepository.pause()
                }
            }
        }
    }

    fun setMinutes(minutes: Int) {
        if (minutes <= 0) {
            cancel()
            return
        }

        countdownJob?.cancel()
        armedTrackId = null

        val durationMs = minutes.toLong() * 60_000L
        val deadlineMs = SystemClock.elapsedRealtime() + durationMs
        _state.value = SleepTimerState.Countdown(minutes * 60)

        countdownJob = scope.launch {
            while (isActive) {
                val remainingMs = deadlineMs - SystemClock.elapsedRealtime()
                if (remainingMs <= 0L) {
                    _state.value = SleepTimerState.Off
                    PlayerRepository.pause()
                    break
                }
                val remainingSec = ((remainingMs + 999L) / 1000L).toInt().coerceAtLeast(1)
                val current = _state.value
                if (current !is SleepTimerState.Countdown || current.remainingSec != remainingSec) {
                    _state.value = SleepTimerState.Countdown(remainingSec)
                }
                delay(minOf(TICK_INTERVAL_MS, remainingMs))
            }
        }
    }

    fun setAfterTrack() {
        countdownJob?.cancel()
        countdownJob = null
        armedTrackId = PlayerRepository.snapshot.value?.track?.id?.takeIf { it.isNotBlank() }
        _state.value = SleepTimerState.AfterTrack
    }

    fun cancel() {
        countdownJob?.cancel()
        countdownJob = null
        armedTrackId = null
        _state.value = SleepTimerState.Off
    }
}
