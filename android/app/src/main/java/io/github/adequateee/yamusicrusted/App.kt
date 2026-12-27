package io.github.adequateee.yamusicrusted

import android.app.Application
import android.content.Context
import android.media.AudioManager
import android.util.Log
import io.github.adequateee.yamusicrusted.core.KeystoreSecrets
import io.github.adequateee.yamusicrusted.core.NativeBridge
import io.github.adequateee.yamusicrusted.core.PlayerRepository
import uniffi.yamusic.AppBootstrapInfo
import uniffi.yamusic.initApp

class App : Application() {
    override fun onCreate() {
        super.onCreate()
        try {
            NativeBridge.initAndroidContext(this)
            val audioManager = getSystemService(Context.AUDIO_SERVICE) as? AudioManager
            val sampleRate = audioManager
                ?.getProperty(AudioManager.PROPERTY_OUTPUT_SAMPLE_RATE)
                ?.toIntOrNull()
                ?.takeIf { it > 0 }
                ?: DEFAULT_SAMPLE_RATE
            bootstrap = initApp(
                filesDir = filesDir.absolutePath,
                cacheDir = cacheDir.absolutePath,
                sampleRate = sampleRate.toUInt(),
                keystore = KeystoreSecrets(),
            )
            bootstrapError = null
            PlayerRepository.initialize(this)
        } catch (t: Throwable) {
            Log.e(TAG, "Failed to initialize Rust core", t)
            bootstrap = null
            bootstrapError = t.message ?: t::class.java.simpleName
        }
    }

    companion object {
        private const val TAG = "YaMusicApp"
        private const val DEFAULT_SAMPLE_RATE = 48_000

        @Volatile
        var bootstrap: AppBootstrapInfo? = null
            private set

        @Volatile
        var bootstrapError: String? = null
            private set
    }
}
