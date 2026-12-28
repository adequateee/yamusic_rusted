package io.github.adequateee.yamusicrusted.ui.player

import android.widget.Toast
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.VolumeUp
import androidx.compose.material.icons.rounded.CheckCircle
import androidx.compose.material.icons.rounded.Computer
import androidx.compose.material.icons.rounded.DevicesOther
import androidx.compose.material.icons.rounded.NightlightRound
import androidx.compose.material.icons.rounded.PhoneAndroid
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.Speaker
import androidx.compose.material.icons.rounded.Tv
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.adequateee.yamusicrusted.core.PlayerRepository
import io.github.adequateee.yamusicrusted.core.SleepTimerManager
import io.github.adequateee.yamusicrusted.ui.components.formatSeconds
import io.github.adequateee.yamusicrusted.ui.theme.YaMusicColors
import java.util.Locale
import kotlin.math.roundToInt
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.yamusic.PlayerSnapshot
import uniffi.yamusic.TrackAnalysisDto
import uniffi.yamusic.YnisonDeviceDto
import uniffi.yamusic.fetchYnisonDevices
import uniffi.yamusic.transferToDevice

private val CHROMA_NOTES = arrayOf("C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B")

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun DevicesSheet(
    onDismiss: () -> Unit,
) {
    val isRu = remember { Locale.getDefault().language == "ru" }
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val colors = MaterialTheme.colorScheme
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)

    val remoteState by PlayerRepository.remoteState.collectAsStateWithLifecycle()
    val localSnap by PlayerRepository.snapshot.collectAsStateWithLifecycle()
    val controllingRemote = PlayerRepository.isControllingRemote(localSnap, remoteState)

    var reloadTick by remember { mutableIntStateOf(0) }
    var loading by remember { mutableStateOf(true) }
    var transferringId by remember { mutableStateOf<String?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    var devices by remember { mutableStateOf<List<YnisonDeviceDto>>(emptyList()) }
    var remoteVolDragging by remember { mutableStateOf(false) }
    var remoteVolValue by remember(remoteState.deviceId) {
        mutableFloatStateOf(remoteState.volume.coerceIn(0f, 1f))
    }

    LaunchedEffect(remoteState.volume, remoteVolDragging) {
        if (!remoteVolDragging) {
            remoteVolValue = remoteState.volume.coerceIn(0f, 1f)
        }
    }

    LaunchedEffect(remoteState.devices) {
        if (remoteState.devices.isNotEmpty()) {
            devices = remoteState.devices
            loading = false
            error = null
        }
    }

    LaunchedEffect(reloadTick) {
        loading = true
        error = null
        try {
            devices = withContext(Dispatchers.IO) { fetchYnisonDevices() }
        } catch (e: CancellationException) {
            throw e
        } catch (t: Throwable) {
            error = t.message
        } finally {
            loading = false
        }
    }

    fun selectDevice(deviceId: String?) {
        val key = deviceId ?: "__self__"
        if (transferringId != null) return
        scope.launch {
            transferringId = key
            try {
                withContext(Dispatchers.IO) { transferToDevice(deviceId) }
                Toast.makeText(
                    context,
                    if (isRu) "Воспроизведение перенесено" else "Playback transferred",
                    Toast.LENGTH_SHORT,
                ).show()
                reloadTick++
            } catch (e: CancellationException) {
                throw e
            } catch (t: Throwable) {
                Toast.makeText(
                    context,
                    t.message ?: if (isRu) "Не удалось перенести воспроизведение" else "Transfer failed",
                    Toast.LENGTH_SHORT,
                ).show()
            } finally {
                transferringId = null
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
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Column {
                    Text(
                        text = if (isRu) "Устройства Ynison" else "Ynison devices",
                        color = colors.onSurface,
                        fontSize = 20.sp,
                        fontWeight = FontWeight.Bold,
                    )
                    Text(
                        text = if (isRu) "Переключение между клиентами Яндекса" else "Switch playback between Yandex clients",
                        color = colors.onSurfaceVariant,
                        fontSize = 12.sp,
                    )
                }
                IconButton(
                    onClick = { reloadTick++ },
                    enabled = !loading,
                ) {
                    if (loading) {
                        CircularProgressIndicator(
                            modifier = Modifier.size(18.dp),
                            color = YaMusicColors.YandexYellow,
                            strokeWidth = 2.dp,
                        )
                    } else {
                        Icon(
                            imageVector = Icons.Rounded.Refresh,
                            contentDescription = if (isRu) "Обновить" else "Refresh",
                            tint = colors.onSurfaceVariant,
                        )
                    }
                }
            }

            DeviceRow(
                title = if (isRu) "Это устройство" else "This device",
                subtitle = if (isRu) "Локальное воспроизведение" else "Local playback",
                icon = Icons.Rounded.PhoneAndroid,
                active = !controllingRemote && devices.none { it.active },
                busy = transferringId == "__self__",
                onClick = { selectDevice(null) },
            )

            if (controllingRemote && remoteState.deviceId.isNotBlank()) {
                Surface(
                    shape = RoundedCornerShape(14.dp),
                    color = colors.surface,
                    border = BorderStroke(1.dp, YaMusicColors.YandexYellow.copy(alpha = 0.35f)),
                ) {
                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 14.dp, vertical = 10.dp),
                        verticalArrangement = Arrangement.spacedBy(4.dp),
                    ) {
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            Icon(
                                imageVector = Icons.AutoMirrored.Rounded.VolumeUp,
                                contentDescription = null,
                                tint = YaMusicColors.YandexYellow,
                                modifier = Modifier.size(18.dp),
                            )
                            Text(
                                text = if (isRu) {
                                    "Громкость: ${remoteState.deviceTitle}"
                                } else {
                                    "Volume: ${remoteState.deviceTitle}"
                                },
                                color = colors.onSurface,
                                fontSize = 13.sp,
                                fontWeight = FontWeight.SemiBold,
                                modifier = Modifier.weight(1f),
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                            Text(
                                text = "${(remoteVolValue * 100f).roundToInt()}%",
                                color = YaMusicColors.YandexYellow,
                                fontSize = 12.sp,
                                fontFamily = FontFamily.Monospace,
                            )
                        }
                        Slider(
                            value = remoteVolValue,
                            onValueChange = {
                                remoteVolDragging = true
                                remoteVolValue = it
                            },
                            onValueChangeFinished = {
                                remoteVolDragging = false
                                PlayerRepository.setRemoteVolume(remoteState.deviceId, remoteVolValue)
                            },
                            valueRange = 0f..1f,
                            colors = SliderDefaults.colors(
                                thumbColor = YaMusicColors.YandexYellow,
                                activeTrackColor = YaMusicColors.YandexYellow,
                                inactiveTrackColor = colors.outline,
                            ),
                        )
                    }
                }
            }

            HorizontalDivider(color = colors.outline.copy(alpha = 0.4f))

            when {
                loading && devices.isEmpty() -> {
                    Box(
                        modifier = Modifier
                            .fillMaxWidth()
                            .height(100.dp),
                        contentAlignment = Alignment.Center,
                    ) {
                        CircularProgressIndicator(
                            color = YaMusicColors.YandexYellow,
                            strokeWidth = 3.dp,
                            modifier = Modifier.size(28.dp),
                        )
                    }
                }
                error != null && devices.isEmpty() -> {
                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(vertical = 18.dp),
                        horizontalAlignment = Alignment.CenterHorizontally,
                    ) {
                        Text(
                            text = error.orEmpty().ifBlank {
                                if (isRu) "Не удалось получить список устройств" else "Couldn't load devices"
                            },
                            color = colors.onSurfaceVariant,
                            fontSize = 13.sp,
                            textAlign = TextAlign.Center,
                        )
                        TextButton(onClick = { reloadTick++ }) {
                            Text(
                                text = if (isRu) "Повторить" else "Retry",
                                color = YaMusicColors.YandexYellow,
                                fontWeight = FontWeight.SemiBold,
                            )
                        }
                    }
                }
                devices.isEmpty() -> {
                    Text(
                        text = if (isRu) "Другие активные устройства не найдены" else "No other active devices found",
                        color = colors.onSurfaceVariant,
                        fontSize = 13.sp,
                        textAlign = TextAlign.Center,
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(vertical = 20.dp),
                    )
                }
                else -> {
                    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        devices.forEach { device ->
                            DeviceRow(
                                title = device.title.ifBlank { device.kind },
                                subtitle = device.kind,
                                icon = deviceIconForKind(device.kind),
                                active = device.active,
                                busy = transferringId == device.id,
                                onClick = { selectDevice(device.id) },
                            )
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun DeviceRow(
    title: String,
    subtitle: String,
    icon: ImageVector,
    active: Boolean,
    busy: Boolean,
    onClick: () -> Unit,
) {
    val colors = MaterialTheme.colorScheme
    Surface(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(14.dp))
            .clickable(enabled = !busy, onClick = onClick),
        shape = RoundedCornerShape(14.dp),
        color = if (active) YaMusicColors.YandexYellow.copy(alpha = 0.14f) else colors.surface,
        border = BorderStroke(
            1.dp,
            if (active) YaMusicColors.YandexYellow.copy(alpha = 0.55f) else colors.outline.copy(alpha = 0.5f),
        ),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 14.dp, vertical = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(
                imageVector = icon,
                contentDescription = null,
                tint = if (active) YaMusicColors.YandexYellow else colors.onSurfaceVariant,
                modifier = Modifier.size(24.dp),
            )
            Spacer(modifier = Modifier.width(12.dp))
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    text = title,
                    color = if (active) YaMusicColors.YandexYellow else colors.onSurface,
                    fontSize = 15.sp,
                    fontWeight = if (active) FontWeight.Bold else FontWeight.Medium,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                if (subtitle.isNotBlank()) {
                    Text(
                        text = subtitle,
                        color = colors.onSurfaceVariant,
                        fontSize = 12.sp,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
            when {
                busy -> CircularProgressIndicator(
                    modifier = Modifier.size(18.dp),
                    color = YaMusicColors.YandexYellow,
                    strokeWidth = 2.dp,
                )
                active -> Icon(
                    imageVector = Icons.Rounded.CheckCircle,
                    contentDescription = null,
                    tint = YaMusicColors.YandexYellow,
                    modifier = Modifier.size(20.dp),
                )
            }
        }
    }
}

private fun deviceIconForKind(kind: String): ImageVector {
    val k = kind.lowercase(Locale.ROOT)
    return when {
        "speaker" in k || "station" in k || "alice" in k || "smart" in k -> Icons.Rounded.Speaker
        "tv" in k -> Icons.Rounded.Tv
        "android" in k || "ios" in k || "phone" in k || "mobile" in k -> Icons.Rounded.PhoneAndroid
        "desktop" in k || "web" in k || "pc" in k || "mac" in k || "linux" in k -> Icons.Rounded.Computer
        else -> Icons.Rounded.DevicesOther
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SleepTimerSheet(
    onDismiss: () -> Unit,
) {
    val isRu = remember { Locale.getDefault().language == "ru" }
    val colors = MaterialTheme.colorScheme
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    val timerState by SleepTimerManager.state.collectAsStateWithLifecycle()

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
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    Icon(
                        imageVector = Icons.Rounded.NightlightRound,
                        contentDescription = null,
                        tint = YaMusicColors.YandexYellow,
                    )
                    Text(
                        text = if (isRu) "Таймер сна" else "Sleep timer",
                        color = colors.onSurface,
                        fontSize = 20.sp,
                        fontWeight = FontWeight.Bold,
                    )
                }

                when (val s = timerState) {
                    is SleepTimerManager.SleepTimerState.Countdown -> {
                        Surface(
                            shape = RoundedCornerShape(999.dp),
                            color = YaMusicColors.YandexYellow.copy(alpha = 0.2f),
                        ) {
                            Text(
                                text = formatSeconds(s.remainingSec.toFloat()),
                                color = YaMusicColors.YandexYellow,
                                fontSize = 12.sp,
                                fontFamily = FontFamily.Monospace,
                                fontWeight = FontWeight.Bold,
                                modifier = Modifier.padding(horizontal = 10.dp, vertical = 4.dp),
                            )
                        }
                    }
                    SleepTimerManager.SleepTimerState.AfterTrack -> {
                        Surface(
                            shape = RoundedCornerShape(999.dp),
                            color = YaMusicColors.YandexYellow.copy(alpha = 0.2f),
                        ) {
                            Text(
                                text = if (isRu) "После трека" else "After track",
                                color = YaMusicColors.YandexYellow,
                                fontSize = 12.sp,
                                fontWeight = FontWeight.Bold,
                                modifier = Modifier.padding(horizontal = 10.dp, vertical = 4.dp),
                            )
                        }
                    }
                    SleepTimerManager.SleepTimerState.Off -> Unit
                }
            }

            TimerOptionRow(
                label = if (isRu) "Выкл" else "Off",
                selected = timerState is SleepTimerManager.SleepTimerState.Off,
                onClick = {
                    SleepTimerManager.cancel()
                    onDismiss()
                },
            )

            listOf(15, 30, 45, 60, 90).forEach { minutes ->
                val selected = (timerState as? SleepTimerManager.SleepTimerState.Countdown)?.let {
                    it.remainingSec in ((minutes - 1) * 60 + 1)..(minutes * 60)
                } == true
                TimerOptionRow(
                    label = if (isRu) "$minutes мин" else "$minutes min",
                    selected = selected,
                    onClick = {
                        SleepTimerManager.setMinutes(minutes)
                        onDismiss()
                    },
                )
            }

            TimerOptionRow(
                label = if (isRu) "После трека" else "After current track",
                selected = timerState is SleepTimerManager.SleepTimerState.AfterTrack,
                onClick = {
                    SleepTimerManager.setAfterTrack()
                    onDismiss()
                },
            )
        }
    }
}

@Composable
private fun TimerOptionRow(
    label: String,
    selected: Boolean,
    onClick: () -> Unit,
) {
    val colors = MaterialTheme.colorScheme
    Surface(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(14.dp))
            .clickable(onClick = onClick),
        shape = RoundedCornerShape(14.dp),
        color = if (selected) YaMusicColors.YandexYellow.copy(alpha = 0.14f) else colors.surface,
        border = BorderStroke(
            1.dp,
            if (selected) YaMusicColors.YandexYellow.copy(alpha = 0.55f) else colors.outline.copy(alpha = 0.4f),
        ),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 16.dp, vertical = 14.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Text(
                text = label,
                color = if (selected) YaMusicColors.YandexYellow else colors.onSurface,
                fontSize = 15.sp,
                fontWeight = if (selected) FontWeight.Bold else FontWeight.Medium,
            )
            if (selected) {
                Icon(
                    imageVector = Icons.Rounded.CheckCircle,
                    contentDescription = null,
                    tint = YaMusicColors.YandexYellow,
                    modifier = Modifier.size(20.dp),
                )
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun AudioInfoSheet(
    snapshot: PlayerSnapshot,
    onDismiss: () -> Unit,
) {
    val isRu = remember { Locale.getDefault().language == "ru" }
    val colors = MaterialTheme.colorScheme
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    val analysis: TrackAnalysisDto? = snapshot.analysis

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
                .padding(bottom = 22.dp),
            verticalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Text(
                    text = if (isRu) "Аудио-инфо" else "Audio info",
                    color = colors.onSurface,
                    fontSize = 20.sp,
                    fontWeight = FontWeight.Bold,
                )
                if (analysis?.analyzing == true) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        CircularProgressIndicator(
                            modifier = Modifier.size(14.dp),
                            color = YaMusicColors.YandexYellow,
                            strokeWidth = 2.dp,
                        )
                        Text(
                            text = if (isRu) "Анализ…" else "Analyzing…",
                            color = colors.onSurfaceVariant,
                            fontSize = 12.sp,
                        )
                    }
                }
            }

            // Stream details grid
            val sampleRateText = analysis?.sampleRate?.takeIf { it > 0u }?.let { sr ->
                val khz = sr.toFloat() / 1000f
                if (kotlin.math.abs(khz - khz.roundToInt()) < 0.05f) {
                    "${khz.roundToInt()} ${if (isRu) "кГц" else "kHz"}"
                } else {
                    String.format(Locale.US, "%.1f %s", khz, if (isRu) "кГц" else "kHz")
                }
            } ?: "—"

            val channelsCount = analysis?.channels?.toInt() ?: 0
            val channelsText = when (channelsCount) {
                1 -> if (isRu) "Моно" else "Mono"
                2 -> if (isRu) "Стерео" else "Stereo"
                in 3..64 -> if (isRu) "$channelsCount кан." else "$channelsCount ch"
                else -> "—"
            }

            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                InfoMetricCard(
                    label = if (isRu) "Формат" else "Format",
                    value = snapshot.format.ifBlank { "—" },
                    modifier = Modifier.weight(1f),
                )
                InfoMetricCard(
                    label = if (isRu) "Частота" else "Sample rate",
                    value = sampleRateText,
                    modifier = Modifier.weight(1f),
                )
                InfoMetricCard(
                    label = if (isRu) "Каналы" else "Channels",
                    value = channelsText,
                    modifier = Modifier.weight(1f),
                )
            }

            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                InfoMetricCard(
                    label = "BPM",
                    value = analysis?.bpm?.toString() ?: "—",
                    accent = true,
                    modifier = Modifier.weight(1f),
                )
                InfoMetricCard(
                    label = if (isRu) "Тональность" else "Key",
                    value = analysis?.keyLabel?.ifBlank { "—" } ?: "—",
                    accent = true,
                    modifier = Modifier.weight(1.7f),
                )
            }

            val confidence = (analysis?.keyConfidence ?: 0f).coerceIn(0f, 1f)
            if (analysis != null && analysis.keyLabel.isNotBlank()) {
                Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                    ) {
                        Text(
                            text = if (isRu) "Уверенность тональности" else "Key confidence",
                            color = colors.onSurfaceVariant,
                            fontSize = 12.sp,
                        )
                        Text(
                            text = "${(confidence * 100f).roundToInt()}%",
                            color = colors.onSurface,
                            fontSize = 12.sp,
                            fontFamily = FontFamily.Monospace,
                            fontWeight = FontWeight.SemiBold,
                        )
                    }
                    LinearProgressIndicator(
                        progress = { confidence },
                        modifier = Modifier
                            .fillMaxWidth()
                            .height(6.dp)
                            .clip(CircleShape),
                        color = YaMusicColors.YandexYellow,
                        trackColor = colors.surfaceVariant,
                    )
                }
            }

            // 12-bar chromagram
            val chroma = analysis?.chroma.orEmpty()
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(
                    text = if (isRu) "Хромаграмма" else "Chromagram",
                    color = colors.onSurfaceVariant,
                    fontSize = 12.sp,
                    fontWeight = FontWeight.SemiBold,
                )
                Surface(
                    modifier = Modifier.fillMaxWidth(),
                    shape = RoundedCornerShape(16.dp),
                    color = colors.surface,
                    border = BorderStroke(1.dp, colors.outline.copy(alpha = 0.5f)),
                ) {
                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 12.dp, vertical = 14.dp),
                        verticalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        ChromagramBars(
                            values = List(12) { idx -> chroma.getOrElse(idx) { 0f } },
                            modifier = Modifier
                                .fillMaxWidth()
                                .height(104.dp),
                        )
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.SpaceBetween,
                        ) {
                            CHROMA_NOTES.forEach { note ->
                                Text(
                                    text = note,
                                    color = colors.onSurfaceVariant,
                                    fontSize = 10.sp,
                                    fontFamily = FontFamily.Monospace,
                                    textAlign = TextAlign.Center,
                                    modifier = Modifier.weight(1f),
                                )
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun InfoMetricCard(
    label: String,
    value: String,
    modifier: Modifier = Modifier,
    accent: Boolean = false,
) {
    val colors = MaterialTheme.colorScheme
    Surface(
        modifier = modifier,
        shape = RoundedCornerShape(14.dp),
        color = colors.surface,
        border = BorderStroke(1.dp, colors.outline.copy(alpha = 0.5f)),
    ) {
        Column(
            modifier = Modifier.padding(horizontal = 12.dp, vertical = 10.dp),
            verticalArrangement = Arrangement.spacedBy(3.dp),
        ) {
            Text(
                text = label,
                color = colors.onSurfaceVariant,
                fontSize = 11.sp,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                text = value,
                color = if (accent) YaMusicColors.YandexYellow else colors.onSurface,
                fontSize = 14.sp,
                fontWeight = FontWeight.Bold,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

@Composable
private fun ChromagramBars(
    values: List<Float>,
    modifier: Modifier = Modifier,
) {
    val maxVal = (values.maxOrNull() ?: 1f).coerceAtLeast(0.001f)
    val trackColor = Color.White.copy(alpha = 0.08f)

    Canvas(modifier = modifier) {
        val count = 12
        val gap = 6.dp.toPx()
        val barWidth = ((size.width - gap * (count - 1)) / count).coerceAtLeast(2f)
        val radius = CornerRadius(barWidth * 0.35f, barWidth * 0.35f)

        for (i in 0 until count) {
            val v = (values.getOrElse(i) { 0f } / maxVal).coerceIn(0f, 1f)
            val x = i * (barWidth + gap)
            drawRoundRect(
                color = trackColor,
                topLeft = Offset(x, 0f),
                size = Size(barWidth, size.height),
                cornerRadius = radius,
            )
            val barHeight = (size.height * v).coerceAtLeast(if (v > 0.01f) 4.dp.toPx() else 0f)
            if (barHeight > 0f) {
                val y = size.height - barHeight
                drawRoundRect(
                    brush = Brush.verticalGradient(
                        colors = listOf(YaMusicColors.YandexYellow, YaMusicColors.YandexOrange),
                        startY = y,
                        endY = size.height,
                    ),
                    topLeft = Offset(x, y),
                    size = Size(barWidth, barHeight),
                    cornerRadius = radius,
                )
            }
        }
    }
}
