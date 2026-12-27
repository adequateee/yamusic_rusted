package io.github.adequateee.yamusicrusted.audio

import android.annotation.SuppressLint
import android.media.AudioFormat
import android.media.AudioRecord
import android.media.MediaRecorder
import android.util.Log
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.isActive
import kotlinx.coroutines.withContext
import java.util.Locale
import kotlin.math.sqrt

class MicRecorder {
    private val _amplitude = MutableStateFlow(0f)
    val amplitude: StateFlow<Float> = _amplitude.asStateFlow()

    @SuppressLint("MissingPermission")
    suspend fun recordSamples(durationMs: Long = DEFAULT_DURATION_MS): ShortArray =
        withContext(Dispatchers.IO) {
            if (durationMs <= 0L) {
                return@withContext ShortArray(0)
            }

            val isRu = Locale.getDefault().language == "ru"
            val targetSamples = ((SAMPLE_RATE.toLong() * durationMs) / 1_000L)
                .toInt()
                .coerceAtLeast(1)
            val minBufferBytes = AudioRecord.getMinBufferSize(
                SAMPLE_RATE,
                AudioFormat.CHANNEL_IN_MONO,
                AudioFormat.ENCODING_PCM_16BIT,
            )
            if (minBufferBytes <= 0) {
                val msg = if (isRu) {
                    "Микрофон недоступен на этом устройстве"
                } else {
                    "Microphone is unavailable on this device"
                }
                throw IllegalStateException(msg)
            }

            val chunkSamples = maxOf(MIN_READ_CHUNK_SAMPLES, minBufferBytes / BYTES_PER_SAMPLE)
            val bufferBytes = maxOf(minBufferBytes * 2, chunkSamples * BYTES_PER_SAMPLE)

            var recorder: AudioRecord? = null
            val result = ShortArray(targetSamples)
            var written = 0

            try {
                val created = try {
                    AudioRecord(
                        MediaRecorder.AudioSource.MIC,
                        SAMPLE_RATE,
                        AudioFormat.CHANNEL_IN_MONO,
                        AudioFormat.ENCODING_PCM_16BIT,
                        bufferBytes,
                    )
                } catch (se: SecurityException) {
                    val msg = if (isRu) {
                        "Нет разрешения на запись с микрофона"
                    } else {
                        "Microphone permission denied"
                    }
                    throw SecurityException(msg, se)
                }

                recorder = created
                if (created.state != AudioRecord.STATE_INITIALIZED) {
                    val msg = if (isRu) {
                        "Не удалось инициализировать микрофон"
                    } else {
                        "Failed to initialize microphone"
                    }
                    throw IllegalStateException(msg)
                }

                try {
                    created.startRecording()
                } catch (se: SecurityException) {
                    val msg = if (isRu) {
                        "Нет разрешения на запись с микрофона"
                    } else {
                        "Microphone permission denied"
                    }
                    throw SecurityException(msg, se)
                } catch (t: Throwable) {
                    val msg = if (isRu) {
                        "Не удалось начать запись с микрофона"
                    } else {
                        "Failed to start microphone recording"
                    }
                    throw IllegalStateException(msg, t)
                }

                if (created.recordingState != AudioRecord.RECORDSTATE_RECORDING) {
                    val msg = if (isRu) {
                        "Микрофон занят другим приложением"
                    } else {
                        "Microphone is busy"
                    }
                    throw IllegalStateException(msg)
                }

                val chunk = ShortArray(chunkSamples)
                val ctx = currentCoroutineContext()

                while (ctx.isActive && written < targetSamples) {
                    val toRead = minOf(chunk.size, targetSamples - written)
                    val readCount = created.read(chunk, 0, toRead)
                    if (readCount < 0) {
                        Log.w(TAG, "AudioRecord.read returned error code $readCount")
                        if (readCount == AudioRecord.ERROR_DEAD_OBJECT ||
                            readCount == AudioRecord.ERROR_INVALID_OPERATION
                        ) {
                            val msg = if (isRu) {
                                "Запись с микрофона прервана"
                            } else {
                                "Microphone recording was interrupted"
                            }
                            throw IllegalStateException(msg)
                        }
                        break
                    }
                    if (readCount == 0) {
                        delay(ZERO_READ_DELAY_MS)
                        continue
                    }

                    System.arraycopy(chunk, 0, result, written, readCount)
                    written += readCount
                    _amplitude.value = computeNormalizedRms(chunk, readCount)
                }

                if (!ctx.isActive) {
                    throw CancellationException("Recording cancelled")
                }

                if (written == result.size) result else result.copyOf(written)
            } finally {
                _amplitude.value = 0f
                recorder?.let { rec ->
                    try {
                        if (rec.recordingState == AudioRecord.RECORDSTATE_RECORDING) {
                            rec.stop()
                        }
                    } catch (t: Throwable) {
                        Log.w(TAG, "Failed to stop AudioRecord", t)
                    }
                    try {
                        rec.release()
                    } catch (t: Throwable) {
                        Log.w(TAG, "Failed to release AudioRecord", t)
                    }
                }
            }
        }

    private fun computeNormalizedRms(samples: ShortArray, count: Int): Float {
        if (count <= 0) return 0f
        var sumSq = 0.0
        for (i in 0 until count) {
            val normalized = samples[i].toDouble() / SHORT_FULL_SCALE
            sumSq += normalized * normalized
        }
        val rms = sqrt(sumSq / count.toDouble()).toFloat()
        return (rms * RMS_GAIN).coerceIn(0f, 1f)
    }

    companion object {
        private const val TAG = "MicRecorder"
        const val SAMPLE_RATE = 16_000
        const val DEFAULT_DURATION_MS = 7_000L
        private const val BYTES_PER_SAMPLE = 2
        private const val MIN_READ_CHUNK_SAMPLES = 1_024
        private const val ZERO_READ_DELAY_MS = 10L
        private const val SHORT_FULL_SCALE = 32_768.0
        private const val RMS_GAIN = 4.5f
    }
}
