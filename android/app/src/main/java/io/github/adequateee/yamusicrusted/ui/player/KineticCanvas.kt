package io.github.adequateee.yamusicrusted.ui.player

import android.content.Context
import android.graphics.Paint
import android.graphics.RadialGradient
import android.graphics.RectF
import android.graphics.Shader
import android.graphics.Typeface
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import kotlinx.coroutines.isActive
import uniffi.yamusic.KineticConfigDto
import uniffi.yamusic.KineticFrameDto
import uniffi.yamusic.KineticWordDto
import uniffi.yamusic.kineticSnapClock
import uniffi.yamusic.kineticTick

private object KineticFonts {
    @Volatile
    private var loaded = false
    var display: Typeface = Typeface.DEFAULT_BOLD
        private set
    var outline: Typeface = Typeface.DEFAULT_BOLD
        private set
    var outlineLoaded: Boolean = false
        private set
    val sansBold: Typeface = Typeface.create(Typeface.SANS_SERIF, Typeface.BOLD)
    val serifBold: Typeface = Typeface.create(Typeface.SERIF, Typeface.BOLD)
    val monoBold: Typeface = Typeface.create(Typeface.MONOSPACE, Typeface.BOLD)

    fun ensureLoaded(context: Context) {
        if (loaded) return
        synchronized(this) {
            if (loaded) return
            val assets = context.applicationContext.assets
            display = runCatching {
                Typeface.createFromAsset(assets, "KineticDisplay-Regular.ttf")
            }.getOrDefault(Typeface.DEFAULT_BOLD)
            val loadedOutline = runCatching {
                Typeface.createFromAsset(assets, "KineticOutline-Regular.ttf")
            }.getOrNull()
            if (loadedOutline != null) {
                outline = loadedOutline
                outlineLoaded = true
            } else {
                outline = Typeface.DEFAULT_BOLD
                outlineLoaded = false
            }
            loaded = true
        }
    }
}

private fun kineticAccentColor(palette: UByte, coverAccent: Color): Color {
    return when (palette.toInt()) {
        1 -> Color.White
        2 -> Color(0xFF5EF2FF)
        3 -> Color(0xFFD8FF3D)
        4 -> Color(0xFFFFD86B)
        else -> lerp(coverAccent, Color.White, 0.48f)
    }
}

private fun kineticGlowColor(palette: UByte, coverAccent: Color): Color {
    return when (palette.toInt()) {
        1 -> Color.White
        2 -> Color(0xFF38D9FF)
        3 -> Color(0xFFB8FF1A)
        4 -> Color(0xFFFFB830)
        else -> coverAccent
    }
}

private fun withAlphaArgb(color: Color, alpha: Float): Int {
    return color.copy(alpha = alpha.coerceIn(0f, 1f)).toArgb()
}

@Composable
fun KineticCanvas(
    trackId: String,
    posSec: Float,
    offsetSec: Float,
    playing: Boolean,
    coverAccent: Color,
    config: KineticConfigDto,
    configVersion: Int,
    sourceLabel: String,
    onFrameInfo: ((layoutName: String, transitionName: String) -> Unit)? = null,
    modifier: Modifier = Modifier,
) {
    val context = LocalContext.current
    val density = LocalDensity.current
    LaunchedEffect(context) { KineticFonts.ensureLoaded(context) }

    val latestPosSec by rememberUpdatedState(posSec)
    val latestOffsetSec by rememberUpdatedState(offsetSec)
    val latestOnFrameInfo by rememberUpdatedState(onFrameInfo)

    var aspectRatio by remember { mutableFloatStateOf(0.75f) }
    var frame by remember { mutableStateOf<KineticFrameDto?>(null) }
    var lastReportedBadge by remember { mutableStateOf("" to "") }

    // 60-120 Hz VSync loop. Stops completely once (!playing && !frame.running) -> 0% CPU/GPU on pause.
    LaunchedEffect(trackId, playing, offsetSec, configVersion, aspectRatio) {
        runCatching { kineticSnapClock() }
        var keepRunning = true
        while (isActive && keepRunning) {
            val next = withFrameNanos {
                val effectivePos = (latestPosSec + latestOffsetSec).coerceAtLeast(0f)
                runCatching {
                    kineticTick(
                        posSec = effectivePos,
                        playing = playing,
                        motion = true,
                        aspectRatio = aspectRatio,
                    )
                }.getOrNull()
            }
            if (next != null) {
                frame = next
                val badge = next.layoutName to next.transitionName
                if (badge != lastReportedBadge) {
                    lastReportedBadge = badge
                    latestOnFrameInfo?.invoke(next.layoutName, next.transitionName)
                }
                keepRunning = playing || next.running
            } else {
                keepRunning = false
            }
        }
    }

    val accentInk = remember(config.palette, coverAccent) {
        kineticAccentColor(config.palette, coverAccent)
    }
    val glowInk = remember(config.palette, coverAccent) {
        kineticGlowColor(config.palette, coverAccent)
    }

    val textPaint = remember { Paint(Paint.ANTI_ALIAS_FLAG).apply { textAlign = Paint.Align.CENTER } }
    val decoPaint = remember { Paint(Paint.ANTI_ALIAS_FLAG) }
    val glowPaint = remember { Paint(Paint.ANTI_ALIAS_FLAG) }
    val flashPaint = remember { Paint(Paint.ANTI_ALIAS_FLAG) }
    val adlibPaint = remember {
        Paint(Paint.ANTI_ALIAS_FLAG).apply {
            textAlign = Paint.Align.RIGHT
            letterSpacing = 0.14f
        }
    }
    val nextPaint = remember { Paint(Paint.ANTI_ALIAS_FLAG).apply { textAlign = Paint.Align.CENTER } }
    val sourcePaint = remember { Paint(Paint.ANTI_ALIAS_FLAG).apply { textAlign = Paint.Align.CENTER } }
    val rectF = remember { RectF() }
    val dpPx = density.density

    Canvas(
        modifier = modifier
            .fillMaxSize()
            .onSizeChanged { size ->
                if (size.width > 0 && size.height > 0) {
                    aspectRatio = size.width.toFloat() / size.height.toFloat()
                }
            },
    ) {
        val w = size.width
        val h = size.height
        if (w <= 1f || h <= 1f) return@Canvas
        val f = frame ?: return@Canvas

        val fontScale = config.fontScale.coerceIn(0.7f, 1.5f)
        val baseFontPx = (minOf(w * 0.088f, h * 0.095f) * fontScale)
            .coerceIn(20f * dpPx, 78f * dpPx)

        drawIntoCanvas { canvas ->
            val nc = canvas.nativeCanvas

            // 1. Background radial bass glow
            if (config.glow) {
                val glowScale = 0.92f + f.energy * 0.16f + f.beat * 0.24f
                val gx = w * 0.5f + f.camX * w * 0.6f
                val gy = h * 0.48f + f.camY * h * 0.6f
                val radius = (minOf(w, h) * 0.56f * glowScale).coerceAtLeast(1f)
                glowPaint.shader = RadialGradient(
                    gx,
                    gy,
                    radius,
                    intArrayOf(
                        withAlphaArgb(glowInk, 0.30f),
                        withAlphaArgb(glowInk, 0.10f),
                        0x00000000,
                    ),
                    floatArrayOf(0f, 0.46f, 1f),
                    Shader.TileMode.CLAMP,
                )
                nc.drawCircle(gx, gy, radius, glowPaint)
            }

            // 2. Soft beat flash radial impulse
            if (config.flashes && f.flash > 0.01f) {
                val cx = w * 0.5f
                val cy = h * 0.48f
                val radius = maxOf(w, h) * 0.72f
                flashPaint.shader = RadialGradient(
                    cx,
                    cy,
                    radius,
                    intArrayOf(
                        withAlphaArgb(accentInk, f.flash * 0.15f),
                        withAlphaArgb(accentInk, f.flash * 0.05f),
                        0x00000000,
                    ),
                    floatArrayOf(0f, 0.55f, 1f),
                    Shader.TileMode.CLAMP,
                )
                nc.drawRect(0f, 0f, w, h, flashPaint)
            }

            // 3. Camera transform layer
            val cx = w * 0.5f
            val cy = h * 0.5f
            nc.save()
            nc.translate(cx + f.camX * w, cy + f.camY * h)
            nc.rotate(f.camRot)
            nc.scale(f.camScale, f.camScale)
            nc.translate(-cx, -cy)

            // 4. Ghost outline echo copies
            if (f.ghostText.isNotEmpty() && f.ghostAlpha > 0.01f) {
                val ghostSize = (baseFontPx * 0.84f).coerceIn(18f * dpPx, 62f * dpPx)
                val ghostOffsetY = baseFontPx * 1.48f * f.ghostOffset
                val ghostOffsetX = 12f * dpPx * f.ghostOffset
                textPaint.typeface = if (f.ghostFont == 3) KineticFonts.display else KineticFonts.outline
                textPaint.textSize = ghostSize
                if (f.ghostFont != 3 && !KineticFonts.outlineLoaded) {
                    textPaint.style = Paint.Style.STROKE
                    textPaint.strokeWidth = 1.6f * dpPx
                } else {
                    textPaint.style = Paint.Style.FILL
                }
                val fm = textPaint.fontMetrics
                val baseY = h * 0.48f - (fm.ascent + fm.descent) * 0.5f

                textPaint.color = withAlphaArgb(accentInk, f.ghostAlpha)
                nc.drawText(f.ghostText, w * 0.5f - ghostOffsetX, baseY - ghostOffsetY, textPaint)

                textPaint.color = withAlphaArgb(Color.White, f.ghostAlpha * 0.82f)
                nc.drawText(f.ghostText, w * 0.5f + ghostOffsetX, baseY + ghostOffsetY, textPaint)
            }

            // 5. Exiting previous words
            for (pw in f.prevWords) {
                drawKineticWord(
                    nc = nc,
                    word = pw,
                    stageW = w,
                    stageH = h,
                    baseFontPx = baseFontPx,
                    dpPx = dpPx,
                    accentInk = accentInk,
                    textPaint = textPaint,
                    decoPaint = decoPaint,
                    rectF = rectF,
                )
            }

            // 6. Active words
            for (word in f.words) {
                drawKineticWord(
                    nc = nc,
                    word = word,
                    stageW = w,
                    stageH = h,
                    baseFontPx = baseFontPx,
                    dpPx = dpPx,
                    accentInk = accentInk,
                    textPaint = textPaint,
                    decoPaint = decoPaint,
                    rectF = rectF,
                )
            }

            nc.restore()

            // 7. Top-right adlib tag
            if (f.adlib.isNotBlank()) {
                adlibPaint.typeface = KineticFonts.sansBold
                adlibPaint.textSize = maxOf(11f * dpPx, baseFontPx * 0.25f)
                adlibPaint.color = withAlphaArgb(Color.White, 0.56f)
                nc.drawText(f.adlib, w * 0.94f, 26f * dpPx, adlibPaint)
            }

            // 8. Next line preview
            if (config.showNextLine && f.nextLine.isNotBlank()) {
                nextPaint.typeface = KineticFonts.sansBold
                nextPaint.textSize = maxOf(13f * dpPx, baseFontPx * 0.34f)
                nextPaint.color = withAlphaArgb(Color.White, 0.34f)
                val maxWidth = w * 0.88f
                val preview = ellipsizeText(f.nextLine, nextPaint, maxWidth)
                nc.drawText(preview, w * 0.5f, h - if (sourceLabel.isNotBlank()) 28f * dpPx else 14f * dpPx, nextPaint)
            }

            // 9. Source caption
            if (sourceLabel.isNotBlank()) {
                sourcePaint.typeface = Typeface.DEFAULT
                sourcePaint.textSize = 10.5f * dpPx
                sourcePaint.color = withAlphaArgb(Color.White, 0.28f)
                nc.drawText(sourceLabel, w * 0.5f, h - 8f * dpPx, sourcePaint)
            }
        }
    }
}

private fun drawKineticWord(
    nc: android.graphics.Canvas,
    word: KineticWordDto,
    stageW: Float,
    stageH: Float,
    baseFontPx: Float,
    dpPx: Float,
    accentInk: Color,
    textPaint: Paint,
    decoPaint: Paint,
    rectF: RectF,
) {
    if (word.alpha <= 0.01f || word.text.isEmpty()) return

    val useOutlineFallback = word.font == 1 && !KineticFonts.outlineLoaded
    textPaint.typeface = when (word.font) {
        1 -> KineticFonts.outline
        3 -> KineticFonts.display
        4 -> KineticFonts.serifBold
        5 -> KineticFonts.monoBold
        else -> KineticFonts.sansBold
    }
    textPaint.textSize = baseFontPx
    textPaint.style = if (useOutlineFallback) Paint.Style.STROKE else Paint.Style.FILL
    if (useOutlineFallback) {
        textPaint.strokeWidth = 2f * dpPx
    }

    val textWidth = textPaint.measureText(word.text)
    val fm = textPaint.fontMetrics
    val textHeight = fm.descent - fm.ascent
    val padX = when (word.deco) {
        1 -> 12f * dpPx
        2 -> 10f * dpPx
        else -> 6f * dpPx
    }
    val padY = when (word.deco) {
        1, 2 -> 6f * dpPx
        else -> 3f * dpPx
    }
    val boxHalfW = textWidth * 0.5f + padX
    val boxHalfH = textHeight * 0.5f + padY

    val px = word.x * stageW
    val py = word.y * stageH

    nc.save()
    nc.translate(px, py)
    nc.rotate(word.rot)
    nc.scale(word.scale, word.scale)

    when (word.deco) {
        1 -> {
            rectF.set(-boxHalfW, -boxHalfH, boxHalfW, boxHalfH)
            decoPaint.style = Paint.Style.FILL
            decoPaint.color = withAlphaArgb(accentInk, word.alpha)
            nc.drawRoundRect(rectF, 8f * dpPx, 8f * dpPx, decoPaint)
        }
        2 -> {
            rectF.set(-boxHalfW, -boxHalfH, boxHalfW, boxHalfH)
            decoPaint.style = Paint.Style.STROKE
            decoPaint.strokeWidth = 2f * dpPx
            decoPaint.color = withAlphaArgb(accentInk, word.alpha * 0.90f)
            nc.drawRoundRect(rectF, 6f * dpPx, 6f * dpPx, decoPaint)
        }
        3 -> {
            val lineHalfW = (textWidth * 0.5f).coerceAtLeast(10f * dpPx)
            val lineY = boxHalfH + 1f * dpPx
            rectF.set(-lineHalfW, lineY, lineHalfW, lineY + 3.5f * dpPx)
            decoPaint.style = Paint.Style.FILL
            decoPaint.color = withAlphaArgb(accentInk, word.alpha * 0.92f)
            nc.drawRoundRect(rectF, 2f * dpPx, 2f * dpPx, decoPaint)
        }
    }

    textPaint.color = when {
        word.deco == 1 -> withAlphaArgb(Color(0xFF0E0E12), word.alpha)
        word.role == 1 -> withAlphaArgb(accentInk, word.alpha)
        word.role == 2 -> withAlphaArgb(Color(0xFFE6E6E6), word.alpha * 0.72f)
        else -> withAlphaArgb(Color.White, word.alpha)
    }

    val baselineY = -(fm.ascent + fm.descent) * 0.5f
    nc.drawText(word.text, 0f, baselineY, textPaint)
    nc.restore()
}

private fun ellipsizeText(text: String, paint: Paint, maxWidth: Float): String {
    if (paint.measureText(text) <= maxWidth) return text
    val ellipsis = "…"
    val ellW = paint.measureText(ellipsis)
    var end = text.length
    while (end > 0 && paint.measureText(text, 0, end) + ellW > maxWidth) {
        end--
    }
    return if (end > 0) text.substring(0, end).trimEnd() + ellipsis else ellipsis
}
