package io.github.adequateee.yamusicrusted

import android.app.Application
import android.content.Context
import android.media.AudioManager
import android.util.Log
import coil3.ImageLoader
import coil3.PlatformContext
import coil3.SingletonImageLoader
import coil3.disk.DiskCache
import coil3.memory.MemoryCache
import coil3.request.crossfade
import io.github.adequateee.yamusicrusted.core.KeystoreSecrets
import io.github.adequateee.yamusicrusted.core.NativeBridge
import io.github.adequateee.yamusicrusted.core.OfflineRepository
import io.github.adequateee.yamusicrusted.core.OverridesRepository
import io.github.adequateee.yamusicrusted.core.PlayerRepository
import io.github.adequateee.yamusicrusted.core.VkCoverLookupFetcher
import java.io.File
import okio.Path.Companion.toOkioPath
import uniffi.yamusic.AppBootstrapInfo
import uniffi.yamusic.initApp

class App : Application(), SingletonImageLoader.Factory {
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
            OfflineRepository.init(this)
            OverridesRepository.load()
        } catch (t: Throwable) {
            Log.e(TAG, "Failed to initialize Rust core", t)
            bootstrap = null
            bootstrapError = t.message ?: t::class.java.simpleName
        }
    }

    override fun newImageLoader(context: PlatformContext): ImageLoader {
        return ImageLoader.Builder(context)
            .components {
                add(VkCoverLookupFetcher.Factory(context))
            }
            .memoryCache {
                MemoryCache.Builder()
                    .maxSizePercent(context, MEMORY_CACHE_PERCENT)
                    .build()
            }
            .diskCache {
                DiskCache.Builder()
                    .directory(File(context.cacheDir, IMAGE_DISK_CACHE_DIR).toOkioPath())
                    .maxSizeBytes(DISK_CACHE_MAX_BYTES)
                    .build()
            }
            .crossfade(true)
            .build()
    }

    companion object {
        private const val TAG = "YaMusicApp"
        private const val DEFAULT_SAMPLE_RATE = 48_000
        private const val MEMORY_CACHE_PERCENT = 0.25
        private const val IMAGE_DISK_CACHE_DIR = "coil_image_cache"
        private const val DISK_CACHE_MAX_BYTES = 128L * 1024L * 1024L

        @Volatile
        var bootstrap: AppBootstrapInfo? = null
            private set

        @Volatile
        var bootstrapError: String? = null
            private set
    }
}
