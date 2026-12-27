package io.github.adequateee.yamusicrusted.ui.player

import android.os.SystemClock
import androidx.compose.animation.Crossfade
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.spring
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.QueueMusic
import androidx.compose.material.icons.rounded.Cast
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material.icons.rounded.FavoriteBorder
import androidx.compose.material.icons.rounded.GraphicEq
import androidx.compose.material.icons.rounded.KeyboardArrowDown
import androidx.compose.material.icons.rounded.Lyrics
import androidx.compose.material.icons.rounded.NightlightRound
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Repeat
import androidx.compose.material.icons.rounded.RepeatOne
import androidx.compose.material.icons.rounded.Share
import androidx.compose.material.icons.rounded.Shuffle
import androidx.compose.material.icons.rounded.SkipNext
import androidx.compose.material.icons.rounded.SkipPrevious
import androidx.compose.material.icons.rounded.ThumbDown
import androidx.compose.material.icons.rounded.ThumbDownOffAlt
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.FilledIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.adequateee.yamusicrusted.core.PlayerRepository
import io.github.adequateee.yamusicrusted.core.SleepTimerManager
import io.github.adequateee.yamusicrusted.ui.components.CompactBadge
import io.github.adequateee.yamusicrusted.ui.components.CoverArt
import io.github.adequateee.yamusicrusted.ui.components.displayTitle
import io.github.adequateee.yamusicrusted.ui.components.formatSeconds
import io.github.adequateee.yamusicrusted.ui.components.rgbToColor
import io.github.adequateee.yamusicrusted.ui.components.shareUrlIntent
import io.github.adequateee.yamusicrusted.ui.theme.YaMusicColors
import java.util.Locale
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.yamusic.RepeatDto
import uniffi.yamusic.SourceDto
import uniffi.yamusic.kineticSnapClock
import uniffi.yamusic.playerShareUrl

@Composable
fun FullPlayerScreen(
    onDismiss: () -> Unit,
    onOpenTarget: (String) -> Unit,
    modifier: Modifier = Modifier,
) {
    val isRu = remember { Locale.getDefault().language == "ru" }
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val density = LocalDensity.current

    val snapshot by PlayerRepository.snapshot.collectAsStateWithLifecycle()
    val sleepTimerState by SleepTimerManager.state.collectAsStateWithLifecycle()

    val snap = snapshot
    val track = snap?.track
    if (snap == null || track == null) {
        LaunchedEffect(Unit) { onDismiss() }
        return
    }

    var showLyrics by remember { mutableStateOf(false) }
    var showQueueSheet by remember { mutableStateOf(false) }
    var showDevicesSheet by remember { mutableStateOf(false) }
    var showSleepSheet by remember { mutableStateOf(false) }
    var showAudioInfoSheet by remember { mutableStateOf(false) }

    val isPlaying = snap.playing
    val isLoading = snap.loading
    val accent = if (track.isVk) YaMusicColors.VkBlue else YaMusicColors.YandexYellow
    val onAccent = if (track.isVk) Color.White else Color(0xFF141414)
    val coverColor = rgbToColor(track.colorRgb) ?: YaMusicColors.BgPrimaryDark

    // Local 250ms ticker for smooth slider & lyrics position sync
    var dragging by remember { mutableStateOf(false) }
    var dragPosSec by remember { mutableFloatStateOf(0f) }
    var displayPosSec by remember(track.id) {
        mutableFloatStateOf(
            if (snap.positionSec.isFinite()) snap.positionSec.coerceAtLeast(0f) else 0f,
        )
    }

    val durationSec = maxOf(
        if (snap.durationSec.isFinite()) snap.durationSec.coerceAtLeast(0f) else 0f,
        (track.durationMs.toDouble() / 1000.0).toFloat().coerceAtLeast(0f),
    )

    LaunchedEffect(snap.positionSec, track.id, dragging) {
        if (!dragging && snap.positionSec.isFinite()) {
            displayPosSec = snap.positionSec.coerceAtLeast(0f)
        }
    }

    LaunchedEffect(isPlaying, isLoading, dragging, durationSec, track.id) {
        if (isPlaying && !isLoading && !dragging) {
            var lastTickMs = SystemClock.elapsedRealtime()
            while (isActive) {
                delay(250L)
                val now = SystemClock.elapsedRealtime()
                val deltaSec = (now - lastTickMs) / 1000f
                lastTickMs = now
                val next = displayPosSec + deltaSec
                displayPosSec = if (durationSec > 0f) next.coerceAtMost(durationSec) else next
            }
        }
    }

    val shownPosSec = (if (dragging) dragPosSec else displayPosSec).coerceAtLeast(0f)

    val sourceLabel = when (val src = snap.source) {
        is SourceDto.Wave -> if (isRu) "Моя волна" else "My Wave"
        is SourceDto.VkMix -> if (isRu) "VK Микс" else "VK Mix"
        is SourceDto.MixedWave -> if (isRu) "Микс волн" else "Mixed Wave"
        is SourceDto.Seed -> src.title.ifBlank { src.header.ifBlank { if (isRu) "Волна" else "Wave" } }
        is SourceDto.List -> src.title.ifBlank { if (isRu) "Плейлист" else "Playlist" }
    }

    val swipeOffsetX = remember { Animatable(0f) }
    val swipeThresholdPx = with(density) { 96.dp.toPx() }

    val timerActive = sleepTimerState !is SleepTimerManager.SleepTimerState.Off
    val bgBrush = remember(coverColor) {
        Brush.verticalGradient(
            colors = listOf(
                coverColor.copy(alpha = 0.62f),
                coverColor.copy(alpha = 0.24f),
                YaMusicColors.BgPrimaryDark,
                YaMusicColors.BgPrimaryDark,
            ),
        )
    }

    Box(
        modifier = modifier
            .fillMaxSize()
            .background(YaMusicColors.BgPrimaryDark)
            .background(bgBrush),
    ) {
        Column(
            modifier = Modifier
                .fillMaxSize()
                .statusBarsPadding()
                .navigationBarsPadding(),
        ) {
            // Top bar
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 8.dp, vertical = 6.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                IconButton(onClick = onDismiss) {
                    Icon(
                        imageVector = Icons.Rounded.KeyboardArrowDown,
                        contentDescription = if (isRu) "Свернуть" else "Collapse",
                        tint = Color.White,
                        modifier = Modifier.size(30.dp),
                    )
                }

                Column(
                    modifier = Modifier.weight(1f),
                    horizontalAlignment = Alignment.CenterHorizontally,
                ) {
                    Text(
                        text = if (isRu) "Сейчас играет" else "Now playing",
                        color = Color.White.copy(alpha = 0.56f),
                        fontSize = 11.sp,
                        fontWeight = FontWeight.Medium,
                    )
                    Text(
                        text = sourceLabel,
                        color = Color.White,
                        fontSize = 14.sp,
                        fontWeight = FontWeight.Bold,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        textAlign = TextAlign.Center,
                    )
                }

                IconButton(onClick = { showAudioInfoSheet = true }) {
                    Icon(
                        imageVector = Icons.Rounded.GraphicEq,
                        contentDescription = if (isRu) "Аудио-инфо" else "Audio info",
                        tint = Color.White.copy(alpha = 0.88f),
                        modifier = Modifier.size(22.dp),
                    )
                }
            }

            // Main center area: Cover art OR LyricsView
            Crossfade(
                targetState = showLyrics,
                modifier = Modifier
                    .fillMaxWidth()
                    .weight(1f),
                label = "playerCenterMode",
            ) { lyricsVisible ->
                if (lyricsVisible) {
                    LyricsView(
                        trackId = track.id,
                        posSec = shownPosSec,
                        playing = isPlaying && !isLoading,
                        coverAccent = coverColor,
                        modifier = Modifier.fillMaxSize(),
                    )
                } else {
                    Column(
                        modifier = Modifier
                            .fillMaxSize()
                            .padding(horizontal = 24.dp),
                        horizontalAlignment = Alignment.CenterHorizontally,
                        verticalArrangement = Arrangement.Center,
                    ) {
                        // Swipeable large cover artwork
                        Box(
                            modifier = Modifier
                                .widthIn(max = 340.dp)
                                .fillMaxWidth(0.92f)
                                .aspectRatio(1f)
                                .pointerInput(track.id) {
                                    detectHorizontalDragGestures(
                                        onDragEnd = {
                                            val dx = swipeOffsetX.value
                                            scope.launch {
                                                when {
                                                    dx <= -swipeThresholdPx -> {
                                                        PlayerRepository.next()
                                                        swipeOffsetX.snapTo(0f)
                                                    }
                                                    dx >= swipeThresholdPx -> {
                                                        PlayerRepository.prev()
                                                        swipeOffsetX.snapTo(0f)
                                                    }
                                                    else -> swipeOffsetX.animateTo(0f, spring())
                                                }
                                            }
                                        },
                                        onDragCancel = {
                                            scope.launch { swipeOffsetX.animateTo(0f, spring()) }
                                        },
                                        onHorizontalDrag = { change, dragAmount ->
                                            change.consume()
                                            scope.launch {
                                                swipeOffsetX.snapTo(
                                                    (swipeOffsetX.value + dragAmount).coerceIn(-420f, 420f),
                                                )
                                            }
                                        },
                                    )
                                }
                                .graphicsLayer {
                                    val dx = swipeOffsetX.value
                                    translationX = dx * 0.55f
                                    rotationZ = (dx / 420f) * 3.5f
                                    alpha = (1f - (kotlin.math.abs(dx) / 900f)).coerceIn(0.65f, 1f)
                                },
                            contentAlignment = Alignment.Center,
                        ) {
                            CoverArt(
                                coverUrl = track.coverUrl,
                                contentDescription = track.displayTitle(),
                                isVk = track.isVk,
                                accentColor = rgbToColor(track.colorRgb),
                                placeholderIconSize = 72.dp,
                                modifier = Modifier
                                    .fillMaxSize()
                                    .clip(RoundedCornerShape(24.dp)),
                            )
                        }

                        Spacer(modifier = Modifier.height(24.dp))

                        // Track title, artists & format badges
                        val canOpenAlbum = !track.isVk && track.albumId.isNotBlank()
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Column(
                                modifier = Modifier
                                    .weight(1f)
                                    .clip(RoundedCornerShape(10.dp))
                                    .clickable(enabled = canOpenAlbum) {
                                        onDismiss()
                                        onOpenTarget("album:${track.albumId}")
                                    }
                                    .padding(vertical = 2.dp),
                                verticalArrangement = Arrangement.spacedBy(3.dp),
                            ) {
                                Text(
                                    text = track.displayTitle(),
                                    color = Color.White,
                                    fontSize = 22.sp,
                                    fontWeight = FontWeight.ExtraBold,
                                    maxLines = 2,
                                    overflow = TextOverflow.Ellipsis,
                                )
                                Text(
                                    text = track.artists,
                                    color = Color.White.copy(alpha = 0.7f),
                                    fontSize = 15.sp,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                            }

                            IconButton(
                                onClick = {
                                    scope.launch {
                                        val url = withContext(Dispatchers.IO) {
                                            runCatching { playerShareUrl("track", track.id, "") }
                                                .getOrDefault("")
                                        }
                                        shareUrlIntent(
                                            context = context,
                                            url = url,
                                            title = "${track.artists} — ${track.displayTitle()}",
                                        )
                                    }
                                },
                            ) {
                                Icon(
                                    imageVector = Icons.Rounded.Share,
                                    contentDescription = if (isRu) "Поделиться" else "Share",
                                    tint = Color.White.copy(alpha = 0.8f),
                                    modifier = Modifier.size(22.dp),
                                )
                            }
                        }

                        Spacer(modifier = Modifier.height(10.dp))

                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.SpaceBetween,
                        ) {
                            Row(
                                horizontalArrangement = Arrangement.spacedBy(6.dp),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                CompactBadge(
                                    text = if (track.isVk) "VK" else "YM",
                                    backgroundColor = accent,
                                    contentColor = onAccent,
                                )
                                if (track.explicit) {
                                    CompactBadge(
                                        text = "E",
                                        backgroundColor = Color.White.copy(alpha = 0.16f),
                                        contentColor = Color.White.copy(alpha = 0.9f),
                                    )
                                }
                                if (snap.format.isNotBlank()) {
                                    CompactBadge(
                                        text = snap.format,
                                        backgroundColor = Color.White.copy(alpha = 0.16f),
                                        contentColor = Color.White.copy(alpha = 0.9f),
                                    )
                                }
                            }

                            Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                                IconButton(
                                    onClick = { PlayerRepository.toggleDislike() },
                                    modifier = Modifier.size(38.dp),
                                ) {
                                    Icon(
                                        imageVector = if (snap.disliked) Icons.Rounded.ThumbDown else Icons.Rounded.ThumbDownOffAlt,
                                        contentDescription = if (isRu) "Не нравится" else "Dislike",
                                        tint = if (snap.disliked) YaMusicColors.ErrorRed else Color.White.copy(alpha = 0.78f),
                                        modifier = Modifier.size(22.dp),
                                    )
                                }
                                IconButton(
                                    onClick = { PlayerRepository.toggleLike() },
                                    modifier = Modifier.size(38.dp),
                                ) {
                                    Icon(
                                        imageVector = if (snap.liked) Icons.Rounded.Favorite else Icons.Rounded.FavoriteBorder,
                                        contentDescription = if (isRu) "Нравится" else "Like",
                                        tint = if (snap.liked) YaMusicColors.YandexYellow else Color.White.copy(alpha = 0.85f),
                                        modifier = Modifier.size(24.dp),
                                    )
                                }
                            }
                        }
                    }
                }
            }

            // Progress slider
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 20.dp),
            ) {
                val sliderMax = maxOf(durationSec, 1f)
                Slider(
                    value = shownPosSec.coerceIn(0f, sliderMax),
                    onValueChange = {
                        dragging = true
                        dragPosSec = it
                    },
                    onValueChangeFinished = {
                        val target = dragPosSec
                        dragging = false
                        displayPosSec = target
                        PlayerRepository.seek(target)
                        runCatching { kineticSnapClock() }
                    },
                    valueRange = 0f..sliderMax,
                    enabled = durationSec > 0f,
                    colors = SliderDefaults.colors(
                        thumbColor = accent,
                        activeTrackColor = accent,
                        inactiveTrackColor = Color.White.copy(alpha = 0.2f),
                    ),
                )
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 4.dp),
                    horizontalArrangement = Arrangement.SpaceBetween,
                ) {
                    Text(
                        text = formatSeconds(shownPosSec),
                        color = Color.White.copy(alpha = 0.65f),
                        fontSize = 11.sp,
                        fontFamily = FontFamily.Monospace,
                    )
                    Text(
                        text = formatSeconds(durationSec),
                        color = Color.White.copy(alpha = 0.65f),
                        fontSize = 11.sp,
                        fontFamily = FontFamily.Monospace,
                    )
                }
            }

            // Transport controls
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 16.dp, vertical = 6.dp),
                horizontalArrangement = Arrangement.SpaceEvenly,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                IconButton(onClick = { PlayerRepository.setShuffle(!snap.shuffle) }) {
                    Icon(
                        imageVector = Icons.Rounded.Shuffle,
                        contentDescription = if (isRu) "Перемешать" else "Shuffle",
                        tint = if (snap.shuffle) YaMusicColors.YandexYellow else Color.White.copy(alpha = 0.7f),
                        modifier = Modifier.size(24.dp),
                    )
                }

                IconButton(
                    onClick = { PlayerRepository.prev() },
                    modifier = Modifier.size(50.dp),
                ) {
                    Icon(
                        imageVector = Icons.Rounded.SkipPrevious,
                        contentDescription = if (isRu) "Предыдущий" else "Previous",
                        tint = Color.White,
                        modifier = Modifier.size(36.dp),
                    )
                }

                FilledIconButton(
                    onClick = { PlayerRepository.playPause() },
                    modifier = Modifier.size(68.dp),
                    shape = CircleShape,
                    colors = IconButtonDefaults.filledIconButtonColors(
                        containerColor = YaMusicColors.YandexYellow,
                        contentColor = Color(0xFF141414),
                    ),
                ) {
                    if (isLoading) {
                        CircularProgressIndicator(
                            modifier = Modifier.size(26.dp),
                            strokeWidth = 3.dp,
                            color = Color(0xFF141414),
                        )
                    } else {
                        Icon(
                            imageVector = if (isPlaying) Icons.Rounded.Pause else Icons.Rounded.PlayArrow,
                            contentDescription = if (isPlaying) {
                                if (isRu) "Пауза" else "Pause"
                            } else {
                                if (isRu) "Воспроизвести" else "Play"
                            },
                            modifier = Modifier.size(36.dp),
                        )
                    }
                }

                IconButton(
                    onClick = { PlayerRepository.next() },
                    modifier = Modifier.size(50.dp),
                ) {
                    Icon(
                        imageVector = Icons.Rounded.SkipNext,
                        contentDescription = if (isRu) "Следующий" else "Next",
                        tint = Color.White,
                        modifier = Modifier.size(36.dp),
                    )
                }

                IconButton(
                    onClick = {
                        val nextRepeat = when (snap.repeat) {
                            RepeatDto.OFF -> RepeatDto.ALL
                            RepeatDto.ALL -> RepeatDto.ONE
                            RepeatDto.ONE -> RepeatDto.OFF
                        }
                        PlayerRepository.setRepeat(nextRepeat)
                    },
                ) {
                    Icon(
                        imageVector = if (snap.repeat == RepeatDto.ONE) Icons.Rounded.RepeatOne else Icons.Rounded.Repeat,
                        contentDescription = if (isRu) "Повтор" else "Repeat",
                        tint = if (snap.repeat != RepeatDto.OFF) YaMusicColors.YandexYellow else Color.White.copy(alpha = 0.7f),
                        modifier = Modifier.size(24.dp),
                    )
                }
            }

            // Bottom utility bar
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 12.dp, vertical = 10.dp),
                horizontalArrangement = Arrangement.SpaceEvenly,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                PlayerActionTab(
                    icon = Icons.Rounded.Lyrics,
                    label = if (isRu) "Текст" else "Lyrics",
                    active = showLyrics,
                    onClick = { showLyrics = !showLyrics },
                )
                PlayerActionTab(
                    icon = Icons.AutoMirrored.Rounded.QueueMusic,
                    label = if (isRu) "Очередь" else "Queue",
                    active = showQueueSheet,
                    onClick = { showQueueSheet = true },
                )
                PlayerActionTab(
                    icon = Icons.Rounded.Cast,
                    label = if (isRu) "Устройства" else "Devices",
                    active = showDevicesSheet,
                    onClick = { showDevicesSheet = true },
                )
                PlayerActionTab(
                    icon = Icons.Rounded.NightlightRound,
                    label = when (val t = sleepTimerState) {
                        is SleepTimerManager.SleepTimerState.Countdown -> formatSeconds(t.remainingSec.toFloat())
                        SleepTimerManager.SleepTimerState.AfterTrack -> if (isRu) "Трек" else "Track"
                        SleepTimerManager.SleepTimerState.Off -> if (isRu) "Таймер" else "Timer"
                    },
                    active = timerActive,
                    onClick = { showSleepSheet = true },
                )
                PlayerActionTab(
                    icon = Icons.Rounded.GraphicEq,
                    label = if (isRu) "Инфо" else "Info",
                    active = showAudioInfoSheet,
                    onClick = { showAudioInfoSheet = true },
                )
            }
        }
    }

    if (showQueueSheet) {
        QueueSheet(
            snapshot = snap,
            onDismiss = { showQueueSheet = false },
        )
    }
    if (showDevicesSheet) {
        DevicesSheet(onDismiss = { showDevicesSheet = false })
    }
    if (showSleepSheet) {
        SleepTimerSheet(onDismiss = { showSleepSheet = false })
    }
    if (showAudioInfoSheet) {
        AudioInfoSheet(
            snapshot = snap,
            onDismiss = { showAudioInfoSheet = false },
        )
    }
}

@Composable
private fun PlayerActionTab(
    icon: ImageVector,
    label: String,
    active: Boolean,
    onClick: () -> Unit,
) {
    val tint = if (active) YaMusicColors.YandexYellow else Color.White.copy(alpha = 0.72f)
    Column(
        modifier = Modifier
            .clip(RoundedCornerShape(12.dp))
            .clickable(onClick = onClick)
            .padding(horizontal = 10.dp, vertical = 6.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(3.dp),
    ) {
        Icon(
            imageVector = icon,
            contentDescription = label,
            tint = tint,
            modifier = Modifier.size(21.dp),
        )
        Text(
            text = label,
            color = tint,
            fontSize = 10.sp,
            fontWeight = if (active) FontWeight.Bold else FontWeight.Medium,
            maxLines = 1,
        )
    }
}
