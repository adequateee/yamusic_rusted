package io.github.adequateee.yamusicrusted.offline

import android.content.ContentValues
import android.content.Context
import android.net.Uri
import android.os.Environment
import android.provider.MediaStore
import android.util.Log
import uniffi.yamusic.exportTrackToTemp
import java.io.File
import java.util.Locale

object MediaStoreExporter {
    private const val TAG = "MediaStoreExporter"
    private const val EXPORT_SUBDIR = "Яндекс Музыка"
    private const val DEFAULT_EXT = "mp3"
    private const val COPY_BUFFER_BYTES = 64 * 1024
    private const val MAX_BASE_NAME_LENGTH = 120

    private val INVALID_FILE_CHARS = Regex("""[\\/:*?"<>|\u0000-\u001F]""")
    private val MULTI_SPACE_REGEX = Regex("""\s+""")

    fun exportTrack(
        context: Context,
        trackId: String,
        title: String,
        artist: String,
        album: String,
        quality: UByte,
        flac: Boolean,
    ): Result<String> {
        val isRu = Locale.getDefault().language == "ru"
        var tempFile: File? = null
        var insertedUri: Uri? = null
        val resolver = context.applicationContext.contentResolver

        return try {
            val tempPath = exportTrackToTemp(trackId, quality, flac)
            val file = File(tempPath)
            tempFile = file
            if (!file.isFile || file.length() <= 0L) {
                val msg = if (isRu) {
                    "Не удалось подготовить файл трека"
                } else {
                    "Failed to prepare track file"
                }
                return Result.failure(IllegalStateException(msg))
            }

            val ext = file.extension.lowercase(Locale.ROOT).ifBlank { DEFAULT_EXT }
            val mimeType = mimeTypeForExtension(ext)
            val displayName = buildDisplayName(trackId, title, artist, ext)
            val relativePath = "${Environment.DIRECTORY_MUSIC}/$EXPORT_SUBDIR"

            val values = ContentValues().apply {
                put(MediaStore.Audio.Media.DISPLAY_NAME, displayName)
                put(MediaStore.Audio.Media.TITLE, title.ifBlank { displayName.substringBeforeLast('.') })
                if (artist.isNotBlank()) {
                    put(MediaStore.Audio.Media.ARTIST, artist)
                }
                if (album.isNotBlank()) {
                    put(MediaStore.Audio.Media.ALBUM, album)
                }
                put(MediaStore.Audio.Media.MIME_TYPE, mimeType)
                put(MediaStore.Audio.Media.RELATIVE_PATH, relativePath)
                put(MediaStore.Audio.Media.IS_PENDING, 1)
            }

            val collection = MediaStore.Audio.Media.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY)
            val uri = resolver.insert(collection, values) ?: run {
                val msg = if (isRu) {
                    "Не удалось создать запись в MediaStore"
                } else {
                    "Failed to create MediaStore entry"
                }
                return Result.failure(IllegalStateException(msg))
            }
            insertedUri = uri

            val outputStream = resolver.openOutputStream(uri, "w") ?: run {
                val msg = if (isRu) {
                    "Не удалось открыть поток записи в Music"
                } else {
                    "Failed to open output stream in Music"
                }
                throw IllegalStateException(msg)
            }

            outputStream.use { out ->
                file.inputStream().buffered(COPY_BUFFER_BYTES).use { input ->
                    val buffer = ByteArray(COPY_BUFFER_BYTES)
                    while (true) {
                        val read = input.read(buffer)
                        if (read <= 0) break
                        out.write(buffer, 0, read)
                    }
                    out.flush()
                }
            }

            val publishValues = ContentValues().apply {
                put(MediaStore.Audio.Media.IS_PENDING, 0)
            }
            resolver.update(uri, publishValues, null, null)
            insertedUri = null

            Result.success("$relativePath/$displayName")
        } catch (t: Throwable) {
            Log.w(TAG, "Failed to export track '$trackId' to MediaStore", t)
            insertedUri?.let { orphan ->
                try {
                    resolver.delete(orphan, null, null)
                } catch (deleteError: Throwable) {
                    Log.w(TAG, "Failed to remove pending MediaStore entry", deleteError)
                }
            }
            Result.failure(t)
        } finally {
            tempFile?.let { file ->
                try {
                    if (file.exists()) {
                        file.delete()
                    }
                } catch (deleteError: Throwable) {
                    Log.w(TAG, "Failed to delete temp export file", deleteError)
                }
            }
        }
    }

    private fun mimeTypeForExtension(ext: String): String = when (ext.lowercase(Locale.ROOT)) {
        "mp3" -> "audio/mpeg"
        "flac" -> "audio/flac"
        "m4a" -> "audio/mp4"
        "aac" -> "audio/aac"
        else -> "audio/mpeg"
    }

    private fun buildDisplayName(
        trackId: String,
        title: String,
        artist: String,
        ext: String,
    ): String {
        val rawBase = when {
            artist.isNotBlank() && title.isNotBlank() -> "$artist - $title"
            title.isNotBlank() -> title
            artist.isNotBlank() -> "$artist - $trackId"
            else -> trackId
        }
        val cleaned = rawBase
            .replace(INVALID_FILE_CHARS, "_")
            .replace(MULTI_SPACE_REGEX, " ")
            .trim(' ', '.', '_')
            .take(MAX_BASE_NAME_LENGTH)
            .ifBlank { "track_${trackId.replace(INVALID_FILE_CHARS, "_")}" }
        return "$cleaned.$ext"
    }
}
