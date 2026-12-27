package io.github.adequateee.yamusicrusted.ui.wave

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.FilterChipDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import coil3.compose.AsyncImage
import io.github.adequateee.yamusicrusted.ui.theme.YaMusicColors
import java.util.Locale
import uniffi.yamusic.WaveOptionDto
import uniffi.yamusic.WaveSettingGroupDto

@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
fun WaveSettingsSheet(
    groups: List<WaveSettingGroupDto>,
    activeSeeds: List<String>,
    loading: Boolean,
    error: String?,
    onRetry: () -> Unit,
    onApply: (List<String>) -> Unit,
    onReset: () -> Unit,
    onDismiss: () -> Unit,
) {
    val isRu = remember { Locale.getDefault().language == "ru" }
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    val colors = MaterialTheme.colorScheme

    val selectedByGroup = remember { mutableStateMapOf<Int, String>() }

    LaunchedEffect(groups, activeSeeds) {
        selectedByGroup.clear()
        val activeSet = activeSeeds.toSet()
        groups.forEachIndexed { index, group ->
            val match = group.options.firstOrNull { !it.isAny && it.seed in activeSet }
            if (match != null) {
                selectedByGroup[index] = match.seed
            }
        }
    }

    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = sheetState,
        containerColor = colors.surfaceContainerHigh,
        contentColor = colors.onSurface,
        shape = RoundedCornerShape(topStart = 28.dp, topEnd = 28.dp),
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .navigationBarsPadding()
                .padding(horizontal = 20.dp)
                .padding(bottom = 20.dp),
            verticalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            Text(
                text = if (isRu) "Настройка волны" else "Tune your wave",
                color = colors.onSurface,
                fontSize = 20.sp,
                fontWeight = FontWeight.Bold,
            )

            when {
                loading -> {
                    Box(
                        modifier = Modifier
                            .fillMaxWidth()
                            .height(160.dp),
                        contentAlignment = Alignment.Center,
                    ) {
                        CircularProgressIndicator(
                            modifier = Modifier.size(32.dp),
                            color = YaMusicColors.YandexYellow,
                            strokeWidth = 3.dp,
                        )
                    }
                }
                error != null -> {
                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(vertical = 24.dp),
                        horizontalAlignment = Alignment.CenterHorizontally,
                        verticalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        Text(
                            text = error.ifBlank {
                                if (isRu) "Не удалось загрузить настройки волны" else "Failed to load wave settings"
                            },
                            color = colors.onSurfaceVariant,
                            fontSize = 14.sp,
                            textAlign = TextAlign.Center,
                        )
                        TextButton(onClick = onRetry) {
                            Text(
                                text = if (isRu) "Повторить" else "Retry",
                                color = YaMusicColors.YandexYellow,
                                fontWeight = FontWeight.SemiBold,
                            )
                        }
                    }
                }
                groups.isEmpty() -> {
                    Box(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(vertical = 28.dp),
                        contentAlignment = Alignment.Center,
                    ) {
                        Text(
                            text = if (isRu) "Нет доступных настроек" else "No settings available",
                            color = colors.onSurfaceVariant,
                            fontSize = 14.sp,
                        )
                    }
                }
                else -> {
                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .weight(1f, fill = false)
                            .verticalScroll(rememberScrollState()),
                        verticalArrangement = Arrangement.spacedBy(16.dp),
                    ) {
                        groups.forEachIndexed { groupIndex, group ->
                            WaveSettingGroupSection(
                                group = group,
                                selectedSeed = selectedByGroup[groupIndex],
                                onSelectOption = { option ->
                                    if (option.isAny) {
                                        selectedByGroup.remove(groupIndex)
                                    } else if (selectedByGroup[groupIndex] == option.seed) {
                                        selectedByGroup.remove(groupIndex)
                                    } else {
                                        selectedByGroup[groupIndex] = option.seed
                                    }
                                },
                            )
                        }
                    }
                }
            }

            Spacer(modifier = Modifier.height(2.dp))

            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                OutlinedButton(
                    onClick = {
                        selectedByGroup.clear()
                        onReset()
                    },
                    modifier = Modifier.weight(1f),
                    shape = RoundedCornerShape(14.dp),
                ) {
                    Text(
                        text = if (isRu) "Сбросить" else "Reset",
                        fontWeight = FontWeight.SemiBold,
                    )
                }

                Button(
                    onClick = {
                        val seeds = groups.indices.mapNotNull { selectedByGroup[it] }
                        onApply(seeds)
                    },
                    enabled = !loading && error == null,
                    modifier = Modifier.weight(1f),
                    shape = RoundedCornerShape(14.dp),
                    colors = ButtonDefaults.buttonColors(
                        containerColor = YaMusicColors.YandexYellow,
                        contentColor = Color(0xFF141414),
                    ),
                ) {
                    Text(
                        text = if (isRu) "Применить" else "Apply",
                        fontWeight = FontWeight.Bold,
                    )
                }
            }
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun WaveSettingGroupSection(
    group: WaveSettingGroupDto,
    selectedSeed: String?,
    onSelectOption: (WaveOptionDto) -> Unit,
) {
    val colors = MaterialTheme.colorScheme

    Column(
        modifier = Modifier.fillMaxWidth(),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Text(
            text = group.name,
            color = colors.onSurface,
            fontSize = 15.sp,
            fontWeight = FontWeight.SemiBold,
        )

        FlowRow(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            group.options.forEach { option ->
                val selected = if (option.isAny) {
                    selectedSeed == null
                } else {
                    selectedSeed == option.seed
                }
                val iconUrl = option.imageUrl?.trim()?.takeIf { it.isNotEmpty() }

                FilterChip(
                    selected = selected,
                    onClick = { onSelectOption(option) },
                    shape = RoundedCornerShape(999.dp),
                    leadingIcon = if (iconUrl != null) {
                        {
                            AsyncImage(
                                model = iconUrl,
                                contentDescription = null,
                                contentScale = ContentScale.Crop,
                                modifier = Modifier
                                    .size(20.dp)
                                    .clip(CircleShape),
                            )
                        }
                    } else {
                        null
                    },
                    label = {
                        Text(
                            text = option.name,
                            fontSize = 13.sp,
                            fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Normal,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    },
                    colors = FilterChipDefaults.filterChipColors(
                        containerColor = colors.surfaceVariant,
                        labelColor = colors.onSurface,
                        selectedContainerColor = YaMusicColors.YandexYellow,
                        selectedLabelColor = Color(0xFF141414),
                    ),
                    border = FilterChipDefaults.filterChipBorder(
                        enabled = true,
                        selected = selected,
                        borderColor = colors.outline,
                        selectedBorderColor = YaMusicColors.YandexYellow,
                    ),
                )
            }
        }
    }
}
