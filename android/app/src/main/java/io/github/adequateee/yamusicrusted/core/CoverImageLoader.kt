package io.github.adequateee.yamusicrusted.core

import android.content.Context
import coil3.ImageLoader
import coil3.Uri
import coil3.decode.DataSource
import coil3.decode.ImageSource
import coil3.fetch.FetchResult
import coil3.fetch.Fetcher
import coil3.fetch.SourceFetchResult
import coil3.request.Options
import java.io.File
import java.security.MessageDigest
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import okio.Buffer
import okio.FileSystem
import okio.Path.Companion.toOkioPath

class VkCoverLookupFetcher(
    private val cacheDir: File,
    private val rawUrl: String,
    private val options: Options,
) : Fetcher {
    override suspend fun fetch(): FetchResult? = withContext(Dispatchers.IO) {
        val cacheFile = File(cacheDir, sha256Hex(rawUrl))
        if (cacheFile.isFile && cacheFile.length() in 1L..MAX_COVER_BYTES) {
            return@withContext SourceFetchResult(
                source = ImageSource(
                    file = cacheFile.toOkioPath(),
                    fileSystem = FileSystem.SYSTEM,
                ),
                mimeType = detectMimeType(cacheFile),
                dataSource = DataSource.DISK,
            )
        }

        val bytes = PlayerRepository.fetchCoverBytes(rawUrl, DEFAULT_LOOKUP_SIZE_PX)
            ?: return@withContext null
        if (bytes.isEmpty() || bytes.size > MAX_COVER_BYTES) {
            return@withContext null
        }

        writeCacheFileAtomically(cacheFile, bytes)

        SourceFetchResult(
            source = ImageSource(
                source = Buffer().write(bytes),
                fileSystem = options.fileSystem,
            ),
            mimeType = detectMimeType(bytes),
            dataSource = DataSource.NETWORK,
        )
    }

    class Factory(context: Context) : Fetcher.Factory<Uri> {
        private val vkCacheDir = File(context.applicationContext.cacheDir, CACHE_DIR_NAME).apply {
            mkdirs()
        }

        override fun create(
            data: Uri,
            options: Options,
            imageLoader: ImageLoader,
        ): Fetcher? {
            val raw = data.toString()
            if (!raw.startsWith(LOOKUP_PREFIX)) return null
            return VkCoverLookupFetcher(
                cacheDir = vkCacheDir,
                rawUrl = raw,
                options = options,
            )
        }
    }

    private fun writeCacheFileAtomically(target: File, bytes: ByteArray) {
        runCatching {
            target.parentFile?.mkdirs()
            val tmp = File(target.parentFile, "${target.name}.tmp")
            tmp.writeBytes(bytes)
            if (!tmp.renameTo(target)) {
                target.writeBytes(bytes)
                tmp.delete()
            }
        }
    }

    private fun detectMimeType(file: File): String? {
        val header = ByteArray(12)
        val read = runCatching {
            file.inputStream().use { it.read(header) }
        }.getOrDefault(0)
        return detectMimeType(header, read)
    }

    private fun detectMimeType(bytes: ByteArray, length: Int = bytes.size): String? {
        if (length >= 3 &&
            bytes[0] == 0xFF.toByte() &&
            bytes[1] == 0xD8.toByte() &&
            bytes[2] == 0xFF.toByte()
        ) {
            return "image/jpeg"
        }
        if (length >= 8 &&
            bytes[0] == 0x89.toByte() &&
            bytes[1] == 0x50.toByte() &&
            bytes[2] == 0x4E.toByte() &&
            bytes[3] == 0x47.toByte()
        ) {
            return "image/png"
        }
        if (length >= 12 &&
            bytes[0] == 'R'.code.toByte() &&
            bytes[1] == 'I'.code.toByte() &&
            bytes[2] == 'F'.code.toByte() &&
            bytes[3] == 'F'.code.toByte() &&
            bytes[8] == 'W'.code.toByte() &&
            bytes[9] == 'E'.code.toByte() &&
            bytes[10] == 'B'.code.toByte() &&
            bytes[11] == 'P'.code.toByte()
        ) {
            return "image/webp"
        }
        return null
    }

    private fun sha256Hex(input: String): String {
        val digest = MessageDigest.getInstance("SHA-256").digest(input.toByteArray(Charsets.UTF_8))
        val chars = CharArray(digest.size * 2)
        for (i in digest.indices) {
            val v = digest[i].toInt() and 0xFF
            chars[i * 2] = HEX_CHARS[v ushr 4]
            chars[i * 2 + 1] = HEX_CHARS[v and 0x0F]
        }
        return String(chars)
    }

    companion object {
        const val LOOKUP_PREFIX = "cover-lookup://"
        private const val CACHE_DIR_NAME = "vk_covers"
        private const val DEFAULT_LOOKUP_SIZE_PX = 400
        private const val MAX_COVER_BYTES = 10L * 1024L * 1024L
        private val HEX_CHARS = "0123456789abcdef".toCharArray()
    }
}
