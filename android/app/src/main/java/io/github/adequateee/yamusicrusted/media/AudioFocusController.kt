package io.github.adequateee.yamusicrusted.media

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.database.ContentObserver
import android.media.AudioAttributes
import android.media.AudioDeviceCallback
import android.media.AudioDeviceInfo
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import android.util.Log
import androidx.core.content.ContextCompat
import io.github.adequateee.yamusicrusted.core.PlayerRepository
import uniffi.yamusic.updateDeviceSampleRate
import java.util.concurrent.atomic.AtomicBoolean

class AudioFocusController(
    context: Context,
    private val isPlayingProvider: () -> Boolean,
) {
    private val appContext = context.applicationContext
    private val audioManager = appContext.getSystemService(Context.AUDIO_SERVICE) as AudioManager
    private val mainHandler = Handler(Looper.getMainLooper())
    private val released = AtomicBoolean(false)

    @Volatile
    private var hasFocus = false

    @Volatile
    private var resumeOnFocusGain = false

    private val focusChangeListener = AudioManager.OnAudioFocusChangeListener { focusChange ->
        when (focusChange) {
            AudioManager.AUDIOFOCUS_LOSS -> {
                hasFocus = false
                resumeOnFocusGain = false
                PlayerRepository.pause()
                abandonFocus()
            }

            AudioManager.AUDIOFOCUS_LOSS_TRANSIENT -> {
                hasFocus = false
                if (isPlayingProvider()) {
                    resumeOnFocusGain = true
                    PlayerRepository.pause()
                }
            }

            AudioManager.AUDIOFOCUS_LOSS_TRANSIENT_CAN_DUCK -> {
                PlayerRepository.duck(true)
            }

            AudioManager.AUDIOFOCUS_GAIN -> {
                hasFocus = true
                PlayerRepository.duck(false)
                if (resumeOnFocusGain) {
                    resumeOnFocusGain = false
                    PlayerRepository.play()
                }
            }
        }
    }

    private val focusRequest: AudioFocusRequest =
        AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
            .setAudioAttributes(
                AudioAttributes.Builder()
                    .setUsage(AudioAttributes.USAGE_MEDIA)
                    .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
                    .build(),
            )
            .setWillPauseWhenDucked(false)
            .setOnAudioFocusChangeListener(focusChangeListener, mainHandler)
            .build()

    private val becomingNoisyReceiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context?, intent: Intent?) {
            if (intent?.action == AudioManager.ACTION_AUDIO_BECOMING_NOISY) {
                resumeOnFocusGain = false
                PlayerRepository.pause()
            }
        }
    }

    private val deviceCallback = object : AudioDeviceCallback() {
        override fun onAudioDevicesAdded(addedDevices: Array<out AudioDeviceInfo>?) {
            syncOutputSampleRate()
        }

        override fun onAudioDevicesRemoved(removedDevices: Array<out AudioDeviceInfo>?) {
            syncOutputSampleRate()
        }
    }

    private val volumeObserver = object : ContentObserver(mainHandler) {
        override fun onChange(selfChange: Boolean) {
            syncSystemVolume()
        }

        override fun onChange(selfChange: Boolean, uri: Uri?) {
            syncSystemVolume()
        }
    }

    init {
        try {
            ContextCompat.registerReceiver(
                appContext,
                becomingNoisyReceiver,
                IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY),
                ContextCompat.RECEIVER_NOT_EXPORTED,
            )
        } catch (t: Throwable) {
            Log.w(TAG, "Failed to register ACTION_AUDIO_BECOMING_NOISY receiver", t)
        }

        try {
            audioManager.registerAudioDeviceCallback(deviceCallback, mainHandler)
        } catch (t: Throwable) {
            Log.w(TAG, "Failed to register AudioDeviceCallback", t)
        }

        try {
            appContext.contentResolver.registerContentObserver(
                Settings.System.CONTENT_URI,
                true,
                volumeObserver,
            )
        } catch (t: Throwable) {
            Log.w(TAG, "Failed to register volume ContentObserver", t)
        }

        syncSystemVolume()
    }

    fun hasAudioFocus(): Boolean = hasFocus

    fun willResumeOnFocusGain(): Boolean = resumeOnFocusGain

    fun requestFocus(): Boolean {
        if (released.get()) return false
        if (hasFocus) return true
        return try {
            val result = audioManager.requestAudioFocus(focusRequest)
            val granted = result == AudioManager.AUDIOFOCUS_REQUEST_GRANTED
            hasFocus = granted
            if (granted) {
                resumeOnFocusGain = false
            }
            granted
        } catch (t: Throwable) {
            Log.w(TAG, "Failed to request audio focus", t)
            false
        }
    }

    fun abandonFocus() {
        if (!hasFocus && !resumeOnFocusGain) return
        hasFocus = false
        resumeOnFocusGain = false
        try {
            audioManager.abandonAudioFocusRequest(focusRequest)
        } catch (t: Throwable) {
            Log.w(TAG, "Failed to abandon audio focus", t)
        }
    }

    fun release() {
        if (!released.compareAndSet(false, true)) return

        abandonFocus()

        try {
            appContext.unregisterReceiver(becomingNoisyReceiver)
        } catch (_: Throwable) {
        }

        try {
            audioManager.unregisterAudioDeviceCallback(deviceCallback)
        } catch (_: Throwable) {
        }

        try {
            appContext.contentResolver.unregisterContentObserver(volumeObserver)
        } catch (_: Throwable) {
        }
    }

    private fun syncOutputSampleRate() {
        val rate = try {
            audioManager.getProperty(AudioManager.PROPERTY_OUTPUT_SAMPLE_RATE)
                ?.toIntOrNull()
                ?.takeIf { it > 0 }
        } catch (_: Throwable) {
            null
        } ?: return

        try {
            updateDeviceSampleRate(rate.toUInt())
        } catch (t: Throwable) {
            Log.w(TAG, "Failed to update device sample rate to $rate", t)
        }
    }

    private fun syncSystemVolume() {
        try {
            val level = audioManager.getStreamVolume(AudioManager.STREAM_MUSIC)
            val max = audioManager.getStreamMaxVolume(AudioManager.STREAM_MUSIC)
            if (max > 0) {
                PlayerRepository.setSystemVolume(level, max)
            }
        } catch (t: Throwable) {
            Log.w(TAG, "Failed to sync STREAM_MUSIC volume", t)
        }
    }

    private companion object {
        const val TAG = "AudioFocusController"
    }
}
