package io.github.adequateee.yamusicrusted.widget

import android.content.Context
import android.util.Log
import androidx.glance.appwidget.updateAll
import java.util.concurrent.atomic.AtomicBoolean
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

object WidgetUpdater {
    private const val TAG = "WidgetUpdater"
    private const val DEBOUNCE_MS = 120L

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private val updatePending = AtomicBoolean(false)
    private val jobLock = Any()
    private var activeJob: Job? = null

    fun requestUpdate(context: Context) {
        val appContext = context.applicationContext
        updatePending.set(true)
        synchronized(jobLock) {
            if (activeJob?.isActive == true) {
                return
            }
            activeJob = scope.launch {
                try {
                    while (updatePending.getAndSet(false)) {
                        delay(DEBOUNCE_MS)
                        updatePending.set(false)
                        updateAll(appContext)
                    }
                } finally {
                    synchronized(jobLock) {
                        activeJob = null
                    }
                    if (updatePending.get()) {
                        requestUpdate(appContext)
                    }
                }
            }
        }
    }

    suspend fun updateAll(context: Context) {
        val appContext = context.applicationContext
        try {
            PlayerGlanceWidget().updateAll(appContext)
        } catch (e: CancellationException) {
            throw e
        } catch (t: Throwable) {
            Log.w(TAG, "Failed to update PlayerGlanceWidget", t)
        }
        try {
            WaveQuickGlanceWidget().updateAll(appContext)
        } catch (e: CancellationException) {
            throw e
        } catch (t: Throwable) {
            Log.w(TAG, "Failed to update WaveQuickGlanceWidget", t)
        }
    }
}
