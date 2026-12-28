package io.github.adequateee.yamusicrusted.ui.theme

import android.graphics.Paint
import android.graphics.RuntimeShader
import android.os.Build
import androidx.annotation.RequiresApi
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.graphics.toArgb
import kotlin.math.cos
import kotlin.math.max
import kotlin.math.sin
import kotlin.math.sqrt

enum class WavePaletteKind {
    YandexWave,
    VkMix,
    MixedWave,
}

private data class WavePalette(
    val base: Color,
    val c1: Color,
    val c2: Color,
    val c3: Color,
    val c4: Color,
    val c5: Color,
)

private const val PALETTE_ANIM_MS = 900

private val WAVE_AGSL_SHADER = """
    uniform float2 uResolution;
    uniform float uTime;
    uniform float uEnergy;
    uniform float uBass;
    layout(color) uniform half4 uBase;
    layout(color) uniform half4 uC1;
    layout(color) uniform half4 uC2;
    layout(color) uniform half4 uC3;
    layout(color) uniform half4 uC4;
    layout(color) uniform half4 uC5;

    float blobField(float2 p, float2 center, float radius) {
        float2 d = p - center;
        float r2 = max(radius * radius, 0.0001);
        return exp(-dot(d, d) / r2);
    }

    half4 main(float2 fragCoord) {
        float2 res = max(uResolution, float2(1.0, 1.0));
        float minSide = min(res.x, res.y);
        float2 uv = fragCoord / res;
        float2 p = (fragCoord - 0.5 * res) / minSide;

        float e = clamp(uEnergy, 0.0, 1.5);
        float b = clamp(uBass, 0.0, 1.5);
        float t = uTime;

        // Three organically orbiting blobs with energy/bass pulse.
        float r1 = 0.48 + 0.14 * b + 0.06 * sin(t * 0.67);
        float r2 = 0.44 + 0.12 * e + 0.05 * cos(t * 0.53 + 1.1);
        float r3 = 0.52 + 0.16 * (0.6 * b + 0.4 * e) + 0.06 * sin(t * 0.41 + 2.4);

        float2 o1 = float2(
            0.28 * cos(t * 0.37) + 0.08 * sin(t * 0.83),
            0.26 * sin(t * 0.29) - 0.09 * cos(t * 0.71)
        );
        float2 o2 = float2(
            0.31 * sin(t * 0.31 + 2.1) - 0.07 * cos(t * 0.64),
            0.29 * cos(t * 0.43 + 1.3) + 0.06 * sin(t * 0.58)
        );
        float2 o3 = float2(
            0.24 * cos(t * 0.23 + 4.0) + 0.10 * sin(t * 0.52),
            -0.25 * sin(t * 0.39 + 0.7) + 0.07 * cos(t * 0.47)
        );

        float f1 = blobField(p, o1, r1);
        float f2 = blobField(p, o2, r2);
        float f3 = blobField(p, o3, r3);

        // Secondary swirl harmonics driven by the same 3 fields for lush palette blending.
        float w1 = 0.5 + 0.5 * sin(t * 0.35 + p.x * 2.2 - p.y * 1.4);
        float w2 = 0.5 + 0.5 * cos(t * 0.27 - p.x * 1.6 + p.y * 2.3);

        half3 col = uBase.rgb;
        half3 tint1 = mix(uC1.rgb, uC4.rgb, half(w1 * 0.55));
        half3 tint2 = mix(uC2.rgb, uC5.rgb, half(w2 * 0.55));
        half3 tint3 = mix(uC3.rgb, uC1.rgb, half(0.35 + 0.25 * sin(t * 0.21)));

        float boost = 0.72 + 0.32 * e + 0.26 * b;
        col += tint1 * half(f1 * 0.85 * boost);
        col += tint2 * half(f2 * 0.78 * boost);
        col += tint3 * half(f3 * 0.62 * boost);

        // Soft top vignette + smooth fade to pure OLED #000000 toward the bottom.
        float topDim = 0.72 + 0.28 * smoothstep(0.0, 0.28, uv.y);
        float bottomFade = 1.0 - smoothstep(0.46, 0.76, uv.y);
        col *= half(topDim * bottomFade);

        // Radial upper-center glow reacting to bass.
        float coreGlow = exp(-dot(p + float2(0.0, 0.16), p + float2(0.0, 0.16)) * 2.2);
        col += mix(uC1.rgb, uC2.rgb, half(0.5)) * half(coreGlow * (0.10 + 0.18 * b) * bottomFade);

        // Subtle anti-banding dither.
        float grain = fract(sin(dot(fragCoord, float2(12.9898, 78.233))) * 43758.5453);
        col += half((grain - 0.5) * 0.006 * bottomFade);

        return half4(clamp(col, half3(0.0), half3(1.0)), 1.0);
    }
""".trimIndent()

@Composable
fun WaveBackground(
    playing: Boolean,
    energy: Float,
    bass: Float,
    paletteKind: WavePaletteKind = WavePaletteKind.YandexWave,
    trackColorRgb: UInt? = null,
    moodHue: Float? = null,
    modifier: Modifier = Modifier,
) {
    val targetPalette = remember(paletteKind, trackColorRgb, moodHue) {
        buildWavePalette(paletteKind = paletteKind, trackColorRgb = trackColorRgb, moodHue = moodHue)
    }

    val base by animateColorAsState(targetPalette.base, tween(PALETTE_ANIM_MS), label = "waveBase")
    val c1 by animateColorAsState(targetPalette.c1, tween(PALETTE_ANIM_MS), label = "waveC1")
    val c2 by animateColorAsState(targetPalette.c2, tween(PALETTE_ANIM_MS), label = "waveC2")
    val c3 by animateColorAsState(targetPalette.c3, tween(PALETTE_ANIM_MS), label = "waveC3")
    val c4 by animateColorAsState(targetPalette.c4, tween(PALETTE_ANIM_MS), label = "waveC4")
    val c5 by animateColorAsState(targetPalette.c5, tween(PALETTE_ANIM_MS), label = "waveC5")

    val latestEnergy by rememberUpdatedState(energy.coerceIn(0f, 1.5f))
    val latestBass by rememberUpdatedState(bass.coerceIn(0f, 1.5f))

    var timeSec by remember { mutableFloatStateOf(0f) }
    var smoothEnergy by remember { mutableFloatStateOf(0f) }
    var smoothBass by remember { mutableFloatStateOf(0f) }

    // Frame loop runs strictly while playing; freezes cleanly on pause with zero CPU/GPU wakeups.
    LaunchedEffect(playing) {
        if (!playing) {
            return@LaunchedEffect
        }
        var lastNanos = 0L
        while (true) {
            withFrameNanos { frameNanos ->
                if (lastNanos != 0L) {
                    val dt = ((frameNanos - lastNanos) / 1_000_000_000f).coerceIn(0f, 0.05f)
                    val lerp = (dt * 7.5f).coerceIn(0f, 1f)
                    smoothEnergy += (latestEnergy - smoothEnergy) * lerp
                    smoothBass += (latestBass - smoothBass) * lerp
                    val speed = 0.72f + 0.55f * smoothEnergy + 0.28f * smoothBass
                    timeSec += dt * speed
                }
                lastNanos = frameNanos
            }
        }
    }

    val effectiveEnergy = if (playing) smoothEnergy else 0f
    val effectiveBass = if (playing) smoothBass else 0f

    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
        WaveAgslCanvas(
            timeSec = timeSec,
            energy = effectiveEnergy,
            bass = effectiveBass,
            base = base,
            c1 = c1,
            c2 = c2,
            c3 = c3,
            c4 = c4,
            c5 = c5,
            modifier = modifier,
        )
    } else {
        WaveFallbackCanvas(
            timeSec = timeSec,
            energy = effectiveEnergy,
            bass = effectiveBass,
            base = base,
            c1 = c1,
            c2 = c2,
            c3 = c3,
            c4 = c4,
            c5 = c5,
            modifier = modifier,
        )
    }
}

@RequiresApi(Build.VERSION_CODES.TIRAMISU)
@Composable
private fun WaveAgslCanvas(
    timeSec: Float,
    energy: Float,
    bass: Float,
    base: Color,
    c1: Color,
    c2: Color,
    c3: Color,
    c4: Color,
    c5: Color,
    modifier: Modifier,
) {
    val shader = remember { RuntimeShader(WAVE_AGSL_SHADER) }
    val paint = remember(shader) {
        Paint(Paint.ANTI_ALIAS_FLAG).apply {
            this.shader = shader
        }
    }

    Canvas(modifier = modifier.fillMaxSize()) {
        shader.setFloatUniform("uResolution", size.width, size.height)
        shader.setFloatUniform("uTime", timeSec)
        shader.setFloatUniform("uEnergy", energy)
        shader.setFloatUniform("uBass", bass)
        shader.setColorUniform("uBase", base.toArgb())
        shader.setColorUniform("uC1", c1.toArgb())
        shader.setColorUniform("uC2", c2.toArgb())
        shader.setColorUniform("uC3", c3.toArgb())
        shader.setColorUniform("uC4", c4.toArgb())
        shader.setColorUniform("uC5", c5.toArgb())

        drawContext.canvas.nativeCanvas.drawRect(0f, 0f, size.width, size.height, paint)
    }
}

@Composable
private fun WaveFallbackCanvas(
    timeSec: Float,
    energy: Float,
    bass: Float,
    base: Color,
    c1: Color,
    c2: Color,
    c3: Color,
    c4: Color,
    c5: Color,
    modifier: Modifier,
) {
    Canvas(modifier = modifier.fillMaxSize()) {
        val w = size.width
        val h = size.height
        val minSide = max(1f, minOf(w, h))
        val cx = w * 0.5f
        val cy = h * 0.5f
        val t = timeSec

        drawRect(color = base)

        val boost = (0.78f + 0.25f * energy + 0.20f * bass).coerceIn(0.6f, 1.15f)

        val o1 = Offset(
            x = cx + minSide * (0.28f * cos(t * 0.37f) + 0.08f * sin(t * 0.83f)),
            y = cy + minSide * (0.26f * sin(t * 0.29f) - 0.09f * cos(t * 0.71f)),
        )
        val o2 = Offset(
            x = cx + minSide * (0.31f * sin(t * 0.31f + 2.1f) - 0.07f * cos(t * 0.64f)),
            y = cy + minSide * (0.29f * cos(t * 0.43f + 1.3f) + 0.06f * sin(t * 0.58f)),
        )
        val o3 = Offset(
            x = cx + minSide * (0.24f * cos(t * 0.23f + 4.0f) + 0.10f * sin(t * 0.52f)),
            y = cy + minSide * (-0.25f * sin(t * 0.39f + 0.7f) + 0.07f * cos(t * 0.47f)),
        )

        val r1 = minSide * (0.82f + 0.20f * bass + 0.07f * sin(t * 0.67f))
        val r2 = minSide * (0.76f + 0.18f * energy + 0.06f * cos(t * 0.53f + 1.1f))
        val r3 = minSide * (0.88f + 0.22f * (0.6f * bass + 0.4f * energy) + 0.08f * sin(t * 0.41f + 2.4f))

        drawRect(
            brush = Brush.radialGradient(
                colorStops = arrayOf(
                    0f to c1.copy(alpha = (0.62f * boost).coerceAtMost(0.9f)),
                    0.55f to c4.copy(alpha = (0.24f * boost).coerceAtMost(0.5f)),
                    1f to Color.Transparent,
                ),
                center = o1,
                radius = r1,
            ),
        )
        drawRect(
            brush = Brush.radialGradient(
                colorStops = arrayOf(
                    0f to c2.copy(alpha = (0.58f * boost).coerceAtMost(0.88f)),
                    0.55f to c5.copy(alpha = (0.22f * boost).coerceAtMost(0.45f)),
                    1f to Color.Transparent,
                ),
                center = o2,
                radius = r2,
            ),
        )
        drawRect(
            brush = Brush.radialGradient(
                colorStops = arrayOf(
                    0f to c3.copy(alpha = (0.52f * boost).coerceAtMost(0.82f)),
                    0.6f to c1.copy(alpha = (0.16f * boost).coerceAtMost(0.35f)),
                    1f to Color.Transparent,
                ),
                center = o3,
                radius = r3,
            ),
        )

        // Vertical contrast scrim matching the AGSL fade to pure #000000.
        drawRect(
            brush = Brush.verticalGradient(
                colorStops = arrayOf(
                    0f to Color.Black.copy(alpha = 0.28f),
                    0.26f to Color.Transparent,
                    0.46f to Color.Black.copy(alpha = 0.18f),
                    0.66f to Color.Black.copy(alpha = 0.78f),
                    0.78f to Color.Black,
                    1f to Color.Black,
                ),
            ),
        )
    }
}

private fun buildWavePalette(
    paletteKind: WavePaletteKind,
    trackColorRgb: UInt?,
    moodHue: Float?,
): WavePalette {
    if (trackColorRgb != null) {
        val rgb = trackColorRgb.toInt() and 0x00FFFFFF
        val r = ((rgb shr 16) and 0xFF) / 255f
        val g = ((rgb shr 8) and 0xFF) / 255f
        val b = (rgb and 0xFF) / 255f
        val lum = sqrt(0.299f * r * r + 0.587f * g * g + 0.114f * b * b)
        val hsv = FloatArray(3)
        android.graphics.Color.colorToHSV(0xFF000000.toInt() or rgb, hsv)
        val hue = moodHue ?: hsv[0]
        val sat = hsv[1].coerceIn(0.55f, 0.94f)
        val baseV = if (lum > 0.7f) 0.10f else 0.06f
        return WavePalette(
            base = hsvColor(hue, (sat * 0.6f).coerceAtMost(0.55f), baseV),
            c1 = hsvColor(hue, sat, 0.92f),
            c2 = hsvColor((hue + 28f) % 360f, (sat * 0.95f).coerceAtMost(0.95f), 0.80f),
            c3 = hsvColor((hue + 332f) % 360f, (sat * 0.90f).coerceAtMost(0.92f), 0.68f),
            c4 = hsvColor((hue + 14f) % 360f, (sat * 0.82f).coerceAtMost(0.90f), 0.96f),
            c5 = hsvColor((hue + 48f) % 360f, (sat * 0.75f).coerceAtMost(0.86f), 0.72f),
        )
    }

    if (moodHue != null && moodHue.isFinite()) {
        val hue = ((moodHue % 360f) + 360f) % 360f
        return WavePalette(
            base = hsvColor(hue, 0.45f, 0.06f),
            c1 = hsvColor(hue, 0.82f, 0.88f),
            c2 = hsvColor((hue + 28f) % 360f, 0.78f, 0.76f),
            c3 = hsvColor((hue + 332f) % 360f, 0.76f, 0.64f),
            c4 = hsvColor((hue + 14f) % 360f, 0.70f, 0.92f),
            c5 = hsvColor((hue + 48f) % 360f, 0.68f, 0.68f),
        )
    }

    return when (paletteKind) {
        WavePaletteKind.YandexWave -> WavePalette(
            base = Color(0xFF140D04),
            c1 = YaMusicColors.YandexYellow,
            c2 = YaMusicColors.YandexOrange,
            c3 = Color(0xFFC8321E),
            c4 = Color(0xFFFFB020),
            c5 = Color(0xFF944400),
        )
        WavePaletteKind.VkMix -> WavePalette(
            base = Color(0xFF060A18),
            c1 = YaMusicColors.VkBlue,
            c2 = Color(0xFF6B3DF5),
            c3 = Color(0xFF1B8FE8),
            c4 = Color(0xFF4BA6FF),
            c5 = Color(0xFF9B3BE8),
        )
        WavePaletteKind.MixedWave -> WavePalette(
            base = Color(0xFF0A0C12),
            c1 = YaMusicColors.YandexYellow,
            c2 = YaMusicColors.VkBlue,
            c3 = YaMusicColors.YandexOrange,
            c4 = Color(0xFF28B5FF),
            c5 = Color(0xFF7B4DFF),
        )
    }
}

private fun hsvColor(hue: Float, saturation: Float, value: Float): Color {
    val wrappedHue = ((hue % 360f) + 360f) % 360f
    return Color(
        android.graphics.Color.HSVToColor(
            floatArrayOf(
                wrappedHue,
                saturation.coerceIn(0f, 1f),
                value.coerceIn(0f, 1f),
            ),
        ),
    )
}
