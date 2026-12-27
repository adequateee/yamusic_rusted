package io.github.adequateee.yamusicrusted.ui.settings

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material3.FilterChip
import androidx.compose.material3.FilterChipDefaults
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.adequateee.yamusicrusted.R
import io.github.adequateee.yamusicrusted.core.SettingsRepository
import io.github.adequateee.yamusicrusted.ui.theme.YaMusicColors
import java.util.Locale
import kotlin.math.abs
import kotlin.math.log10
import kotlin.math.roundToInt

@Composable
fun EqScreen(
    bottomContentPadding: Dp,
    onBack: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = MaterialTheme.colorScheme
    val settings by SettingsRepository.settings.collectAsStateWithLifecycle()
    val presets = remember { SettingsRepository.getPresets() }
    val freqs = remember { SettingsRepository.getFreqs() }

    val eqOn = settings.eqOn
    val eqPreset = settings.eqPreset.toInt()
    val eqPreamp = settings.eqPreamp.coerceIn(
        SettingsRepository.EQ_PREAMP_MIN,
        SettingsRepository.EQ_PREAMP_MAX,
    )
    val eqGains = if (settings.eqGains.size == SettingsRepository.EQ_BAND_COUNT) {
        settings.eqGains
    } else {
        List(SettingsRepository.EQ_BAND_COUNT) { idx -> settings.eqGains.getOrElse(idx) { 0f } }
    }

    val preampDb = if (eqPreamp > 0f) 20.0 * log10(eqPreamp.toDouble()) else 0.0
    val preampText = remember(eqPreamp) {
        val dbLabel = formatSignedDb(preampDb.toFloat())
        String.format(Locale.US, "%.2f× (%s)", eqPreamp, dbLabel)
    }

    Column(
        modifier = modifier
            .fillMaxSize()
            .background(colors.background)
            .statusBarsPadding(),
    ) {
        // Шапка экрана эквалайзера
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(start = 4.dp, end = 8.dp, top = 6.dp, bottom = 6.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            IconButton(onClick = onBack) {
                Icon(
                    imageVector = Icons.AutoMirrored.Rounded.ArrowBack,
                    contentDescription = stringResource(R.string.common_back),
                    tint = colors.onBackground,
                )
            }
            Text(
                text = stringResource(R.string.eq_title),
                color = colors.onBackground,
                fontSize = 22.sp,
                fontWeight = FontWeight.Bold,
                modifier = Modifier
                    .weight(1f)
                    .padding(start = 4.dp),
            )
            TextButton(
                onClick = {
                    val zeros = List(SettingsRepository.EQ_BAND_COUNT) { 0f }
                    SettingsRepository.setEqLive(
                        on = eqOn,
                        preset = 1,
                        preamp = 1.0f,
                        gains = zeros,
                    )
                },
            ) {
                Text(
                    text = stringResource(R.string.eq_reset),
                    color = YaMusicColors.YandexYellow,
                    fontWeight = FontWeight.SemiBold,
                )
            }
        }

        LazyColumn(
            modifier = Modifier.weight(1f),
            contentPadding = PaddingValues(
                start = 16.dp,
                end = 16.dp,
                top = 8.dp,
                bottom = bottomContentPadding + 24.dp,
            ),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            // Главный переключатель EQ
            item(key = "toggle") {
                Surface(
                    modifier = Modifier.fillMaxWidth(),
                    shape = RoundedCornerShape(16.dp),
                    color = colors.surface,
                    border = BorderStroke(1.dp, colors.outlineVariant),
                ) {
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clickable {
                                SettingsRepository.setEqLive(
                                    on = !eqOn,
                                    preset = eqPreset,
                                    preamp = eqPreamp,
                                    gains = eqGains,
                                )
                            }
                            .padding(horizontal = 16.dp, vertical = 14.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Column(modifier = Modifier.weight(1f)) {
                            Text(
                                text = stringResource(R.string.eq_enabled_title),
                                color = colors.onSurface,
                                fontSize = 16.sp,
                                fontWeight = FontWeight.SemiBold,
                            )
                            Text(
                                text = stringResource(R.string.eq_enabled_subtitle),
                                color = colors.onSurfaceVariant,
                                fontSize = 12.sp,
                            )
                        }
                        Spacer(modifier = Modifier.width(12.dp))
                        Switch(
                            checked = eqOn,
                            onCheckedChange = { enabled ->
                                SettingsRepository.setEqLive(
                                    on = enabled,
                                    preset = eqPreset,
                                    preamp = eqPreamp,
                                    gains = eqGains,
                                )
                            },
                            colors = SwitchDefaults.colors(
                                checkedThumbColor = Color(0xFF141414),
                                checkedTrackColor = YaMusicColors.YandexYellow,
                            ),
                        )
                    }
                }
            }

            // График частотной кривой
            item(key = "curve") {
                Surface(
                    modifier = Modifier
                        .fillMaxWidth()
                        .alpha(if (eqOn) 1f else 0.48f),
                    shape = RoundedCornerShape(16.dp),
                    color = colors.surface,
                    border = BorderStroke(1.dp, colors.outlineVariant),
                ) {
                    EqCurvePreview(
                        gains = eqGains,
                        active = eqOn,
                        modifier = Modifier
                            .fillMaxWidth()
                            .height(120.dp)
                            .padding(horizontal = 16.dp, vertical = 14.dp),
                    )
                }
            }

            // Горизонтальный список пресетов
            if (presets.isNotEmpty()) {
                item(key = "presets") {
                    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Text(
                            text = stringResource(R.string.eq_presets_title),
                            color = colors.onSurfaceVariant,
                            fontSize = 13.sp,
                            fontWeight = FontWeight.SemiBold,
                            modifier = Modifier.padding(start = 6.dp),
                        )
                        LazyRow(
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                            contentPadding = PaddingValues(horizontal = 2.dp),
                        ) {
                            itemsIndexed(presets, key = { index, preset -> "$index:${preset.name}" }) { index, preset ->
                                val selected = index == eqPreset
                                FilterChip(
                                    selected = selected,
                                    onClick = {
                                        val presetGains = List(SettingsRepository.EQ_BAND_COUNT) { band ->
                                            preset.gains.getOrElse(band) { 0f }
                                        }
                                        SettingsRepository.setEqLive(
                                            on = eqOn,
                                            preset = index,
                                            preamp = eqPreamp,
                                            gains = presetGains,
                                        )
                                    },
                                    label = {
                                        Text(
                                            text = preset.name,
                                            fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Medium,
                                        )
                                    },
                                    colors = FilterChipDefaults.filterChipColors(
                                        selectedContainerColor = YaMusicColors.YandexYellow,
                                        selectedLabelColor = Color(0xFF141414),
                                        containerColor = colors.surface,
                                        labelColor = colors.onSurface,
                                    ),
                                    border = FilterChipDefaults.filterChipBorder(
                                        enabled = true,
                                        selected = selected,
                                        borderColor = colors.outlineVariant,
                                        selectedBorderColor = YaMusicColors.YandexYellow,
                                    ),
                                )
                            }
                        }
                    }
                }
            }

            // Предусиление
            item(key = "preamp") {
                Surface(
                    modifier = Modifier
                        .fillMaxWidth()
                        .alpha(if (eqOn) 1f else 0.65f),
                    shape = RoundedCornerShape(16.dp),
                    color = colors.surface,
                    border = BorderStroke(1.dp, colors.outlineVariant),
                ) {
                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 16.dp, vertical = 12.dp),
                    ) {
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.SpaceBetween,
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Text(
                                text = stringResource(R.string.eq_preamp_title),
                                color = colors.onSurface,
                                fontSize = 15.sp,
                                fontWeight = FontWeight.SemiBold,
                            )
                            Text(
                                text = preampText,
                                color = colors.onSurfaceVariant,
                                fontSize = 12.sp,
                                fontFamily = FontFamily.Monospace,
                            )
                        }
                        Slider(
                            value = eqPreamp,
                            onValueChange = { raw ->
                                val rounded = (raw * 20f).roundToInt() / 20f
                                SettingsRepository.setEqLive(
                                    on = eqOn,
                                    preset = eqPreset,
                                    preamp = rounded,
                                    gains = eqGains,
                                )
                            },
                            valueRange = SettingsRepository.EQ_PREAMP_MIN..SettingsRepository.EQ_PREAMP_MAX,
                            colors = eqSliderColors(active = eqOn),
                        )
                    }
                }
            }

            // 10 полос частот
            item(key = "bands") {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text(
                        text = stringResource(R.string.eq_bands_title),
                        color = colors.onSurfaceVariant,
                        fontSize = 13.sp,
                        fontWeight = FontWeight.SemiBold,
                        modifier = Modifier.padding(start = 6.dp),
                    )
                    Surface(
                        modifier = Modifier
                            .fillMaxWidth()
                            .alpha(if (eqOn) 1f else 0.65f),
                        shape = RoundedCornerShape(16.dp),
                        color = colors.surface,
                        border = BorderStroke(1.dp, colors.outlineVariant),
                    ) {
                        Column(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(horizontal = 14.dp, vertical = 8.dp),
                        ) {
                            freqs.forEachIndexed { index, freq ->
                                val gain = eqGains.getOrElse(index) { 0f }
                                EqBandRow(
                                    freqLabel = formatFrequency(freq),
                                    gainDb = gain,
                                    active = eqOn,
                                    onGainChange = { raw ->
                                        val snapped = (raw * 2f).roundToInt() / 2f
                                        val updated = eqGains.toMutableList()
                                        updated[index] = snapped
                                        SettingsRepository.setEqLive(
                                            on = eqOn,
                                            preset = 0,
                                            preamp = eqPreamp,
                                            gains = updated,
                                        )
                                    },
                                )
                                if (index < freqs.lastIndex) {
                                    HorizontalDivider(color = colors.outlineVariant.copy(alpha = 0.6f))
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun EqCurvePreview(
    gains: List<Float>,
    active: Boolean,
    modifier: Modifier = Modifier,
) {
    val gridColor = MaterialTheme.colorScheme.outline.copy(alpha = 0.35f)
    val lineColor = if (active) YaMusicColors.YandexYellow else MaterialTheme.colorScheme.onSurfaceVariant

    Canvas(modifier = modifier) {
        val w = size.width
        val h = size.height
        val midY = h / 2f

        // Линии +12 / 0 / -12 дБ
        drawLine(
            color = gridColor,
            start = Offset(0f, 0f),
            end = Offset(w, 0f),
            strokeWidth = 1.dp.toPx(),
        )
        drawLine(
            color = gridColor.copy(alpha = 0.65f),
            start = Offset(0f, midY),
            end = Offset(w, midY),
            strokeWidth = 1.5.dp.toPx(),
        )
        drawLine(
            color = gridColor,
            start = Offset(0f, h),
            end = Offset(w, h),
            strokeWidth = 1.dp.toPx(),
        )

        if (gains.isEmpty()) return@Canvas
        val count = gains.size
        val stepX = if (count > 1) w / (count - 1).toFloat() else w
        val points = gains.mapIndexed { idx, gain ->
            val clamped = gain.coerceIn(SettingsRepository.EQ_MIN_DB, SettingsRepository.EQ_MAX_DB)
            val norm = clamped / SettingsRepository.EQ_MAX_DB
            Offset(
                x = idx * stepX,
                y = midY - norm * (h * 0.44f),
            )
        }

        val curvePath = Path().apply {
            moveTo(points.first().x, points.first().y)
            for (i in 1 until points.size) {
                val prev = points[i - 1]
                val curr = points[i]
                val cx = (prev.x + curr.x) / 2f
                cubicTo(cx, prev.y, cx, curr.y, curr.x, curr.y)
            }
        }

        val fillPath = Path().apply {
            addPath(curvePath)
            lineTo(points.last().x, midY)
            lineTo(points.first().x, midY)
            close()
        }

        drawPath(
            path = fillPath,
            brush = Brush.verticalGradient(
                colors = listOf(
                    lineColor.copy(alpha = if (active) 0.28f else 0.12f),
                    Color.Transparent,
                ),
            ),
        )
        drawPath(
            path = curvePath,
            color = lineColor,
            style = Stroke(
                width = 2.5.dp.toPx(),
                cap = StrokeCap.Round,
                join = StrokeJoin.Round,
            ),
        )
        points.forEach { pt ->
            drawCircle(
                color = lineColor,
                radius = 3.5.dp.toPx(),
                center = pt,
            )
        }
    }
}

@Composable
private fun EqBandRow(
    freqLabel: String,
    gainDb: Float,
    active: Boolean,
    onGainChange: (Float) -> Unit,
) {
    val colors = MaterialTheme.colorScheme
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(vertical = 2.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            text = freqLabel,
            color = colors.onSurface,
            fontSize = 12.sp,
            fontWeight = FontWeight.SemiBold,
            modifier = Modifier.width(56.dp),
        )
        Slider(
            value = gainDb.coerceIn(SettingsRepository.EQ_MIN_DB, SettingsRepository.EQ_MAX_DB),
            onValueChange = onGainChange,
            valueRange = SettingsRepository.EQ_MIN_DB..SettingsRepository.EQ_MAX_DB,
            colors = eqSliderColors(active = active),
            modifier = Modifier.weight(1f),
        )
        Text(
            text = stringResource(R.string.eq_unit_db, formatSignedDb(gainDb)),
            color = if (abs(gainDb) >= 0.25f && active) {
                YaMusicColors.YandexYellow
            } else {
                colors.onSurfaceVariant
            },
            fontSize = 11.sp,
            fontFamily = FontFamily.Monospace,
            textAlign = TextAlign.End,
            modifier = Modifier.width(66.dp),
        )
    }
}

@Composable
private fun eqSliderColors(active: Boolean) = SliderDefaults.colors(
    thumbColor = if (active) YaMusicColors.YandexYellow else MaterialTheme.colorScheme.onSurfaceVariant,
    activeTrackColor = if (active) YaMusicColors.YandexYellow else MaterialTheme.colorScheme.onSurfaceVariant,
    inactiveTrackColor = MaterialTheme.colorScheme.surfaceVariant,
)

@Composable
private fun formatFrequency(freqHz: Float): String {
    return if (freqHz >= 1000f) {
        val khz = freqHz / 1000f
        val formatted = if (khz % 1f == 0f) {
            khz.toInt().toString()
        } else {
            String.format(Locale.US, "%.1f", khz)
        }
        stringResource(R.string.eq_unit_khz, formatted)
    } else {
        stringResource(R.string.eq_unit_hz, freqHz.roundToInt())
    }
}

private fun formatSignedDb(value: Float): String {
    val clean = if (abs(value) < 0.05f) 0f else value
    return if (clean > 0f) {
        String.format(Locale.US, "+%.1f", clean)
    } else {
        String.format(Locale.US, "%.1f", clean)
    }
}
