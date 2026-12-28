package io.github.adequateee.yamusicrusted.ui.player

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.AutoAwesome
import androidx.compose.material.icons.rounded.CloseFullscreen
import androidx.compose.material.icons.rounded.OpenInFull
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.Tune
import androidx.compose.material.icons.rounded.ViewAgenda
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.adequateee.yamusicrusted.core.PlayerRepository
import io.github.adequateee.yamusicrusted.ui.theme.YaMusicColors
import java.util.Locale
import kotlin.math.abs
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import uniffi.yamusic.KineticConfigDto
import uniffi.yamusic.LyricsDto
import uniffi.yamusic.fetchLyrics
import uniffi.yamusic.kineticGetConfig
import uniffi.yamusic.kineticLayoutNames
import uniffi.yamusic.kineticReset
import uniffi.yamusic.kineticSetConfig
import uniffi.yamusic.kineticSetLyrics
import uniffi.yamusic.kineticSnapClock
import uniffi.yamusic.kineticTransitionNames

@Composable
fun LyricsView(
    trackId: String,
    posSec: Float,
    playing: Boolean,
    coverAccent: Color,
    modifier: Modifier = Modifier,
    isFullscreen: Boolean = false,
    onToggleFullscreen: (() -> Unit)? = null,
) {
    val isRu = remember { Locale.getDefault().language == "ru" }

    var reloadTick by remember { mutableIntStateOf(0) }
    var loading by remember(trackId) { mutableStateOf(true) }
    var error by remember(trackId) { mutableStateOf<String?>(null) }
    var lyrics by remember(trackId) { mutableStateOf<LyricsDto?>(null) }

    var kineticMode by remember { mutableStateOf(false) }
    var timingOffsetSec by remember(trackId) { mutableFloatStateOf(0f) }

    var showKineticSettings by remember { mutableStateOf(false) }
    var kineticConfig by remember { mutableStateOf(defaultKineticConfig()) }
    var kineticConfigVersion by remember { mutableIntStateOf(0) }
    var layoutNames by remember { mutableStateOf<List<String>>(emptyList()) }
    var transitionNames by remember { mutableStateOf<List<String>>(emptyList()) }
    var activeLayoutName by remember { mutableStateOf("") }
    var activeTransitionName by remember { mutableStateOf("") }

    LaunchedEffect(Unit) {
        withContext(Dispatchers.IO) {
            runCatching { kineticGetConfig() }.getOrNull()?.let { kineticConfig = it }
            runCatching { kineticLayoutNames() }.getOrNull()?.let { layoutNames = it }
            runCatching { kineticTransitionNames() }.getOrNull()?.let { transitionNames = it }
        }
    }

    LaunchedEffect(trackId, reloadTick) {
        loading = true
        error = null
        lyrics = null
        runCatching { kineticReset() }
        try {
            val loaded = withContext(Dispatchers.IO) {
                val res = fetchLyrics(trackId)
                if (res.synced && res.lines.isNotEmpty()) {
                    runCatching { kineticSetLyrics(res.lines) }
                }
                res
            }
            lyrics = loaded
        } catch (e: CancellationException) {
            throw e
        } catch (t: Throwable) {
            error = t.message
        } finally {
            loading = false
        }
    }

    DisposableEffect(trackId) {
        onDispose {
            runCatching { kineticReset() }
        }
    }

    val currentLyrics = lyrics
    val isSynced = currentLyrics?.synced == true && currentLyrics.lines.isNotEmpty()
    val effectivePosSec = (posSec + timingOffsetSec).coerceAtLeast(0f)

    val sourceCaption = remember(currentLyrics?.source, isRu) {
        val src = currentLyrics?.source?.trim().orEmpty()
        if (src.isEmpty()) "" else if (isRu) "Источник: $src" else "Source: $src"
    }

    Column(modifier = modifier.fillMaxSize()) {
        // Top mode switcher + timing offset chips
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 16.dp, vertical = 6.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Surface(
                shape = RoundedCornerShape(999.dp),
                color = Color.Black.copy(alpha = 0.30f),
                border = BorderStroke(1.dp, Color.White.copy(alpha = 0.16f)),
            ) {
                Row(
                    modifier = Modifier.padding(3.dp),
                    horizontalArrangement = Arrangement.spacedBy(2.dp),
                ) {
                    ModePill(
                        label = if (isRu) "Лента" else "Feed",
                        icon = Icons.Rounded.ViewAgenda,
                        selected = !kineticMode,
                        onClick = { kineticMode = false },
                    )
                    ModePill(
                        label = if (isRu) "Кинетика" else "Kinetic",
                        icon = Icons.Rounded.AutoAwesome,
                        selected = kineticMode,
                        onClick = { kineticMode = true },
                    )
                }
            }

            Row(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                if (kineticMode) {
                    IconButton(
                        onClick = { showKineticSettings = true },
                        modifier = Modifier
                            .size(36.dp)
                            .clip(CircleShape)
                            .background(Color.Black.copy(alpha = 0.30f)),
                    ) {
                        Icon(
                            imageVector = Icons.Rounded.Tune,
                            contentDescription = if (isRu) "Настройки кинетики" else "Kinetic settings",
                            tint = Color.White,
                            modifier = Modifier.size(18.dp),
                        )
                    }
                } else if (isSynced) {
                    Text(
                        text = formatOffsetLabel(timingOffsetSec),
                        color = if (abs(timingOffsetSec) > 0.01f) YaMusicColors.YandexYellow else Color.White.copy(alpha = 0.55f),
                        fontSize = 12.sp,
                        fontFamily = FontFamily.Monospace,
                        fontWeight = FontWeight.SemiBold,
                    )
                }

                if (onToggleFullscreen != null) {
                    IconButton(
                        onClick = onToggleFullscreen,
                        modifier = Modifier
                            .size(36.dp)
                            .clip(CircleShape)
                            .background(Color.Black.copy(alpha = 0.36f)),
                    ) {
                        Icon(
                            imageVector = if (isFullscreen) {
                                Icons.Rounded.CloseFullscreen
                            } else {
                                Icons.Rounded.OpenInFull
                            },
                            contentDescription = if (isFullscreen) {
                                if (isRu) "Свернуть текст" else "Collapse lyrics"
                            } else {
                                if (isRu) "На весь экран" else "Expand lyrics"
                            },
                            tint = Color.White,
                            modifier = Modifier.size(18.dp),
                        )
                    }
                }
            }
        }

        if (isSynced) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .horizontalScroll(rememberScrollState())
                    .padding(horizontal = 16.dp, vertical = 2.dp),
                horizontalArrangement = Arrangement.spacedBy(6.dp, Alignment.CenterHorizontally),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                OffsetChip(
                    label = "-0.5s",
                    active = false,
                    onClick = {
                        timingOffsetSec = (timingOffsetSec - 0.5f).coerceIn(-5f, 5f)
                        runCatching { kineticSnapClock() }
                    },
                )
                OffsetChip(
                    label = "-0.1s",
                    active = false,
                    onClick = {
                        timingOffsetSec = (timingOffsetSec - 0.1f).coerceIn(-5f, 5f)
                        runCatching { kineticSnapClock() }
                    },
                )
                OffsetChip(
                    label = if (abs(timingOffsetSec) < 0.01f) "0.0s" else formatOffsetLabel(timingOffsetSec),
                    active = abs(timingOffsetSec) > 0.01f,
                    onClick = {
                        timingOffsetSec = 0f
                        runCatching { kineticSnapClock() }
                    },
                )
                OffsetChip(
                    label = "+0.1s",
                    active = false,
                    onClick = {
                        timingOffsetSec = (timingOffsetSec + 0.1f).coerceIn(-5f, 5f)
                        runCatching { kineticSnapClock() }
                    },
                )
                OffsetChip(
                    label = "+0.5s",
                    active = false,
                    onClick = {
                        timingOffsetSec = (timingOffsetSec + 0.5f).coerceIn(-5f, 5f)
                        runCatching { kineticSnapClock() }
                    },
                )
            }
        }

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .weight(1f),
        ) {
            when {
                loading -> {
                    Box(
                        modifier = Modifier.fillMaxSize(),
                        contentAlignment = Alignment.Center,
                    ) {
                        CircularProgressIndicator(
                            color = YaMusicColors.YandexYellow,
                            strokeWidth = 3.dp,
                            modifier = Modifier.size(34.dp),
                        )
                    }
                }
                error != null -> {
                    Column(
                        modifier = Modifier
                            .fillMaxSize()
                            .padding(24.dp),
                        verticalArrangement = Arrangement.Center,
                        horizontalAlignment = Alignment.CenterHorizontally,
                    ) {
                        Text(
                            text = if (isRu) "Не удалось загрузить текст" else "Failed to load lyrics",
                            color = Color.White.copy(alpha = 0.85f),
                            fontSize = 16.sp,
                            fontWeight = FontWeight.SemiBold,
                            textAlign = TextAlign.Center,
                        )
                        TextButton(onClick = { reloadTick++ }) {
                            Icon(
                                imageVector = Icons.Rounded.Refresh,
                                contentDescription = null,
                                tint = YaMusicColors.YandexYellow,
                                modifier = Modifier.size(18.dp),
                            )
                            Spacer(modifier = Modifier.padding(3.dp))
                            Text(
                                text = if (isRu) "Повторить" else "Retry",
                                color = YaMusicColors.YandexYellow,
                                fontWeight = FontWeight.SemiBold,
                            )
                        }
                    }
                }
                isSynced && kineticMode -> {
                    KineticCanvas(
                        trackId = trackId,
                        posSec = posSec,
                        offsetSec = timingOffsetSec,
                        playing = playing,
                        coverAccent = coverAccent,
                        config = kineticConfig,
                        configVersion = kineticConfigVersion,
                        sourceLabel = sourceCaption,
                        onFrameInfo = { layout, transition ->
                            activeLayoutName = layout
                            activeTransitionName = transition
                        },
                        modifier = Modifier.fillMaxSize(),
                    )
                }
                isSynced -> {
                    val lines = currentLyrics!!.lines
                    val activeIndex = remember(lines, effectivePosSec) {
                        lines.indexOfLast { it.fromSec <= effectivePosSec }
                    }
                    val listState = rememberLazyListState()

                    LaunchedEffect(activeIndex) {
                        if (activeIndex >= 0 && !listState.isScrollInProgress) {
                            val target = (activeIndex - 2).coerceAtLeast(0)
                            listState.animateScrollToItem(target)
                        }
                    }

                    LazyColumn(
                        state = listState,
                        modifier = Modifier.fillMaxSize(),
                        contentPadding = PaddingValues(horizontal = 24.dp, vertical = 28.dp),
                        verticalArrangement = Arrangement.spacedBy(16.dp),
                    ) {
                        itemsIndexed(
                            items = lines,
                            key = { idx, line -> "lyric_${idx}_${line.fromSec}" },
                        ) { idx, line ->
                            val isActive = idx == activeIndex
                            val isPast = activeIndex >= 0 && idx < activeIndex
                            val lineColor = when {
                                isActive -> Color.White
                                isPast -> Color.White.copy(alpha = 0.42f)
                                else -> Color.White.copy(alpha = 0.62f)
                            }
                            Text(
                                text = line.text.ifBlank { "♪" },
                                color = lineColor,
                                fontSize = if (isActive) 24.sp else 19.sp,
                                lineHeight = if (isActive) 30.sp else 25.sp,
                                fontWeight = if (isActive) FontWeight.ExtraBold else FontWeight.SemiBold,
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .clip(RoundedCornerShape(10.dp))
                                    .background(
                                        if (isActive) Color.White.copy(alpha = 0.08f) else Color.Transparent,
                                    )
                                    .padding(horizontal = 10.dp, vertical = 6.dp)
                                    .clickable {
                                        val seekTarget = (line.fromSec - timingOffsetSec).coerceAtLeast(0f)
                                        PlayerRepository.seek(seekTarget)
                                        runCatching { kineticSnapClock() }
                                    },
                            )
                        }

                        if (sourceCaption.isNotBlank()) {
                            item(key = "source") {
                                Text(
                                    text = sourceCaption,
                                    color = Color.White.copy(alpha = 0.36f),
                                    fontSize = 12.sp,
                                    textAlign = TextAlign.Center,
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .padding(top = 12.dp),
                                )
                            }
                        }
                    }
                }
                kineticMode && currentLyrics != null && currentLyrics.plainText.isNotBlank() -> {
                    Column(
                        modifier = Modifier
                            .fillMaxSize()
                            .padding(24.dp),
                        verticalArrangement = Arrangement.Center,
                        horizontalAlignment = Alignment.CenterHorizontally,
                    ) {
                        Text(
                            text = if (isRu) {
                                "Для этого трека доступен только текст без таймингов"
                            } else {
                                "Only unsynced lyrics are available for this track"
                            },
                            color = Color.White.copy(alpha = 0.78f),
                            fontSize = 16.sp,
                            fontWeight = FontWeight.SemiBold,
                            textAlign = TextAlign.Center,
                        )
                        Spacer(modifier = Modifier.height(14.dp))
                        Button(
                            onClick = { kineticMode = false },
                            colors = ButtonDefaults.buttonColors(
                                containerColor = YaMusicColors.YandexYellow,
                                contentColor = Color(0xFF141414),
                            ),
                            shape = RoundedCornerShape(999.dp),
                        ) {
                            Text(
                                text = if (isRu) "Открыть в ленте" else "Open in feed",
                                fontWeight = FontWeight.Bold,
                            )
                        }
                    }
                }
                currentLyrics != null && currentLyrics.plainText.isNotBlank() -> {
                    Column(
                        modifier = Modifier
                            .fillMaxSize()
                            .verticalScroll(rememberScrollState())
                            .padding(horizontal = 24.dp, vertical = 20.dp),
                        verticalArrangement = Arrangement.spacedBy(16.dp),
                    ) {
                        Text(
                            text = currentLyrics.plainText,
                            color = Color.White.copy(alpha = 0.88f),
                            fontSize = 18.sp,
                            lineHeight = 27.sp,
                            fontWeight = FontWeight.Medium,
                        )
                        if (sourceCaption.isNotBlank()) {
                            Text(
                                text = sourceCaption,
                                color = Color.White.copy(alpha = 0.36f),
                                fontSize = 12.sp,
                                textAlign = TextAlign.Center,
                                modifier = Modifier.fillMaxWidth(),
                            )
                        }
                    }
                }
                else -> {
                    Column(
                        modifier = Modifier
                            .fillMaxSize()
                            .padding(24.dp),
                        verticalArrangement = Arrangement.Center,
                        horizontalAlignment = Alignment.CenterHorizontally,
                    ) {
                        Text(
                            text = if (isRu) "Текста этой песни пока нет" else "No lyrics available yet",
                            color = Color.White.copy(alpha = 0.68f),
                            fontSize = 16.sp,
                            fontWeight = FontWeight.SemiBold,
                            textAlign = TextAlign.Center,
                        )
                        TextButton(onClick = { reloadTick++ }) {
                            Text(
                                text = if (isRu) "Повторить поиск" else "Retry search",
                                color = YaMusicColors.YandexYellow,
                                fontWeight = FontWeight.SemiBold,
                            )
                        }
                    }
                }
            }
        }
    }

    if (showKineticSettings) {
        KineticSettingsSheet(
            initialConfig = kineticConfig,
            layoutNames = layoutNames,
            transitionNames = transitionNames,
            activeLayoutName = activeLayoutName,
            activeTransitionName = activeTransitionName,
            onApply = { updated ->
                kineticConfig = updated
                kineticConfigVersion++
                runCatching { kineticSetConfig(updated) }
            },
            onReset = {
                val defaults = defaultKineticConfig().copy(
                    fpsMode = kineticConfig.fpsMode,
                )
                kineticConfig = defaults
                kineticConfigVersion++
                runCatching { kineticSetConfig(defaults) }
            },
            onDismiss = { showKineticSettings = false },
        )
    }
}

@Composable
private fun ModePill(
    label: String,
    icon: androidx.compose.ui.graphics.vector.ImageVector,
    selected: Boolean,
    onClick: () -> Unit,
) {
    Row(
        modifier = Modifier
            .clip(RoundedCornerShape(999.dp))
            .background(if (selected) YaMusicColors.YandexYellow else Color.Transparent)
            .clickable(onClick = onClick)
            .padding(horizontal = 12.dp, vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(5.dp),
    ) {
        Icon(
            imageVector = icon,
            contentDescription = null,
            tint = if (selected) Color(0xFF141414) else Color.White.copy(alpha = 0.8f),
            modifier = Modifier.size(15.dp),
        )
        Text(
            text = label,
            color = if (selected) Color(0xFF141414) else Color.White.copy(alpha = 0.84f),
            fontSize = 12.sp,
            fontWeight = if (selected) FontWeight.Bold else FontWeight.Medium,
        )
    }
}

@Composable
private fun OffsetChip(
    label: String,
    active: Boolean,
    onClick: () -> Unit,
) {
    Surface(
        modifier = Modifier
            .clip(RoundedCornerShape(999.dp))
            .clickable(onClick = onClick),
        shape = RoundedCornerShape(999.dp),
        color = if (active) YaMusicColors.YandexYellow.copy(alpha = 0.22f) else Color.White.copy(alpha = 0.08f),
        border = BorderStroke(
            1.dp,
            if (active) YaMusicColors.YandexYellow.copy(alpha = 0.65f) else Color.White.copy(alpha = 0.14f),
        ),
    ) {
        Text(
            text = label,
            color = if (active) YaMusicColors.YandexYellow else Color.White.copy(alpha = 0.82f),
            fontSize = 11.sp,
            fontFamily = FontFamily.Monospace,
            fontWeight = if (active) FontWeight.Bold else FontWeight.Medium,
            modifier = Modifier.padding(horizontal = 10.dp, vertical = 4.dp),
        )
    }
}

private fun formatOffsetLabel(offsetSec: Float): String {
    val sign = if (offsetSec > 0.005f) "+" else ""
    return "$sign${String.format(Locale.US, "%.1fs", offsetSec)}"
}

private fun defaultKineticConfig(): KineticConfigDto = KineticConfigDto(
    preset = 0u,
    layoutMode = -1,
    transitionMode = -1,
    cameraMode = 0u,
    cameraAmount = 1.0f,
    reactivity = 1.0f,
    fontStyle = 6u,
    outlineAccents = true,
    palette = 0u,
    fontScale = 1.0f,
    speed = 1.0f,
    glow = true,
    flashes = true,
    showNextLine = true,
    fpsMode = 0u,
)
