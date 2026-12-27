package io.github.adequateee.yamusicrusted.ui.player

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.ChevronLeft
import androidx.compose.material.icons.rounded.ChevronRight
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.FilterChipDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.adequateee.yamusicrusted.ui.theme.YaMusicColors
import java.util.Locale
import kotlin.math.roundToInt
import uniffi.yamusic.KineticConfigDto

@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
fun KineticSettingsSheet(
    initialConfig: KineticConfigDto,
    layoutNames: List<String>,
    transitionNames: List<String>,
    activeLayoutName: String,
    activeTransitionName: String,
    onApply: (KineticConfigDto) -> Unit,
    onReset: () -> Unit,
    onDismiss: () -> Unit,
) {
    val isRu = remember { Locale.getDefault().language == "ru" }
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    var cfg by remember(initialConfig) { mutableStateOf(initialConfig) }

    fun update(next: KineticConfigDto) {
        cfg = next
        onApply(next)
    }

    val layoutLabel = remember(cfg.layoutMode, layoutNames, isRu) {
        when (cfg.layoutMode) {
            -1 -> if (isRu) "Авто (все ${layoutNames.size})" else "Auto (all ${layoutNames.size})"
            -2 -> if (isRu) "Динамичные" else "Dynamic"
            -3 -> if (isRu) "Кино" else "Cinema"
            -4 -> if (isRu) "Постерные" else "Poster"
            else -> layoutNames.getOrNull(cfg.layoutMode)?.let { "${cfg.layoutMode + 1}. $it" }
                ?: if (isRu) "Авто" else "Auto"
        }
    }

    val transitionLabel = remember(cfg.transitionMode, transitionNames, isRu) {
        when (cfg.transitionMode) {
            -1 -> if (isRu) "Микс (все ${transitionNames.size})" else "Mix (all ${transitionNames.size})"
            -2 -> if (isRu) "Плавные" else "Smooth"
            -3 -> if (isRu) "Ударные" else "Punchy"
            else -> transitionNames.getOrNull(cfg.transitionMode)?.let { "${cfg.transitionMode + 1}. $it" }
                ?: if (isRu) "Микс" else "Mix"
        }
    }

    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = sheetState,
        containerColor = Color(0xFF14141A),
        contentColor = Color.White,
        shape = RoundedCornerShape(topStart = 28.dp, topEnd = 28.dp),
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .navigationBarsPadding()
                .padding(horizontal = 20.dp)
                .padding(bottom = 16.dp),
        ) {
            Text(
                text = if (isRu) "Настройки кинетики" else "Kinetic settings",
                color = Color.White,
                fontSize = 20.sp,
                fontWeight = FontWeight.Bold,
            )
            if (activeLayoutName.isNotBlank() || activeTransitionName.isNotBlank()) {
                val badge = listOf(activeLayoutName, activeTransitionName)
                    .filter { it.isNotBlank() }
                    .joinToString(" · ")
                Text(
                    text = badge,
                    color = Color.White.copy(alpha = 0.52f),
                    fontSize = 12.sp,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.padding(top = 2.dp),
                )
            }

            Spacer(modifier = Modifier.height(14.dp))

            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .heightIn(max = 520.dp)
                    .verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(16.dp),
            ) {
                // Presets
                SettingsSection(title = if (isRu) "Пресет" else "Preset") {
                    FlowRow(
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                        verticalArrangement = Arrangement.spacedBy(4.dp),
                    ) {
                        val presets = if (isRu) {
                            listOf("Баланс", "Драйв", "Кино", "Постер", "Хаос")
                        } else {
                            listOf("Balanced", "Drive", "Cinema", "Poster", "Chaos")
                        }
                        presets.forEachIndexed { idx, label ->
                            KinOptionChip(
                                label = label,
                                selected = cfg.preset.toInt() == idx,
                                onClick = { update(applyKineticPreset(cfg, idx.toUByte())) },
                            )
                        }
                    }
                }

                // Layouts stepper
                KinStepper(
                    label = if (isRu) "Композиция (${layoutNames.size} стилей)" else "Layout (${layoutNames.size} styles)",
                    valueText = layoutLabel,
                    onPrev = {
                        val max = layoutNames.lastIndex.coerceAtLeast(0)
                        val next = if (cfg.layoutMode <= -4) max else cfg.layoutMode - 1
                        update(cfg.copy(preset = 5u, layoutMode = next))
                    },
                    onNext = {
                        val max = layoutNames.lastIndex.coerceAtLeast(0)
                        val next = if (cfg.layoutMode >= max) -4 else cfg.layoutMode + 1
                        update(cfg.copy(preset = 5u, layoutMode = next))
                    },
                    onReset = { update(cfg.copy(preset = 5u, layoutMode = -1)) },
                )

                // Transitions stepper
                KinStepper(
                    label = if (isRu) "Переход (${transitionNames.size} стилей)" else "Transition (${transitionNames.size} styles)",
                    valueText = transitionLabel,
                    onPrev = {
                        val max = transitionNames.lastIndex.coerceAtLeast(0)
                        val next = if (cfg.transitionMode <= -3) max else cfg.transitionMode - 1
                        update(cfg.copy(preset = 5u, transitionMode = next))
                    },
                    onNext = {
                        val max = transitionNames.lastIndex.coerceAtLeast(0)
                        val next = if (cfg.transitionMode >= max) -3 else cfg.transitionMode + 1
                        update(cfg.copy(preset = 5u, transitionMode = next))
                    },
                    onReset = { update(cfg.copy(preset = 5u, transitionMode = -1)) },
                )

                // Font style
                SettingsSection(title = if (isRu) "Шрифт" else "Font") {
                    FlowRow(
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                        verticalArrangement = Arrangement.spacedBy(4.dp),
                    ) {
                        val fonts = if (isRu) {
                            listOf(
                                6 to "Микс",
                                3 to "Постер",
                                0 to "Headline",
                                1 to "Контур",
                                2 to "Чистый",
                                4 to "Антиква",
                                5 to "Моно",
                            )
                        } else {
                            listOf(
                                6 to "Mix",
                                3 to "Poster",
                                0 to "Headline",
                                1 to "Outline",
                                2 to "Clean",
                                4 to "Serif",
                                5 to "Mono",
                            )
                        }
                        fonts.forEach { (id, label) ->
                            KinOptionChip(
                                label = label,
                                selected = cfg.fontStyle.toInt() == id,
                                onClick = { update(cfg.copy(preset = 5u, fontStyle = id.toUByte())) },
                            )
                        }
                    }
                    KinToggleRow(
                        label = if (isRu) "Контурные акценты" else "Outline accents",
                        checked = cfg.outlineAccents,
                        onCheckedChange = { update(cfg.copy(preset = 5u, outlineAccents = it)) },
                    )
                }

                // Palette
                SettingsSection(title = if (isRu) "Палитра акцентов" else "Accent palette") {
                    FlowRow(
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                        verticalArrangement = Arrangement.spacedBy(4.dp),
                    ) {
                        val palettes = if (isRu) {
                            listOf(0 to "Обложка", 1 to "Белый", 2 to "Неон", 3 to "Кислота", 4 to "Золото")
                        } else {
                            listOf(0 to "Cover", 1 to "White", 2 to "Neon", 3 to "Acid", 4 to "Gold")
                        }
                        palettes.forEach { (id, label) ->
                            KinOptionChip(
                                label = label,
                                selected = cfg.palette.toInt() == id,
                                onClick = { update(cfg.copy(palette = id.toUByte())) },
                            )
                        }
                    }
                }

                // Camera mode
                SettingsSection(title = if (isRu) "Камера" else "Camera") {
                    FlowRow(
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                        verticalArrangement = Arrangement.spacedBy(4.dp),
                    ) {
                        val cameras = if (isRu) {
                            listOf(0 to "Авто", 1 to "Слежение", 2 to "Поток", 3 to "Монтаж", 4 to "Лёгкий", 5 to "Выкл")
                        } else {
                            listOf(0 to "Auto", 1 to "Track", 2 to "Drift", 3 to "Cut", 4 to "Subtle", 5 to "Off")
                        }
                        cameras.forEach { (id, label) ->
                            KinOptionChip(
                                label = label,
                                selected = cfg.cameraMode.toInt() == id,
                                onClick = { update(cfg.copy(preset = 5u, cameraMode = id.toUByte())) },
                            )
                        }
                    }
                }

                // Sliders
                KinSliderRow(
                    label = if (isRu) "Сила камеры" else "Camera amount",
                    value = cfg.cameraAmount,
                    range = 0f..2f,
                    display = "${(cfg.cameraAmount * 100f).roundToInt()}%",
                    onValueChange = { update(cfg.copy(preset = 5u, cameraAmount = it)) },
                )
                KinSliderRow(
                    label = if (isRu) "Реакция на бас" else "Bass reactivity",
                    value = cfg.reactivity,
                    range = 0f..2f,
                    display = "${(cfg.reactivity * 100f).roundToInt()}%",
                    onValueChange = { update(cfg.copy(preset = 5u, reactivity = it)) },
                )
                KinSliderRow(
                    label = if (isRu) "Размер шрифта" else "Font scale",
                    value = cfg.fontScale,
                    range = 0.7f..1.5f,
                    display = "${(cfg.fontScale * 100f).roundToInt()}%",
                    onValueChange = { update(cfg.copy(preset = 5u, fontScale = it)) },
                )
                KinSliderRow(
                    label = if (isRu) "Скорость анимаций" else "Animation speed",
                    value = cfg.speed,
                    range = 0.6f..1.6f,
                    display = "${(cfg.speed * 100f).roundToInt()}%",
                    onValueChange = { update(cfg.copy(preset = 5u, speed = it)) },
                )

                // Toggles
                Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                    KinToggleRow(
                        label = if (isRu) "Фоновое свечение" else "Background glow",
                        checked = cfg.glow,
                        onCheckedChange = { update(cfg.copy(preset = 5u, glow = it)) },
                    )
                    KinToggleRow(
                        label = if (isRu) "Световые вспышки на басах" else "Beat flashes",
                        checked = cfg.flashes,
                        onCheckedChange = { update(cfg.copy(preset = 5u, flashes = it)) },
                    )
                    KinToggleRow(
                        label = if (isRu) "Превью следующей строки" else "Next line preview",
                        checked = cfg.showNextLine,
                        onCheckedChange = { update(cfg.copy(showNextLine = it)) },
                    )
                }

                // FPS mode
                SettingsSection(title = if (isRu) "Частота кадров" else "Frame rate") {
                    FlowRow(
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                        verticalArrangement = Arrangement.spacedBy(4.dp),
                    ) {
                        val fpsModes = listOf(
                            0 to if (isRu) "Авто (VSync)" else "Auto (VSync)",
                            1 to "120 FPS",
                            2 to "60 FPS",
                        )
                        fpsModes.forEach { (id, label) ->
                            KinOptionChip(
                                label = label,
                                selected = cfg.fpsMode.toInt() == id,
                                onClick = { update(cfg.copy(fpsMode = id.toUByte())) },
                            )
                        }
                    }
                }

                OutlinedButton(
                    onClick = onReset,
                    modifier = Modifier.fillMaxWidth(),
                    shape = RoundedCornerShape(14.dp),
                    border = BorderStroke(1.dp, Color.White.copy(alpha = 0.22f)),
                ) {
                    Text(
                        text = if (isRu) "Сбросить настройки" else "Reset settings",
                        color = Color.White.copy(alpha = 0.88f),
                        fontWeight = FontWeight.SemiBold,
                    )
                }

                Spacer(modifier = Modifier.height(4.dp))
            }
        }
    }
}

@Composable
private fun SettingsSection(
    title: String,
    content: @Composable () -> Unit,
) {
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Text(
            text = title,
            color = Color.White.copy(alpha = 0.7f),
            fontSize = 12.sp,
            fontWeight = FontWeight.SemiBold,
        )
        content()
    }
}

@Composable
private fun KinOptionChip(
    label: String,
    selected: Boolean,
    onClick: () -> Unit,
) {
    FilterChip(
        selected = selected,
        onClick = onClick,
        shape = RoundedCornerShape(999.dp),
        label = {
            Text(
                text = label,
                fontSize = 12.sp,
                fontWeight = if (selected) FontWeight.Bold else FontWeight.Medium,
                maxLines = 1,
            )
        },
        colors = FilterChipDefaults.filterChipColors(
            containerColor = Color.White.copy(alpha = 0.08f),
            labelColor = Color.White.copy(alpha = 0.82f),
            selectedContainerColor = YaMusicColors.YandexYellow,
            selectedLabelColor = Color(0xFF141414),
        ),
        border = FilterChipDefaults.filterChipBorder(
            enabled = true,
            selected = selected,
            borderColor = Color.White.copy(alpha = 0.16f),
            selectedBorderColor = YaMusicColors.YandexYellow,
        ),
    )
}

@Composable
private fun KinStepper(
    label: String,
    valueText: String,
    onPrev: () -> Unit,
    onNext: () -> Unit,
    onReset: () -> Unit,
) {
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Text(
            text = label,
            color = Color.White.copy(alpha = 0.7f),
            fontSize = 12.sp,
            fontWeight = FontWeight.SemiBold,
        )
        Surface(
            modifier = Modifier.fillMaxWidth(),
            shape = RoundedCornerShape(999.dp),
            color = Color.White.copy(alpha = 0.08f),
            border = BorderStroke(1.dp, Color.White.copy(alpha = 0.14f)),
        ) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 4.dp, vertical = 2.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                IconButton(
                    onClick = onPrev,
                    modifier = Modifier.size(36.dp),
                ) {
                    Icon(
                        imageVector = Icons.Rounded.ChevronLeft,
                        contentDescription = null,
                        tint = Color.White,
                    )
                }
                Box(
                    modifier = Modifier
                        .weight(1f)
                        .clip(CircleShape)
                        .clickable(onClick = onReset)
                        .padding(vertical = 8.dp),
                    contentAlignment = Alignment.Center,
                ) {
                    Text(
                        text = valueText,
                        color = Color.White,
                        fontSize = 13.sp,
                        fontWeight = FontWeight.SemiBold,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        textAlign = TextAlign.Center,
                    )
                }
                IconButton(
                    onClick = onNext,
                    modifier = Modifier.size(36.dp),
                ) {
                    Icon(
                        imageVector = Icons.Rounded.ChevronRight,
                        contentDescription = null,
                        tint = Color.White,
                    )
                }
            }
        }
    }
}

@Composable
private fun KinSliderRow(
    label: String,
    value: Float,
    range: ClosedFloatingPointRange<Float>,
    display: String,
    onValueChange: (Float) -> Unit,
) {
    Column {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Text(
                text = label,
                color = Color.White.copy(alpha = 0.72f),
                fontSize = 12.sp,
                fontWeight = FontWeight.Medium,
            )
            Text(
                text = display,
                color = Color.White,
                fontSize = 12.sp,
                fontWeight = FontWeight.SemiBold,
            )
        }
        Slider(
            value = value.coerceIn(range.start, range.endInclusive),
            onValueChange = onValueChange,
            valueRange = range,
            colors = SliderDefaults.colors(
                thumbColor = YaMusicColors.YandexYellow,
                activeTrackColor = YaMusicColors.YandexYellow,
                inactiveTrackColor = Color.White.copy(alpha = 0.16f),
            ),
        )
    }
}

@Composable
private fun KinToggleRow(
    label: String,
    checked: Boolean,
    onCheckedChange: (Boolean) -> Unit,
) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(10.dp))
            .clickable { onCheckedChange(!checked) }
            .padding(vertical = 4.dp),
        horizontalArrangement = Arrangement.SpaceBetween,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            text = label,
            color = Color.White.copy(alpha = 0.88f),
            fontSize = 14.sp,
            fontWeight = FontWeight.Medium,
            modifier = Modifier.weight(1f),
        )
        Switch(
            checked = checked,
            onCheckedChange = onCheckedChange,
            colors = SwitchDefaults.colors(
                checkedThumbColor = Color(0xFF141414),
                checkedTrackColor = YaMusicColors.YandexYellow,
                uncheckedThumbColor = Color.White,
                uncheckedTrackColor = Color.White.copy(alpha = 0.18f),
            ),
        )
    }
}

private fun applyKineticPreset(base: KineticConfigDto, preset: UByte): KineticConfigDto {
    return when (preset.toInt()) {
        0 -> base.copy(
            preset = 0u,
            layoutMode = -1,
            transitionMode = -1,
            cameraMode = 0u,
            cameraAmount = 1.0f,
            reactivity = 1.0f,
            fontStyle = 6u,
            outlineAccents = true,
            fontScale = 1.0f,
            speed = 1.0f,
            glow = true,
            flashes = true,
        )
        1 -> base.copy(
            preset = 1u,
            layoutMode = -2,
            transitionMode = -3,
            cameraMode = 3u,
            cameraAmount = 1.45f,
            reactivity = 1.6f,
            fontStyle = 3u,
            outlineAccents = true,
            fontScale = 1.12f,
            speed = 1.25f,
            glow = true,
            flashes = true,
        )
        2 -> base.copy(
            preset = 2u,
            layoutMode = -3,
            transitionMode = -2,
            cameraMode = 4u,
            cameraAmount = 0.65f,
            reactivity = 0.65f,
            fontStyle = 0u,
            outlineAccents = false,
            fontScale = 0.96f,
            speed = 0.85f,
            glow = true,
            flashes = false,
        )
        3 -> base.copy(
            preset = 3u,
            layoutMode = -4,
            transitionMode = -1,
            cameraMode = 1u,
            cameraAmount = 0.9f,
            reactivity = 1.1f,
            fontStyle = 1u,
            outlineAccents = true,
            fontScale = 1.08f,
            speed = 1.05f,
            glow = true,
            flashes = true,
        )
        else -> base.copy(
            preset = 4u,
            layoutMode = -1,
            transitionMode = -1,
            cameraMode = 3u,
            cameraAmount = 1.75f,
            reactivity = 1.85f,
            fontStyle = 6u,
            outlineAccents = true,
            fontScale = 1.15f,
            speed = 1.35f,
            glow = true,
            flashes = true,
        )
    }
}
