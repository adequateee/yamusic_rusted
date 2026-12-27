package io.github.adequateee.yamusicrusted.widget

import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.os.Bundle
import android.util.Log
import androidx.core.content.ContextCompat
import androidx.glance.GlanceId
import androidx.glance.action.ActionParameters
import androidx.glance.appwidget.action.ActionCallback
import androidx.media3.session.MediaController
import androidx.media3.session.SessionCommand
import androidx.media3.session.SessionToken
import com.google.common.util.concurrent.ListenableFuture
import io.github.adequateee.yamusicrusted.core.PlayerRepository
import io.github.adequateee.yamusicrusted.media.MusicLibraryService
import java.util.concurrent.Executor
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import uniffi.yamusic.SourceDto
import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException

private const val TAG = "WidgetActionCallbacks"
private const val CONTROLLER_TIMEOUT_MS = 3_000L
private const val COMMAND_SETTLE_DELAY_MS = 180L

val KEY_TOGGLE_IF_WAVE = ActionParameters.Key<Boolean>("toggle_if_wave")

class PlayPauseAction : ActionCallback {
    override suspend fun onAction(
        context: Context,
        glanceId: GlanceId,
        parameters: ActionParameters,
    ) {
        val appContext = context.applicationContext
        PlayerRepository.initialize(appContext)
        val snap = PlayerRepository.snapshot.value
        if (snap?.track == null) {
            startWaveInternal(appContext)
        } else {
            val shouldPause = snap.playing && !snap.paused
            val handled = withMediaController(appContext) { controller ->
                if (shouldPause) {
                    controller.pause()
                } else {
                    controller.play()
                }
                delay(COMMAND_SETTLE_DELAY_MS)
            }
            if (!handled) {
                if (!shouldPause) {
                    tryStartPlaybackService(appContext)
                    PlayerRepository.play()
                } else {
                    PlayerRepository.pause()
                }
                delay(COMMAND_SETTLE_DELAY_MS)
            }
        }
        WidgetUpdater.updateAll(appContext)
    }
}

class NextAction : ActionCallback {
    override suspend fun onAction(
        context: Context,
        glanceId: GlanceId,
        parameters: ActionParameters,
    ) {
        val appContext = context.applicationContext
        PlayerRepository.initialize(appContext)
        val handled = withMediaController(appContext) { controller ->
            controller.seekToNext()
            delay(COMMAND_SETTLE_DELAY_MS)
        }
        if (!handled) {
            PlayerRepository.next()
            delay(COMMAND_SETTLE_DELAY_MS)
        }
        WidgetUpdater.updateAll(appContext)
    }
}

class PrevAction : ActionCallback {
    override suspend fun onAction(
        context: Context,
        glanceId: GlanceId,
        parameters: ActionParameters,
    ) {
        val appContext = context.applicationContext
        PlayerRepository.initialize(appContext)
        val handled = withMediaController(appContext) { controller ->
            controller.seekToPrevious()
            delay(COMMAND_SETTLE_DELAY_MS)
        }
        if (!handled) {
            PlayerRepository.prev()
            delay(COMMAND_SETTLE_DELAY_MS)
        }
        WidgetUpdater.updateAll(appContext)
    }
}

class ToggleLikeAction : ActionCallback {
    override suspend fun onAction(
        context: Context,
        glanceId: GlanceId,
        parameters: ActionParameters,
    ) {
        val appContext = context.applicationContext
        PlayerRepository.initialize(appContext)
        val handled = withMediaController(appContext) { controller ->
            val command = SessionCommand(MusicLibraryService.ACTION_LIKE, Bundle.EMPTY)
            controller.sendCustomCommand(command, Bundle.EMPTY).awaitOn(ContextCompat.getMainExecutor(appContext))
        }
        if (!handled) {
            PlayerRepository.toggleLike()
            delay(COMMAND_SETTLE_DELAY_MS)
        }
        WidgetUpdater.updateAll(appContext)
    }
}

class StartWaveAction : ActionCallback {
    override suspend fun onAction(
        context: Context,
        glanceId: GlanceId,
        parameters: ActionParameters,
    ) {
        val appContext = context.applicationContext
        PlayerRepository.initialize(appContext)
        val toggleIfWave = parameters[KEY_TOGGLE_IF_WAVE] == true
        val snap = PlayerRepository.snapshot.value
        val isWaveActive = snap != null && snap.track != null && snap.source is SourceDto.Wave
        if (toggleIfWave && isWaveActive) {
            val shouldPause = snap.playing && !snap.paused
            val handled = withMediaController(appContext) { controller ->
                if (shouldPause) {
                    controller.pause()
                } else {
                    controller.play()
                }
                delay(COMMAND_SETTLE_DELAY_MS)
            }
            if (!handled) {
                if (shouldPause) {
                    PlayerRepository.pause()
                } else {
                    tryStartPlaybackService(appContext)
                    PlayerRepository.play()
                }
                delay(COMMAND_SETTLE_DELAY_MS)
            }
        } else {
            startWaveInternal(appContext)
        }
        WidgetUpdater.updateAll(appContext)
    }
}

private suspend fun startWaveInternal(context: Context) {
    // Bind via MediaController first to bring MusicLibraryService up cleanly on Android 14/15.
    val bound = withMediaController(context) {
        PlayerRepository.startWave()
        delay(COMMAND_SETTLE_DELAY_MS)
    }
    if (!bound) {
        tryStartPlaybackService(context)
        PlayerRepository.startWave()
        delay(COMMAND_SETTLE_DELAY_MS)
    }
}

private fun tryStartPlaybackService(context: Context) {
    try {
        val serviceIntent = Intent(context, MusicLibraryService::class.java)
        ContextCompat.startForegroundService(context, serviceIntent)
    } catch (t: Throwable) {
        Log.w(TAG, "Failed to start MusicLibraryService in foreground", t)
    }
}

private suspend fun withMediaController(
    context: Context,
    block: suspend (MediaController) -> Unit,
): Boolean {
    val executor = ContextCompat.getMainExecutor(context)
    val token = SessionToken(context, ComponentName(context, MusicLibraryService::class.java))
    var future: ListenableFuture<MediaController>? = null
    return try {
        val controller = withTimeoutOrNull(CONTROLLER_TIMEOUT_MS) {
            withContext(Dispatchers.Main.immediate) {
                val created = MediaController.Builder(context, token).buildAsync()
                future = created
                created.awaitOn(executor)
            }
        } ?: return false
        withContext(Dispatchers.Main.immediate) {
            block(controller)
        }
        true
    } catch (e: CancellationException) {
        throw e
    } catch (t: Throwable) {
        Log.w(TAG, "MediaController action failed", t)
        false
    } finally {
        future?.let { f ->
            withContext(Dispatchers.Main.immediate) {
                try {
                    MediaController.releaseFuture(f)
                } catch (_: Throwable) {
                }
            }
        }
    }
}

private suspend fun <T> ListenableFuture<T>.awaitOn(executor: Executor): T =
    suspendCancellableCoroutine { cont ->
        addListener(
            {
                if (cont.isCancelled) return@addListener
                try {
                    cont.resume(get())
                } catch (t: Throwable) {
                    cont.resumeWithException(t.cause ?: t)
                }
            },
            executor,
        )
        cont.invokeOnCancellation {
            cancel(false)
        }
    }
