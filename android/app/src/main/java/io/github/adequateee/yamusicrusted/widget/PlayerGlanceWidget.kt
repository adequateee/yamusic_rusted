package io.github.adequateee.yamusicrusted.widget

import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.BitmapShader
import android.graphics.Canvas
import android.graphics.Color as AndroidColor
import android.graphics.LinearGradient
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.RectF
import android.graphics.Shader
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.glance.ColorFilter
import androidx.glance.GlanceId
import androidx.glance.GlanceModifier
import androidx.glance.Image
import androidx.glance.ImageProvider
import androidx.glance.LocalSize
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
import uniffi.yamusic.PlayerSnapshot
import uniffi.yamusic.SourceDto
import uniffi.yamusic.TrackDto

class PlayerGlanceWidget : GlanceAppWidget() {

    override val sizeMode: SizeMode = SizeMode.Responsive(
        setOf(COMPACT_SIZE, EXPANDED_SIZE),
    )

    override suspend fun provideGlance(context: Context, id: GlanceId) {
        val appContext = context.applicationContext
        PlayerRepository.initialize(appContext)
        val snapshot = PlayerRepository.snapshot.value
        val track = snapshot?.track
        val coverBitmap = if (track != null) {
            loadRoundedCover(track.id, track.coverUrl)
        } else {
            null
        }
        val isRu = Locale.getDefault().language.equals("ru", ignoreCase = true)
        val openAppIntent = Intent(appContext, MainActivity::class.java).apply {
            flags = Intent.FLAG_ACTIVITY_NEW_TASK or
                Intent.FLAG_ACTIVITY_SINGLE_TOP or
                Intent.FLAG_ACTIVITY_CLEAR_TOP
        }

        provideContent {
            val size = LocalSize.current
            val isExpanded = size.height >= EXPANDED_SIZE.height
            val accentArgb = resolveAccentArgb(track)
            val bgBitmap = getOrCreateCardBackground(accentArgb = accentArgb, isExpanded = isExpanded)
            val strings = if (isRu) RU_STRINGS else EN_STRINGS

            if (track == null || snapshot == null) {
                EmptyPlayerContent(
                    bgBitmap = bgBitmap,
                    openAppIntent = openAppIntent,
                    strings = strings,
                    isExpanded = isExpanded,
                )
            } else if (isExpanded) {
                ExpandedPlayerContent(
                    snapshot = snapshot,
                    track = track,
                    coverBitmap = coverBitmap,
                    bgBitmap = bgBitmap,
                    openAppIntent = openAppIntent,
                    strings = strings,
                )
            } else {
                CompactPlayerContent(
                    snapshot = snapshot,
                    track = track,
                    coverBitmap = coverBitmap,
                    bgBitmap = bgBitmap,
                    openAppIntent = openAppIntent,
                    strings = strings,
                )
            }
        }
    }

    @Composable
    private fun CompactPlayerContent(
        snapshot: PlayerSnapshot,
        track: TrackDto,
        coverBitmap: Bitmap?,
        bgBitmap: Bitmap,
        openAppIntent: Intent,
        strings: PlayerWidgetStrings,
    ) {
        val isPlaying = snapshot.playing && !snapshot.paused
        Box(
            modifier = GlanceModifier
                .fillMaxSize()
                .appWidgetBackground()
                .cornerRadius(CARD_CORNER_DP.dp)
                .clickable(actionStartActivity(openAppIntent)),
            contentAlignment = Alignment.Center,
        ) {
            Image(
                provider = ImageProvider(bgBitmap),
                contentDescription = null,
                contentScale = ContentScale.FillBounds,
                modifier = GlanceModifier.fillMaxSize(),
            )
            Row(
                modifier = GlanceModifier
                    .fillMaxSize()
                    .padding(horizontal = 10.dp, vertical = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                CoverBox(
                    coverBitmap = coverBitmap,
                    sizeDp = 48,
                    contentDescription = strings.coverCd,
                )
                Spacer(modifier = GlanceModifier.width(10.dp))
                Column(
                    modifier = GlanceModifier.defaultWeight(),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        text = formatTrackTitle(track),
                        style = TextStyle(
                            color = ColorProvider(Color.White),
                            fontSize = 14.sp,
                            fontWeight = FontWeight.Bold,
                        ),
                        maxLines = 1,
                    )
                    if (track.artists.isNotBlank()) {
                        Spacer(modifier = GlanceModifier.height(1.dp))
                        Text(
                            text = track.artists,
                            style = TextStyle(
                                color = ColorProvider(Color(0xB8FFFFFF)),
                                fontSize = 12.sp,
                            ),
                            maxLines = 1,
                        )
                    }
                }
                Spacer(modifier = GlanceModifier.width(6.dp))
                IconControlButton(
                    resId = android.R.drawable.ic_media_previous,
                    contentDescription = strings.prevCd,
                    tint = Color(0xE6FFFFFF),
                    containerSizeDp = 34,
                    iconSizeDp = 18,
                    onClick = actionRunCallback<PrevAction>(),
                )
                Spacer(modifier = GlanceModifier.width(4.dp))
                PlayPauseButton(
                    isPlaying = isPlaying,
                    sizeDp = 40,
                    iconSizeDp = 22,
                    contentDescription = if (isPlaying) strings.pauseCd else strings.playCd,
                )
                Spacer(modifier = GlanceModifier.width(4.dp))
                IconControlButton(
                    resId = android.R.drawable.ic_media_next,
                    contentDescription = strings.nextCd,
                    tint = Color(0xE6FFFFFF),
                    containerSizeDp = 34,
                    iconSizeDp = 18,
                    onClick = actionRunCallback<NextAction>(),
                )
            }
        }
    }

    @Composable
    private fun ExpandedPlayerContent(
        snapshot: PlayerSnapshot,
        track: TrackDto,
        coverBitmap: Bitmap?,
        bgBitmap: Bitmap,
        openAppIntent: Intent,
        strings: PlayerWidgetStrings,
    ) {
        val isPlaying = snapshot.playing && !snapshot.paused
        val sourceLabel = resolveSourceLabel(snapshot.source, strings)
        Box(
            modifier = GlanceModifier
                .fillMaxSize()
                .appWidgetBackground()
                .cornerRadius(CARD_CORNER_DP.dp)
                .clickable(actionStartActivity(openAppIntent)),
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
                    .padding(horizontal = 14.dp, vertical = 12.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Row(
                    modifier = GlanceModifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    CoverBox(
                        coverBitmap = coverBitmap,
                        sizeDp = 64,
                        contentDescription = strings.coverCd,
                    )
                    Spacer(modifier = GlanceModifier.width(12.dp))
                    Column(
                        modifier = GlanceModifier.defaultWeight(),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(
                            text = sourceLabel,
                            style = TextStyle(
                                color = ColorProvider(YANDEX_YELLOW),
                                fontSize = 11.sp,
                                fontWeight = FontWeight.Medium,
                            ),
                            maxLines = 1,
                        )
                        Spacer(modifier = GlanceModifier.height(2.dp))
                        Text(
                            text = formatTrackTitle(track),
                            style = TextStyle(
                                color = ColorProvider(Color.White),
                                fontSize = 16.sp,
                                fontWeight = FontWeight.Bold,
                            ),
                            maxLines = 1,
                        )
                        if (track.artists.isNotBlank()) {
                            Spacer(modifier = GlanceModifier.height(2.dp))
                            Text(
                                text = track.artists,
                                style = TextStyle(
                                    color = ColorProvider(Color(0xC2FFFFFF)),
                                    fontSize = 13.sp,
                                ),
                                maxLines = 1,
                            )
                        }
                    }
                }
                Spacer(modifier = GlanceModifier.height(10.dp))
                Row(
                    modifier = GlanceModifier.fillMaxWidth(),
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    IconControlButton(
                        resId = if (snapshot.liked) R.drawable.ic_media_liked else R.drawable.ic_media_like,
                        contentDescription = strings.likeCd,
                        tint = if (snapshot.liked) YANDEX_YELLOW else Color(0xCCFFFFFF),
                        containerSizeDp = 38,
                        iconSizeDp = 20,
                        onClick = actionRunCallback<ToggleLikeAction>(),
                    )
                    Spacer(modifier = GlanceModifier.width(18.dp))
                    IconControlButton(
                        resId = android.R.drawable.ic_media_previous,
                        contentDescription = strings.prevCd,
                        tint = Color(0xE6FFFFFF),
                        containerSizeDp = 38,
                        iconSizeDp = 20,
                        onClick = actionRunCallback<PrevAction>(),
                    )
                    Spacer(modifier = GlanceModifier.width(14.dp))
                    PlayPauseButton(
                        isPlaying = isPlaying,
                        sizeDp = 44,
                        iconSizeDp = 24,
                        contentDescription = if (isPlaying) strings.pauseCd else strings.playCd,
                    )
                    Spacer(modifier = GlanceModifier.width(14.dp))
                    IconControlButton(
                        resId = android.R.drawable.ic_media_next,
                        contentDescription = strings.nextCd,
                        tint = Color(0xE6FFFFFF),
                        containerSizeDp = 38,
                        iconSizeDp = 20,
                        onClick = actionRunCallback<NextAction>(),
                    )
                    Spacer(modifier = GlanceModifier.width(18.dp))
                    Box(
                        modifier = GlanceModifier.size(38.dp),
                        contentAlignment = Alignment.Center,
                    ) {
                        Text(
                            text = if (track.isVk) "VK" else "YM",
                            style = TextStyle(
                                color = ColorProvider(
                                    if (track.isVk) VK_BLUE else Color(0x99FFFFFF),
                                ),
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

    @Composable
    private fun EmptyPlayerContent(
        bgBitmap: Bitmap,
        openAppIntent: Intent,
        strings: PlayerWidgetStrings,
        isExpanded: Boolean,
    ) {
        Box(
            modifier = GlanceModifier
                .fillMaxSize()
                .appWidgetBackground()
                .cornerRadius(CARD_CORNER_DP.dp)
                .clickable(actionStartActivity(openAppIntent)),
            contentAlignment = Alignment.Center,
        ) {
            Image(
                provider = ImageProvider(bgBitmap),
                contentDescription = null,
                contentScale = ContentScale.FillBounds,
                modifier = GlanceModifier.fillMaxSize(),
            )
            if (isExpanded) {
                Column(
                    modifier = GlanceModifier
                        .fillMaxSize()
                        .padding(14.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalAlignment = Alignment.CenterHorizontally,
                ) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalAlignment = Alignment.CenterHorizontally,
                    ) {
                        Image(
                            provider = ImageProvider(R.drawable.ic_launcher_logo),
                            contentDescription = strings.waveTitle,
                            contentScale = ContentScale.Fit,
                            modifier = GlanceModifier.size(34.dp),
                        )
                        Spacer(modifier = GlanceModifier.width(10.dp))
                        Column {
                            Text(
                                text = strings.waveTitle,
                                style = TextStyle(
                                    color = ColorProvider(Color.White),
                                    fontSize = 16.sp,
                                    fontWeight = FontWeight.Bold,
                                ),
                                maxLines = 1,
                            )
                            Text(
                                text = strings.waveSubtitle,
                                style = TextStyle(
                                    color = ColorProvider(Color(0xB8FFFFFF)),
                                    fontSize = 12.sp,
                                ),
                                maxLines = 1,
                            )
                        }
                    }
                    Spacer(modifier = GlanceModifier.height(12.dp))
                    StartWavePill(label = strings.startWave)
                }
            } else {
                Row(
                    modifier = GlanceModifier
                        .fillMaxSize()
                        .padding(horizontal = 12.dp, vertical = 8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Image(
                        provider = ImageProvider(R.drawable.ic_launcher_logo),
                        contentDescription = strings.waveTitle,
                        contentScale = ContentScale.Fit,
                        modifier = GlanceModifier.size(40.dp),
                    )
                    Spacer(modifier = GlanceModifier.width(10.dp))
                    Column(
                        modifier = GlanceModifier.defaultWeight(),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(
                            text = strings.waveTitle,
                            style = TextStyle(
                                color = ColorProvider(Color.White),
                                fontSize = 14.sp,
                                fontWeight = FontWeight.Bold,
                            ),
                            maxLines = 1,
                        )
                        Text(
                            text = strings.waveSubtitle,
                            style = TextStyle(
                                color = ColorProvider(Color(0xB8FFFFFF)),
                                fontSize = 11.sp,
                            ),
                            maxLines = 1,
                        )
                    }
                    Spacer(modifier = GlanceModifier.width(8.dp))
                    Box(
                        modifier = GlanceModifier
                            .size(40.dp)
                            .cornerRadius(20.dp)
                            .background(YANDEX_YELLOW)
                            .clickable(actionRunCallback<StartWaveAction>()),
                        contentAlignment = Alignment.Center,
                    ) {
                        Image(
                            provider = ImageProvider(android.R.drawable.ic_media_play),
                            contentDescription = strings.startWave,
                            colorFilter = ColorFilter.tint(ColorProvider(ON_YELLOW)),
                            modifier = GlanceModifier.size(22.dp),
                        )
                    }
                }
            }
        }
    }

    @Composable
    private fun StartWavePill(label: String) {
        Row(
            modifier = GlanceModifier
                .cornerRadius(20.dp)
                .background(YANDEX_YELLOW)
                .padding(horizontal = 18.dp, vertical = 9.dp)
                .clickable(actionRunCallback<StartWaveAction>()),
            verticalAlignment = Alignment.CenterVertically,
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Image(
                provider = ImageProvider(android.R.drawable.ic_media_play),
                contentDescription = null,
                colorFilter = ColorFilter.tint(ColorProvider(ON_YELLOW)),
                modifier = GlanceModifier.size(18.dp),
            )
            Spacer(modifier = GlanceModifier.width(6.dp))
            Text(
                text = label,
                style = TextStyle(
                    color = ColorProvider(ON_YELLOW),
                    fontSize = 13.sp,
                    fontWeight = FontWeight.Bold,
                ),
                maxLines = 1,
            )
        }
    }

    @Composable
    private fun CoverBox(
        coverBitmap: Bitmap?,
        sizeDp: Int,
        contentDescription: String,
    ) {
        if (coverBitmap != null) {
            Image(
                provider = ImageProvider(coverBitmap),
                contentDescription = contentDescription,
                contentScale = ContentScale.Crop,
                modifier = GlanceModifier.size(sizeDp.dp),
            )
        } else {
            Box(
                modifier = GlanceModifier
                    .size(sizeDp.dp)
                    .cornerRadius(12.dp)
                    .background(Color(0x28FFFFFF)),
                contentAlignment = Alignment.Center,
            ) {
                Image(
                    provider = ImageProvider(R.drawable.ic_launcher_logo),
                    contentDescription = contentDescription,
                    contentScale = ContentScale.Fit,
                    modifier = GlanceModifier.size((sizeDp - 14).coerceAtLeast(24).dp),
                )
            }
        }
    }

    @Composable
    private fun PlayPauseButton(
        isPlaying: Boolean,
        sizeDp: Int,
        iconSizeDp: Int,
        contentDescription: String,
    ) {
        Box(
            modifier = GlanceModifier
                .size(sizeDp.dp)
                .cornerRadius((sizeDp / 2).dp)
                .background(YANDEX_YELLOW)
                .clickable(actionRunCallback<PlayPauseAction>()),
            contentAlignment = Alignment.Center,
        ) {
            Image(
                provider = ImageProvider(
                    if (isPlaying) android.R.drawable.ic_media_pause else android.R.drawable.ic_media_play,
                ),
                contentDescription = contentDescription,
                colorFilter = ColorFilter.tint(ColorProvider(ON_YELLOW)),
                modifier = GlanceModifier.size(iconSizeDp.dp),
            )
        }
    }

    @Composable
    private fun IconControlButton(
        resId: Int,
        contentDescription: String,
        tint: Color,
        containerSizeDp: Int,
        iconSizeDp: Int,
        onClick: androidx.glance.action.Action,
    ) {
        Box(
            modifier = GlanceModifier
                .size(containerSizeDp.dp)
                .cornerRadius((containerSizeDp / 2).dp)
                .clickable(onClick),
            contentAlignment = Alignment.Center,
        ) {
            Image(
                provider = ImageProvider(resId),
                contentDescription = contentDescription,
                colorFilter = ColorFilter.tint(ColorProvider(tint)),
                modifier = GlanceModifier.size(iconSizeDp.dp),
            )
        }
    }

    private fun resolveSourceLabel(source: SourceDto, strings: PlayerWidgetStrings): String =
        when (source) {
            SourceDto.Wave -> strings.sourceWave
            is SourceDto.Seed -> source.title.ifBlank { source.header.ifBlank { strings.sourceWave } }
            SourceDto.VkMix -> strings.sourceVkMix
            SourceDto.MixedWave -> strings.sourceMixedWave
            is SourceDto.List -> source.title.ifBlank { strings.sourceApp }
        }

    private fun formatTrackTitle(track: TrackDto): String =
        if (track.version.isNotBlank()) "${track.title} (${track.version})" else track.title

    private fun resolveAccentArgb(track: TrackDto?): Int {
        val raw = track?.colorRgb
        if (raw != null) {
            return ((raw.toLong() and 0xFFFFFFL) or 0xFF000000L).toInt()
        }
        return if (track?.isVk == true) {
            AndroidColor.rgb(58, 113, 249)
        } else {
            AndroidColor.rgb(122, 92, 20)
        }
    }

    private suspend fun loadRoundedCover(trackId: String, coverUrl: String?): Bitmap? {
        val cleanUrl = coverUrl?.trim().orEmpty()
        if (cleanUrl.isEmpty()) return null

        synchronized(cacheLock) {
            if (cachedTrackId == trackId && cachedCoverUrl == cleanUrl && cachedCoverBitmap != null) {
                return cachedCoverBitmap
            }
        }

        val bytes = PlayerRepository.fetchCoverBytes(cleanUrl, COVER_FETCH_PX) ?: return null
        val decoded = try {
            BitmapFactory.decodeByteArray(bytes, 0, bytes.size)
        } catch (_: Throwable) {
            null
        } ?: return null

        val rounded = renderRoundedCenterCrop(decoded, COVER_BITMAP_PX, COVER_CORNER_PX)
        if (rounded !== decoded) {
            decoded.recycle()
        }

        synchronized(cacheLock) {
            cachedTrackId = trackId
            cachedCoverUrl = cleanUrl
            cachedCoverBitmap = rounded
        }
        return rounded
    }

    private fun renderRoundedCenterCrop(source: Bitmap, targetPx: Int, cornerPx: Float): Bitmap {
        val out = Bitmap.createBitmap(targetPx, targetPx, Bitmap.Config.ARGB_8888)
        val canvas = Canvas(out)
        val shader = BitmapShader(source, Shader.TileMode.CLAMP, Shader.TileMode.CLAMP)
        val scale = maxOf(
            targetPx.toFloat() / source.width.coerceAtLeast(1),
            targetPx.toFloat() / source.height.coerceAtLeast(1),
        )
        val dx = (targetPx - source.width * scale) * 0.5f
        val dy = (targetPx - source.height * scale) * 0.5f
        val matrix = Matrix().apply {
            setScale(scale, scale)
            postTranslate(dx, dy)
        }
        shader.setLocalMatrix(matrix)
        val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            this.shader = shader
        }
        canvas.drawRoundRect(
            RectF(0f, 0f, targetPx.toFloat(), targetPx.toFloat()),
            cornerPx,
            cornerPx,
            paint,
        )
        return out
    }

    private fun getOrCreateCardBackground(accentArgb: Int, isExpanded: Boolean): Bitmap {
        val key = (accentArgb.toLong() shl 1) or (if (isExpanded) 1L else 0L)
        synchronized(cacheLock) {
            if (cachedBgKey == key && cachedBgBitmap != null) {
                return cachedBgBitmap!!
            }
        }
        val width = 280
        val height = if (isExpanded) 144 else 76
        val cornerPx = if (isExpanded) 28f else 26f
        val tintedStart = blendColors(AndroidColor.rgb(22, 22, 26), accentArgb, 0.42f)
        val tintedMid = blendColors(AndroidColor.rgb(16, 16, 20), accentArgb, 0.22f)
        val endColor = AndroidColor.rgb(12, 12, 15)

        val bitmap = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
        val canvas = Canvas(bitmap)
        val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            shader = LinearGradient(
                0f,
                0f,
                width.toFloat(),
                height.toFloat(),
                intArrayOf(tintedStart, tintedMid, endColor),
                floatArrayOf(0f, 0.52f, 1f),
                Shader.TileMode.CLAMP,
            )
        }
        val rect = RectF(0f, 0f, width.toFloat(), height.toFloat())
        canvas.drawRoundRect(rect, cornerPx, cornerPx, paint)

        val strokePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            style = Paint.Style.STROKE
            strokeWidth = 2f
            color = AndroidColor.argb(46, 255, 255, 255)
        }
        canvas.drawRoundRect(RectF(1f, 1f, width - 1f, height - 1f), cornerPx - 1f, cornerPx - 1f, strokePaint)

        synchronized(cacheLock) {
            cachedBgKey = key
            cachedBgBitmap = bitmap
        }
        return bitmap
    }

    private fun blendColors(base: Int, overlay: Int, ratio: Float): Int {
        val inv = 1f - ratio
        val r = (AndroidColor.red(base) * inv + AndroidColor.red(overlay) * ratio).toInt().coerceIn(0, 255)
        val g = (AndroidColor.green(base) * inv + AndroidColor.green(overlay) * ratio).toInt().coerceIn(0, 255)
        val b = (AndroidColor.blue(base) * inv + AndroidColor.blue(overlay) * ratio).toInt().coerceIn(0, 255)
        return AndroidColor.rgb(r, g, b)
    }

    private data class PlayerWidgetStrings(
        val waveTitle: String,
        val waveSubtitle: String,
        val startWave: String,
        val sourceWave: String,
        val sourceVkMix: String,
        val sourceMixedWave: String,
        val sourceApp: String,
        val coverCd: String,
        val playCd: String,
        val pauseCd: String,
        val nextCd: String,
        val prevCd: String,
        val likeCd: String,
    )

    companion object {
        val COMPACT_SIZE = DpSize(250.dp, 64.dp)
        val EXPANDED_SIZE = DpSize(250.dp, 128.dp)

        private const val CARD_CORNER_DP = 22
        private const val COVER_FETCH_PX = 200
        private const val COVER_BITMAP_PX = 160
        private const val COVER_CORNER_PX = 24f

        private val YANDEX_YELLOW = Color(0xFFFFDB4D)
        private val ON_YELLOW = Color(0xFF141414)
        private val VK_BLUE = Color(0xFF3A71F9)

        private val cacheLock = Any()
        private var cachedTrackId: String? = null
        private var cachedCoverUrl: String? = null
        private var cachedCoverBitmap: Bitmap? = null
        private var cachedBgKey: Long? = null
        private var cachedBgBitmap: Bitmap? = null

        private val RU_STRINGS = PlayerWidgetStrings(
            waveTitle = "Моя волна",
            waveSubtitle = "Нажмите, чтобы включить",
            startWave = "Включить волну",
            sourceWave = "Моя волна",
            sourceVkMix = "VK Микс",
            sourceMixedWave = "Микс волн",
            sourceApp = "YaMusic Rusted",
            coverCd = "Обложка трека",
            playCd = "Воспроизвести",
            pauseCd = "Пауза",
            nextCd = "Следующий трек",
            prevCd = "Предыдущий трек",
            likeCd = "Нравится",
        )

        private val EN_STRINGS = PlayerWidgetStrings(
            waveTitle = "My Wave",
            waveSubtitle = "Tap to start listening",
            startWave = "Start Wave",
            sourceWave = "My Wave",
            sourceVkMix = "VK Mix",
            sourceMixedWave = "Mixed Wave",
            sourceApp = "YaMusic Rusted",
            coverCd = "Track artwork",
            playCd = "Play",
            pauseCd = "Pause",
            nextCd = "Next track",
            prevCd = "Previous track",
            likeCd = "Like",
        )
    }
}
