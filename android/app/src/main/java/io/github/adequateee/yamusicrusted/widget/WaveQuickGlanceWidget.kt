package io.github.adequateee.yamusicrusted.widget

import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color as AndroidColor
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.RectF
import android.graphics.Shader
import android.net.Uri
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.glance.ColorFilter
import androidx.glance.GlanceId
import androidx.glance.GlanceModifier
import androidx.glance.Image
import androidx.glance.ImageProvider
import androidx.glance.action.actionParametersOf
import androidx.glance.action.clickable
import androidx.glance.appwidget.GlanceAppWidget
import androidx.glance.appwidget.SizeMode
import androidx.glance.appwidget.action.actionRunCallback
import androidx.glance.appwidget.action.actionStartActivity
import androidx.glance.appwidget.appWidgetBackground
import androidx.glance.appwidget.cornerRadius
import androidx.glance.appwidget.provideContent
import androidx.glance.background
import androidx.glance.layout.Alignment
import androidx.glance.layout.Box
import androidx.glance.layout.Column
import androidx.glance.layout.ContentScale
import androidx.glance.layout.Row
import androidx.glance.layout.Spacer
import androidx.glance.layout.fillMaxSize
import androidx.glance.layout.fillMaxWidth
import androidx.glance.layout.height
import androidx.glance.layout.padding
import androidx.glance.layout.size
import androidx.glance.layout.width
import androidx.glance.text.FontWeight
import androidx.glance.text.Text
import androidx.glance.text.TextStyle
import androidx.glance.unit.ColorProvider
import io.github.adequateee.yamusicrusted.MainActivity
import io.github.adequateee.yamusicrusted.R
import io.github.adequateee.yamusicrusted.core.PlayerRepository
import java.util.Locale
import uniffi.yamusic.SourceDto

class WaveQuickGlanceWidget : GlanceAppWidget() {

    override val sizeMode: SizeMode = SizeMode.Responsive(setOf(TILE_SIZE))

    override suspend fun provideGlance(context: Context, id: GlanceId) {
        val appContext = context.applicationContext
        PlayerRepository.initialize(appContext)
        val snapshot = PlayerRepository.snapshot.value
        val isWavePlaying = snapshot != null &&
            snapshot.source is SourceDto.Wave &&
            snapshot.playing &&
            !snapshot.paused
        val trackTitle = if (snapshot?.source is SourceDto.Wave) {
            snapshot.track?.title?.takeIf { it.isNotBlank() }
        } else {
            null
        }
        val isRu = Locale.getDefault().language.equals("ru", ignoreCase = true)
        val strings = if (isRu) RU_STRINGS else EN_STRINGS

        val recognizeIntent = Intent(
            Intent.ACTION_VIEW,
            Uri.parse(RECOGNIZE_URI),
            appContext,
            MainActivity::class.java,
        ).apply {
            flags = Intent.FLAG_ACTIVITY_NEW_TASK or
                Intent.FLAG_ACTIVITY_SINGLE_TOP or
                Intent.FLAG_ACTIVITY_CLEAR_TOP
        }

        val bgBitmap = getOrCreateTileBackground(isWavePlaying)
        val waveAction = actionRunCallback<StartWaveAction>(
            actionParametersOf(KEY_TOGGLE_IF_WAVE to true),
        )

        provideContent {
            Box(
                modifier = GlanceModifier
                    .fillMaxSize()
                    .appWidgetBackground()
                    .cornerRadius(TILE_CORNER_DP.dp)
                    .clickable(waveAction),
                contentAlignment = Alignment.Center,
            ) {
                Image(
                    provider = ImageProvider(bgBitmap),
                    contentDescription = null,
                    contentScale = ContentScale.FillBounds,
                    modifier = GlanceModifier.fillMaxSize(),
                )
                Column(
                    modifier = GlanceModifier
                        .fillMaxSize()
                        .padding(12.dp),
                ) {
                    Row(
                        modifier = GlanceModifier.fillMaxWidth(),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Image(
                            provider = ImageProvider(R.drawable.ic_launcher_logo),
                            contentDescription = strings.title,
                            contentScale = ContentScale.Fit,
                            modifier = GlanceModifier.size(28.dp),
                        )
                        Spacer(modifier = GlanceModifier.defaultWeight())
                        Box(
                            modifier = GlanceModifier
                                .size(30.dp)
                                .cornerRadius(15.dp)
                                .background(Color(0x38000000))
                                .clickable(actionStartActivity(recognizeIntent)),
                            contentAlignment = Alignment.Center,
                        ) {
                            Image(
                                provider = ImageProvider(android.R.drawable.ic_btn_speak_now),
                                contentDescription = strings.recognizeCd,
                                colorFilter = ColorFilter.tint(ColorProvider(Color.White)),
                                modifier = GlanceModifier.size(16.dp),
                            )
                        }
                    }

                    Spacer(modifier = GlanceModifier.defaultWeight())

                    Column(modifier = GlanceModifier.fillMaxWidth()) {
                        Text(
                            text = strings.title,
                            style = TextStyle(
                                color = ColorProvider(ON_WAVE_DARK),
                                fontSize = 15.sp,
                                fontWeight = FontWeight.Bold,
                            ),
                            maxLines = 1,
                        )
                        Spacer(modifier = GlanceModifier.height(2.dp))
                        Text(
                            text = trackTitle ?: if (isWavePlaying) strings.playing else strings.subtitle,
                            style = TextStyle(
                                color = ColorProvider(Color(0xCC141414)),
                                fontSize = 11.sp,
                            ),
                            maxLines = 1,
                        )
                        Spacer(modifier = GlanceModifier.height(8.dp))
                        Row(
                            modifier = GlanceModifier.fillMaxWidth(),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Row(
                                modifier = GlanceModifier
                                    .cornerRadius(16.dp)
                                    .background(ON_WAVE_DARK)
                                    .padding(horizontal = 10.dp, vertical = 5.dp),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                Image(
                                    provider = ImageProvider(
                                        if (isWavePlaying) {
                                            android.R.drawable.ic_media_pause
                                        } else {
                                            android.R.drawable.ic_media_play
                                        },
                                    ),
                                    contentDescription = if (isWavePlaying) strings.pauseCd else strings.playCd,
                                    colorFilter = ColorFilter.tint(ColorProvider(YANDEX_YELLOW)),
                                    modifier = GlanceModifier.size(14.dp),
                                )
                                Spacer(modifier = GlanceModifier.width(4.dp))
                                Text(
                                    text = if (isWavePlaying) strings.pauseLabel else strings.playLabel,
                                    style = TextStyle(
                                        color = ColorProvider(YANDEX_YELLOW),
                                        fontSize = 11.sp,
                                        fontWeight = FontWeight.Bold,
                                    ),
                                    maxLines = 1,
                                )
                            }
                        }
                    }
                }
            }
        }
    }

    private fun getOrCreateTileBackground(active: Boolean): Bitmap {
        synchronized(cacheLock) {
            val cached = if (active) cachedActiveBg else cachedIdleBg
            if (cached != null) return cached
        }
        val size = 200
        val cornerPx = 36f
        val bitmap = Bitmap.createBitmap(size, size, Bitmap.Config.ARGB_8888)
        val canvas = Canvas(bitmap)
        val colors = if (active) {
            intArrayOf(
                AndroidColor.rgb(255, 224, 77),
                AndroidColor.rgb(255, 162, 24),
                AndroidColor.rgb(255, 94, 0),
            )
        } else {
            intArrayOf(
                AndroidColor.rgb(255, 219, 77),
                AndroidColor.rgb(255, 180, 38),
                AndroidColor.rgb(232, 118, 12),
            )
        }
        val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            shader = LinearGradient(
                0f,
                0f,
                size.toFloat(),
                size.toFloat(),
                colors,
                floatArrayOf(0f, 0.58f, 1f),
                Shader.TileMode.CLAMP,
            )
        }
        canvas.drawRoundRect(RectF(0f, 0f, size.toFloat(), size.toFloat()), cornerPx, cornerPx, paint)

        val borderPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            style = Paint.Style.STROKE
            strokeWidth = 2f
            color = AndroidColor.argb(64, 255, 255, 255)
        }
        canvas.drawRoundRect(RectF(1f, 1f, size - 1f, size - 1f), cornerPx - 1f, cornerPx - 1f, borderPaint)

        synchronized(cacheLock) {
            if (active) {
                cachedActiveBg = bitmap
            } else {
                cachedIdleBg = bitmap
            }
        }
        return bitmap
    }

    private data class WaveTileStrings(
        val title: String,
        val subtitle: String,
        val playing: String,
        val playLabel: String,
        val pauseLabel: String,
        val playCd: String,
        val pauseCd: String,
        val recognizeCd: String,
    )

    companion object {
        val TILE_SIZE = DpSize(120.dp, 120.dp)

        private const val TILE_CORNER_DP = 22
        private const val RECOGNIZE_URI = "yamusicrusted://recognize"

        private val YANDEX_YELLOW = Color(0xFFFFDB4D)
        private val ON_WAVE_DARK = Color(0xFF16130B)

        private val cacheLock = Any()
        private var cachedIdleBg: Bitmap? = null
        private var cachedActiveBg: Bitmap? = null

        private val RU_STRINGS = WaveTileStrings(
            title = "Моя волна",
            subtitle = "Поток музыки",
            playing = "Сейчас играет",
            playLabel = "Слушать",
            pauseLabel = "Пауза",
            playCd = "Запустить волну",
            pauseCd = "Пауза",
            recognizeCd = "Распознать трек",
        )

        private val EN_STRINGS = WaveTileStrings(
            title = "My Wave",
            subtitle = "Personal stream",
            playing = "Playing now",
            playLabel = "Play",
            pauseLabel = "Pause",
            playCd = "Start Wave",
            pauseCd = "Pause",
            recognizeCd = "Recognize track",
        )
    }
}
