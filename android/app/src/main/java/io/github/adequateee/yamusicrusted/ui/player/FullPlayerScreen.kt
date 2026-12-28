package io.github.adequateee.yamusicrusted.ui.player

import android.os.SystemClock
import android.widget.Toast
import androidx.compose.animation.Crossfade
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.spring
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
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
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.QueueMusic
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.Cast
import androidx.compose.material.icons.rounded.CastConnected
import androidx.compose.material.icons.rounded.CloseFullscreen
import androidx.compose.material.icons.rounded.DownloadForOffline
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material.icons.rounded.FavoriteBorder
import androidx.compose.material.icons.rounded.GraphicEq
import androidx.compose.material.icons.rounded.KeyboardArrowDown
import androidx.compose.material.icons.rounded.Lyrics
import androidx.compose.material.icons.rounded.NightlightRound
import androidx.compose.material.icons.rounded.OpenInFull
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
import androidx.compose.material.icons.rounded.Videocam
import androidx.compose.material.icons.rounded.VideocamOff
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.FilledIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.Surface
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
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import coil3.compose.AsyncImage
import io.github.adequateee.yamusicrusted.core.CatalogRepository
import io.github.adequateee.yamusicrusted.core.OfflineRepository
import io.github.adequateee.yamusicrusted.core.PlayerRepository
import io.github.adequateee.yamusicrusted.core.SettingsRepository
import io.github.adequateee.yamusicrusted.core.SleepTimerManager
import io.github.adequateee.yamusicrusted.ui.components.CompactBadge
import io.github.adequateee.yamusicrusted.ui.components.CoverArt
import io.github.adequateee.yamusicrusted.ui.components.TrackRow
import io.github.adequateee.yamusicrusted.ui.components.displayTitle
import io.github.adequateee.yamusicrusted.ui.components.formatSeconds
import io.github.adequateee.yamusicrusted.ui.components.rgbToColor
import io.github.adequateee.yamusicrusted.ui.components.shareUrlIntent
import io.github.adequateee.yamusicrusted.ui.theme.YaMusicColors
import java.text.NumberFormat
import java.util.Locale
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.yamusic.PlayerTrackExtrasDto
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

    val localSnap by PlayerRepository.snapshot.collectAsStateWithLifecycle()
    val remoteState by PlayerRepository.remoteState.collectAsStateWithLifecycle()
    val sleepTimerState by SleepTimerManager.state.collectAsStateWithLifecycle()
    val microClipsPref by SettingsRepository.microClipsEnabled.collectAsStateWithLifecycle()

    val controllingRemote = PlayerRepository.isControllingRemote(localSnap, remoteState)
    val track = if (controllingRemote) remoteState.track else localSnap?.track
    if (track == null) {
        LaunchedEffect(Unit) { onDismiss() }
        return
    }

    var showLyrics by remember { mutableStateOf(false) }
    var lyricsFullscreen by remember { mutableStateOf(false) }
    var showClipOverride by remember(track.id) { mutableStateOf(true) }
    var showQueueSheet by remember { mutableStateOf(false) }
    var showDevicesSheet by remember { mutableStateOf(false) }
    var showSleepSheet by remember { mutableStateOf(false) }
    var showAudioInfoSheet by remember { mutableStateOf(false) }
    var extras by remember(track.id) { mutableStateOf<PlayerTrackExtrasDto?>(null) }

    val isPlaying = if (controllingRemote) remoteState.playing else (localSnap?.playing == true)
    val isLoading = !controllingRemote && (localSnap?.loading == true)
    val liked = !controllingRemote && (localSnap?.liked == true)
    val disliked = !controllingRemote && (localSnap?.disliked == true)
    val repeatMode = if (controllingRemote) remoteState.repeat else (localSnap?.repeat ?: RepeatDto.OFF)
    val shuffled = if (controllingRemote) remoteState.shuffled else (localSnap?.shuffle == true)
    val formatLabel = if (controllingRemote) "" else localSnap?.format.orEmpty()

    val accent = if (track.isVk) YaMusicColors.VkBlue else YaMusicColors.YandexYellow
    val onAccent = if (track.isVk) Color.White else Color(0xFF141414)
    val coverColor = rgbToColor(track.colorRgb) ?: YaMusicColors.BgPrimaryDark

    val hasClip = !track.backgroundVideoUri.isNullOrBlank()
    val showClip = hasClip && microClipsPref && showClipOverride

    val rawPosSec = if (controllingRemote) {
        val elapsed = if (remoteState.playing && remoteState.updatedAtMs > 0uL) {
            ((System.currentTimeMillis() - remoteState.updatedAtMs.toLong()).coerceAtLeast(0L)) / 1000f
        } else {
            0f
        }
        remoteState.positionSec + elapsed
    } else {
        localSnap?.positionSec ?: 0f
    }
    val rawDurSec = if (controllingRemote) remoteState.durationSec else (localSnap?.durationSec ?: 0f)
    val durationSec = maxOf(
        if (rawDurSec.isFinite()) rawDurSec.coerceAtLeast(0f) else 0f,
        (track.durationMs.toDouble() / 1000.0).toFloat().coerceAtLeast(0f),
    )

    var dragging by remember { mutableStateOf(false) }
    var dragPosSec by remember { mutableFloatStateOf(0f) }
    var displayPosSec by remember(track.id) {
        mutableFloatStateOf(if (rawPosSec.isFinite()) rawPosSec.coerceAtLeast(0f) else 0f)
    }

    LaunchedEffect(rawPosSec, track.id, dragging) {
        if (!dragging && rawPosSec.isFinite()) {
            displayPosSec = rawPosSec.coerceAtLeast(0f)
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

    // Подгружаем карточки под плеером (артист, похожие треки, плейлисты) только для Яндекс-треков
    LaunchedEffect(track.id) {
        if (!track.isVk) {
            try {
                extras = CatalogRepository.getPlayerTrackExtras(track.id, null)
            } catch (e: CancellationException) {
                throw e
            } catch (_: Throwable) {
                extras = null
            }
        } else {
            extras = null
        }
    }

    val shownPosSec = (if (dragging) dragPosSec else displayPosSec).coerceAtLeast(0f)

    val sourceLabel = when (val src = localSnap?.source) {
        is SourceDto.Wave -> if (isRu) "Моя волна" else "My Wave"
        is SourceDto.VkMix -> if (isRu) "VK Микс" else "VK Mix"
        is SourceDto.MixedWave -> if (isRu) "Микс волн" else "Mixed Wave"
        is SourceDto.Seed -> src.title.ifBlank { src.header.ifBlank { if (isRu) "Волна" else "Wave" } }
        is SourceDto.List -> src.title.ifBlank { if (isRu) "Плейлист" else "Playlist" }
        null -> if (isRu) "Моя волна" else "My Wave"
    }

    val swipeOffsetX = remember { Animatable(0f) }
    val swipeThresholdPx = with(density) { 96.dp.toPx() }
    val timerActive = sleepTimerState !is SleepTimerManager.SleepTimerState.Off
    val bgBrush = remember(coverColor) {
        Brush.verticalGradient(
            colors = listOf(
                coverColor.copy(alpha = 0.62f),
                coverColor.copy(alpha = 0.22f),
                YaMusicColors.BgPrimaryDark,
                YaMusicColors.BgPrimaryDark,
            ),
        )
    }

    val scrollState = rememberScrollState()

    BoxWithConstraints(
        modifier = modifier
            .fillMaxSize()
            .background(YaMusicColors.BgPrimaryDark),
    ) {
        val viewportHeight = maxHeight

        Column(
            modifier = Modifier
                .fillMaxSize()
                .verticalScroll(scrollState),
        ) {
            // ===== Viewport 1: Гибридный главный экран плеера =====
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(viewportHeight)
                    .background(bgBrush),
            ) {
                if (showClip) {
                    MicroClipBackground(
                        videoUri = track.backgroundVideoUri.orEmpty(),
                        isPlaying = isPlaying && !isLoading,
                        modifier = Modifier.fillMaxSize(),
                    )
                }

                Column(
                    modifier = Modifier
                        .fillMaxSize()
                        .statusBarsPadding()
                        .navigationBarsPadding(),
                ) {
                    // Верхняя панель
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 8.dp, vertical = 4.dp),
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
                            modifier = Modifier
                                .weight(1f)
                                .clickable(enabled = controllingRemote) { showDevicesSheet = true },
                            horizontalAlignment = Alignment.CenterHorizontally,
                        ) {
                            Text(
                                text = sourceLabel,
                                color = if (controllingRemote) Color.White.copy(alpha = 0.85f) else Color.White.copy(alpha = 0.65f),
                                fontSize = 12.sp,
                                fontWeight = FontWeight.SemiBold,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                            if (controllingRemote) {
                                Text(
                                    text = if (isRu) {
                                        "играет на ${remoteState.deviceTitle}"
                                    } else {
                                        "playing on ${remoteState.deviceTitle}"
                                    },
                                    color = YaMusicColors.YandexYellow,
                                    fontSize = 11.sp,
                                    fontWeight = FontWeight.Bold,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                            }
                        }

                        if (hasClip && microClipsPref) {
                            IconButton(onClick = { showClipOverride = !showClipOverride }) {
                                Icon(
                                    imageVector = if (showClip) Icons.Rounded.Videocam else Icons.Rounded.VideocamOff,
                                    contentDescription = if (isRu) "Клип / обложка" else "Clip or cover",
                                    tint = if (showClip) YaMusicColors.YandexYellow else Color.White.copy(alpha = 0.72f),
                                    modifier = Modifier.size(21.dp),
                                )
                            }
                        }

                        IconButton(onClick = { showDevicesSheet = true }) {
                            Icon(
                                imageVector = if (controllingRemote) Icons.Rounded.CastConnected else Icons.Rounded.Cast,
                                contentDescription = if (isRu) "Устройства" else "Devices",
                                tint = if (controllingRemote) YaMusicColors.YandexYellow else Color.White.copy(alpha = 0.88f),
                                modifier = Modifier.size(22.dp),
                            )
                        }

                        if (localSnap != null) {
                            IconButton(onClick = { showQueueSheet = true }) {
                                Icon(
                                    imageVector = Icons.AutoMirrored.Rounded.QueueMusic,
                                    contentDescription = if (isRu) "Очередь" else "Queue",
                                    tint = Color.White.copy(alpha = 0.88f),
                                    modifier = Modifier.size(23.dp),
                                )
                            }
                        }
                    }

                    // Центральная сцена: клип / обложка / встроенный текст поверх них
                    Crossfade(
                        targetState = showLyrics,
                        modifier = Modifier
                            .fillMaxWidth()
                            .weight(1f),
                        label = "playerCenterMode",
                    ) { lyricsVisible ->
                        if (lyricsVisible) {
                            Box(
                                modifier = Modifier
                                    .fillMaxSize()
                                    .padding(horizontal = 12.dp, vertical = 6.dp)
                                    .clip(RoundedCornerShape(22.dp))
                                    .background(Color.Black.copy(alpha = if (showClip) 0.56f else 0.34f)),
                            ) {
                                LyricsView(
                                    trackId = track.id,
                                    posSec = shownPosSec,
                                    playing = isPlaying && !isLoading,
                                    coverAccent = coverColor,
                                    modifier = Modifier.fillMaxSize(),
                                )
                                IconButton(
                                    onClick = { lyricsFullscreen = true },
                                    modifier = Modifier
                                        .align(Alignment.TopEnd)
                                        .padding(6.dp)
                                        .size(34.dp)
                                        .clip(CircleShape)
                                        .background(Color.Black.copy(alpha = 0.45f)),
                                ) {
                                    Icon(
                                        imageVector = Icons.Rounded.OpenInFull,
                                        contentDescription = if (isRu) "На весь экран" else "Expand lyrics",
                                        tint = Color.White,
                                        modifier = Modifier.size(18.dp),
                                    )
                                }
                            }
                        } else {
                            Box(
                                modifier = Modifier
                                    .fillMaxSize()
                                    .pointerInput(track.id) {
                                        detectHorizontalDragGestures(
                                            onDragEnd = {
                                                val dx = swipeOffsetX.value
                                                scope.launch {
                                                    when {
                                                        dx <= -swipeThresholdPx -> {
                                                            PlayerRepository.nextSmart()
                                                            swipeOffsetX.snapTo(0f)
                                                        }
                                                        dx >= swipeThresholdPx -> {
                                                            PlayerRepository.prevSmart()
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
                                    .padding(horizontal = 24.dp),
                                contentAlignment = Alignment.Center,
                            ) {
                                if (!showClip) {
                                    CoverArt(
                                        coverUrl = track.coverUrl,
                                        contentDescription = track.displayTitle(),
                                        isVk = track.isVk,
                                        accentColor = rgbToColor(track.colorRgb),
                                        placeholderIconSize = 72.dp,
                                        modifier = Modifier
                                            .widthIn(max = 336.dp)
                                            .fillMaxWidth(0.92f)
                                            .aspectRatio(1f)
                                            .graphicsLayer {
                                                val dx = swipeOffsetX.value
                                                translationX = dx * 0.55f
                                                rotationZ = (dx / 420f) * 3.5f
                                                alpha = (1f - (kotlin.math.abs(dx) / 900f)).coerceIn(0.65f, 1f)
                                            }
                                            .clip(RoundedCornerShape(22.dp)),
                                    )
                                }
                            }
                        }
                    }

                    // Название, артист и кнопка Share
                    val canOpenAlbum = !track.isVk && track.albumId.isNotBlank()
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 22.dp),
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
                            verticalArrangement = Arrangement.spacedBy(2.dp),
                        ) {
                            Text(
                                text = track.displayTitle(),
                                color = Color.White,
                                fontSize = 21.sp,
                                fontWeight = FontWeight.ExtraBold,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                            Text(
                                text = track.artists,
                                color = Color.White.copy(alpha = 0.72f),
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
                                tint = Color.White.copy(alpha = 0.86f),
                                modifier = Modifier.size(21.dp),
                            )
                        }
                    }

                    // Бейджи источника/качества
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 22.dp, vertical = 6.dp),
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
                        if (formatLabel.isNotBlank()) {
                            CompactBadge(
                                text = formatLabel,
                                backgroundColor = Color.White.copy(alpha = 0.16f),
                                contentColor = Color.White.copy(alpha = 0.9f),
                            )
                        }
                        if (controllingRemote) {
                            CompactBadge(
                                text = "YNISON",
                                backgroundColor = YaMusicColors.YandexYellow.copy(alpha = 0.22f),
                                contentColor = YaMusicColors.YandexYellow,
                            )
                        }
                    }

                    // Тонкий аккуратный слайдер перемотки (как в оригинале)
                    SlimSeekBar(
                        valueSec = shownPosSec,
                        durationSec = durationSec,
                        accentColor = Color.White,
                        onSeekStart = {
                            dragging = true
                            dragPosSec = it
                        },
                        onSeekChange = { dragPosSec = it },
                        onSeekFinish = { target ->
                            dragging = false
                            displayPosSec = target
                            PlayerRepository.seekSmart(target)
                            if (!controllingRemote) {
                                runCatching { kineticSnapClock() }
                            }
                        },
                        modifier = Modifier.padding(horizontal = 22.dp, vertical = 4.dp),
                    )

                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 22.dp),
                        horizontalArrangement = Arrangement.SpaceBetween,
                    ) {
                        Text(
                            text = formatSeconds(shownPosSec),
                            color = Color.White.copy(alpha = 0.62f),
                            fontSize = 11.sp,
                            fontFamily = FontFamily.Monospace,
                        )
                        Text(
                            text = formatSeconds(durationSec),
                            color = Color.White.copy(alpha = 0.62f),
                            fontSize = 11.sp,
                            fontFamily = FontFamily.Monospace,
                        )
                    }

                    // Главный ряд транспорта: Dislike | Prev | Play/Pause | Next | Like
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 16.dp, vertical = 10.dp),
                        horizontalArrangement = Arrangement.SpaceEvenly,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        IconButton(
                            onClick = { if (!controllingRemote) PlayerRepository.toggleDislike() },
                            enabled = !controllingRemote,
                        ) {
                            Icon(
                                imageVector = if (disliked) Icons.Rounded.ThumbDown else Icons.Rounded.ThumbDownOffAlt,
                                contentDescription = if (isRu) "Не нравится" else "Dislike",
                                tint = when {
                                    controllingRemote -> Color.White.copy(alpha = 0.25f)
                                    disliked -> YaMusicColors.ErrorRed
                                    else -> Color.White.copy(alpha = 0.8f)
                                },
                                modifier = Modifier.size(23.dp),
                            )
                        }

                        IconButton(
                            onClick = { PlayerRepository.prevSmart() },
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
                            onClick = { PlayerRepository.playPauseSmart() },
                            modifier = Modifier.size(66.dp),
                            shape = CircleShape,
                            colors = IconButtonDefaults.filledIconButtonColors(
                                containerColor = accent,
                                contentColor = onAccent,
                            ),
                        ) {
                            if (isLoading) {
                                CircularProgressIndicator(
                                    modifier = Modifier.size(26.dp),
                                    strokeWidth = 3.dp,
                                    color = onAccent,
                                )
                            } else {
                                Icon(
                                    imageVector = if (isPlaying) Icons.Rounded.Pause else Icons.Rounded.PlayArrow,
                                    contentDescription = if (isRu) "Воспроизведение" else "Play or pause",
                                    modifier = Modifier.size(36.dp),
                                )
                            }
                        }

                        IconButton(
                            onClick = { PlayerRepository.nextSmart() },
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
                            onClick = { if (!controllingRemote) PlayerRepository.toggleLike() },
                            enabled = !controllingRemote,
                        ) {
                            Icon(
                                imageVector = if (liked) Icons.Rounded.Favorite else Icons.Rounded.FavoriteBorder,
                                contentDescription = if (isRu) "Нравится" else "Like",
                                tint = when {
                                    controllingRemote -> Color.White.copy(alpha = 0.25f)
                                    liked -> YaMusicColors.HeartRed
                                    else -> Color.White.copy(alpha = 0.85f)
                                },
                                modifier = Modifier.size(24.dp),
                            )
                        }
                    }

                    // 3 пилюли под транспортом (как в оригинале): Repeat | Lyrics T≡ | Shuffle
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 24.dp)
                            .padding(bottom = 14.dp),
                        horizontalArrangement = Arrangement.spacedBy(12.dp, Alignment.CenterHorizontally),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        PlayerPillToggle(
                            icon = if (repeatMode == RepeatDto.ONE) Icons.Rounded.RepeatOne else Icons.Rounded.Repeat,
                            active = repeatMode != RepeatDto.OFF,
                            contentDescription = if (isRu) "Повтор" else "Repeat",
                            onClick = {
                                val next = when (repeatMode) {
                                    RepeatDto.OFF -> RepeatDto.ALL
                                    RepeatDto.ALL -> RepeatDto.ONE
                                    RepeatDto.ONE -> RepeatDto.OFF
                                }
                                PlayerRepository.setRepeatSmart(next)
                            },
                            modifier = Modifier.weight(1f),
                        )
                        PlayerPillToggle(
                            icon = Icons.Rounded.Lyrics,
                            active = showLyrics,
                            contentDescription = if (isRu) "Текст" else "Lyrics",
                            onClick = { showLyrics = !showLyrics },
                            modifier = Modifier.weight(1f),
                        )
                        PlayerPillToggle(
                            icon = Icons.Rounded.Shuffle,
                            active = shuffled,
                            contentDescription = if (isRu) "Перемешать" else "Shuffle",
                            onClick = { PlayerRepository.setShuffleSmart(!shuffled) },
                            modifier = Modifier.weight(1f),
                        )
                    }
                }
            }

            // ===== Прокрутка вниз под плеер (как в оригинале) =====
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .background(Color.Black)
                    .navigationBarsPadding()
                    .padding(horizontal = 16.dp, vertical = 18.dp),
                verticalArrangement = Arrangement.spacedBy(20.dp),
            ) {
                // Моя волна по треку
                if (!track.isVk) {
                    Box(
                        modifier = Modifier
                            .fillMaxWidth()
                            .height(60.dp)
                            .clip(RoundedCornerShape(16.dp))
                            .background(
                                Brush.horizontalGradient(
                                    listOf(
                                        coverColor.copy(alpha = 0.45f),
                                        Color(0xFF1F1F24),
                                        coverColor.copy(alpha = 0.35f),
                                    ),
                                ),
                            )
                            .clickable {
                                CatalogRepository.startSeed(
                                    station = "track:${track.id}",
                                    header = if (isRu) "Моя волна по треку" else "Wave by track",
                                    title = track.displayTitle(),
                                )
                                onDismiss()
                            },
                        contentAlignment = Alignment.Center,
                    ) {
                        Column(horizontalAlignment = Alignment.CenterHorizontally) {
                            Text(
                                text = if (isRu) "Моя волна по треку" else "Wave by track",
                                color = Color.White.copy(alpha = 0.78f),
                                fontSize = 11.sp,
                                fontWeight = FontWeight.Medium,
                            )
                            Row(
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(4.dp),
                            ) {
                                Icon(
                                    imageVector = Icons.Rounded.PlayArrow,
                                    contentDescription = null,
                                    tint = Color.White,
                                    modifier = Modifier.size(16.dp),
                                )
                                Text(
                                    text = track.displayTitle(),
                                    color = Color.White,
                                    fontSize = 15.sp,
                                    fontWeight = FontWeight.ExtraBold,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                            }
                        }
                    }
                }

                // Карточка артиста
                val artistId = extras?.artistId
                if (!artistId.isNullOrBlank() && !extras?.artistName.isNullOrBlank()) {
                    val listenersText = extras?.artistListeners?.let { count ->
                        val formatted = NumberFormat.getIntegerInstance(Locale.getDefault()).format(count.toLong())
                        if (isRu) "$formatted за месяц" else "$formatted monthly"
                    }
                    Box(
                        modifier = Modifier
                            .fillMaxWidth()
                            .height(210.dp)
                            .clip(RoundedCornerShape(22.dp))
                            .background(Color(0xFF18181C))
                            .clickable {
                                onDismiss()
                                onOpenTarget("artist:$artistId")
                            },
                    ) {
                        val coverUrl = extras?.artistCoverUrl
                        if (!coverUrl.isNullOrBlank()) {
                            AsyncImage(
                                model = coverUrl,
                                contentDescription = extras?.artistName,
                                contentScale = ContentScale.Crop,
                                modifier = Modifier.fillMaxSize(),
                            )
                        }
                        Box(
                            modifier = Modifier
                                .fillMaxSize()
                                .background(
                                    Brush.verticalGradient(
                                        0f to Color.Transparent,
                                        0.55f to Color.Black.copy(alpha = 0.4f),
                                        1f to Color.Black.copy(alpha = 0.88f),
                                    ),
                                ),
                        )
                        Column(
                            modifier = Modifier
                                .align(Alignment.BottomStart)
                                .padding(18.dp),
                        ) {
                            Text(
                                text = extras?.artistName.orEmpty(),
                                color = Color.White,
                                fontSize = 24.sp,
                                fontWeight = FontWeight.Black,
                            )
                            if (listenersText != null) {
                                Text(
                                    text = listenersText,
                                    color = Color.White.copy(alpha = 0.78f),
                                    fontSize = 13.sp,
                                )
                            }
                        }
                    }
                }

                // Похожие треки
                val similar = extras?.similarTracks.orEmpty()
                if (similar.isNotEmpty()) {
                    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Text(
                            text = if (isRu) "Похожие треки" else "Similar tracks",
                            color = Color.White,
                            fontSize = 19.sp,
                            fontWeight = FontWeight.Bold,
                        )
                        val simIds = remember(similar) { similar.map { it.id } }
                        similar.take(5).forEachIndexed { idx, simTrack ->
                            TrackRow(
                                track = simTrack,
                                isCurrent = simTrack.id == track.id,
                                isPlaying = isPlaying,
                                onClick = {
                                    CatalogRepository.playList(
                                        kind = "tracks",
                                        id = "similar_${track.id}",
                                        title = if (isRu) "Похожие треки" else "Similar tracks",
                                        trackIds = simIds,
                                        startIndex = idx,
                                    )
                                },
                                onMenuClick = {},
                            )
                        }
                    }
                }

                // Добавить в плейлист
                val userPlaylists = extras?.userPlaylists.orEmpty()
                if (!track.isVk && userPlaylists.isNotEmpty()) {
                    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Text(
                            text = if (isRu) "Добавить в плейлист" else "Add to playlist",
                            color = Color.White,
                            fontSize = 19.sp,
                            fontWeight = FontWeight.Bold,
                        )
                        userPlaylists.take(6).forEach { pl ->
                            val parts = pl.target.removePrefix("playlist:").split(":", limit = 2)
                            val uid = parts.getOrNull(0).orEmpty()
                            val kind = parts.getOrNull(1).orEmpty()
                            Row(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .clip(RoundedCornerShape(12.dp))
                                    .clickable(enabled = uid.isNotEmpty() && kind.isNotEmpty()) {
                                        scope.launch {
                                            runCatching {
                                                CatalogRepository.addTrackToPlaylist(uid, kind, track.id)
                                            }.onSuccess {
                                                Toast.makeText(
                                                    context,
                                                    if (isRu) "Добавлено в «${pl.title}»" else "Added to ${pl.title}",
                                                    Toast.LENGTH_SHORT,
                                                ).show()
                                            }.onFailure { err ->
                                                Toast.makeText(
                                                    context,
                                                    err.message ?: if (isRu) "Ошибка" else "Error",
                                                    Toast.LENGTH_SHORT,
                                                ).show()
                                            }
                                        }
                                    }
                                    .padding(vertical = 6.dp),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(12.dp),
                            ) {
                                CoverArt(
                                    coverUrl = pl.coverUrl,
                                    contentDescription = pl.title,
                                    modifier = Modifier
                                        .size(46.dp)
                                        .clip(RoundedCornerShape(10.dp)),
                                )
                                Column(modifier = Modifier.weight(1f)) {
                                    Text(
                                        text = pl.title,
                                        color = Color.White,
                                        fontSize = 14.sp,
                                        fontWeight = FontWeight.SemiBold,
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                    if (pl.subtitle.isNotBlank()) {
                                        Text(
                                            text = pl.subtitle,
                                            color = Color.White.copy(alpha = 0.56f),
                                            fontSize = 12.sp,
                                            maxLines = 1,
                                        )
                                    }
                                }
                                Icon(
                                    imageVector = Icons.Rounded.Add,
                                    contentDescription = if (isRu) "Добавить" else "Add",
                                    tint = Color.White.copy(alpha = 0.72f),
                                )
                            }
                        }
                    }
                }

                // Нижний ряд утилит (Таймер, Офлайн, Аудио-инфо)
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    BottomUtilityPill(
                        icon = Icons.Rounded.NightlightRound,
                        label = when (val t = sleepTimerState) {
                            is SleepTimerManager.SleepTimerState.Countdown -> formatSeconds(t.remainingSec.toFloat())
                            SleepTimerManager.SleepTimerState.AfterTrack -> if (isRu) "Трек" else "Track"
                            SleepTimerManager.SleepTimerState.Off -> if (isRu) "Таймер" else "Timer"
                        },
                        active = timerActive,
                        onClick = { showSleepSheet = true },
                        modifier = Modifier.weight(1f),
                    )
                    if (!controllingRemote) {
                        BottomUtilityPill(
                            icon = Icons.Rounded.DownloadForOffline,
                            label = if (isRu) "Скачать" else "Download",
                            active = false,
                            onClick = {
                                OfflineRepository.enqueueDownloadTrack(
                                    context = context,
                                    trackId = track.id,
                                    title = track.displayTitle(),
                                )
                                Toast.makeText(
                                    context,
                                    if (isRu) "Скачивание добавлено в очередь" else "Download queued",
                                    Toast.LENGTH_SHORT,
                                ).show()
                            },
                            modifier = Modifier.weight(1f),
                        )
                    }
                    if (localSnap != null && !controllingRemote) {
                        BottomUtilityPill(
                            icon = Icons.Rounded.GraphicEq,
                            label = if (isRu) "Инфо" else "Info",
                            active = showAudioInfoSheet,
                            onClick = { showAudioInfoSheet = true },
                            modifier = Modifier.weight(1f),
                        )
                    }
                }
            }
        }

        // Полноэкранный текст / Кинетический режим по кнопке ⤢
        if (lyricsFullscreen) {
            Box(
                modifier = Modifier
                    .fillMaxSize()
                    .background(Color.Black)
                    .statusBarsPadding()
                    .navigationBarsPadding(),
            ) {
                LyricsView(
                    trackId = track.id,
                    posSec = shownPosSec,
                    playing = isPlaying && !isLoading,
                    coverAccent = coverColor,
                    modifier = Modifier.fillMaxSize(),
                )
                IconButton(
                    onClick = { lyricsFullscreen = false },
                    modifier = Modifier
                        .align(Alignment.TopEnd)
                        .padding(12.dp)
                        .size(38.dp)
                        .clip(CircleShape)
                        .background(Color.White.copy(alpha = 0.14f)),
                ) {
                    Icon(
                        imageVector = Icons.Rounded.CloseFullscreen,
                        contentDescription = if (isRu) "Свернуть текст" else "Collapse lyrics",
                        tint = Color.White,
                        modifier = Modifier.size(20.dp),
                    )
                }
            }
        }
    }

    if (showQueueSheet && localSnap != null) {
        QueueSheet(
            snapshot = localSnap!!,
            onDismiss = { showQueueSheet = false },
        )
    }
    if (showDevicesSheet) {
        DevicesSheet(onDismiss = { showDevicesSheet = false })
    }
    if (showSleepSheet) {
        SleepTimerSheet(onDismiss = { showSleepSheet = false })
    }
    if (showAudioInfoSheet && localSnap != null) {
        AudioInfoSheet(
            snapshot = localSnap!!,
            onDismiss = { showAudioInfoSheet = false },
        )
    }
}

@Composable
private fun SlimSeekBar(
    valueSec: Float,
    durationSec: Float,
    accentColor: Color,
    onSeekStart: (Float) -> Unit,
    onSeekChange: (Float) -> Unit,
    onSeekFinish: (Float) -> Unit,
    modifier: Modifier = Modifier,
) {
    val safeDur = durationSec.coerceAtLeast(1f)
    val frac = (valueSec / safeDur).coerceIn(0f, 1f)
    var barWidthPx by remember { mutableFloatStateOf(1f) }
    var lastDragSec by remember { mutableFloatStateOf(valueSec) }

    Box(
        modifier = modifier
            .fillMaxWidth()
            .height(26.dp)
            .onSizeChanged { barWidthPx = it.width.toFloat().coerceAtLeast(1f) }
            .pointerInput(safeDur) {
                detectTapGestures { offset ->
                    val target = ((offset.x / barWidthPx).coerceIn(0f, 1f)) * safeDur
                    onSeekStart(target)
                    onSeekFinish(target)
                }
            }
            .pointerInput(safeDur) {
                detectHorizontalDragGestures(
                    onDragStart = { offset ->
                        val target = ((offset.x / barWidthPx).coerceIn(0f, 1f)) * safeDur
                        lastDragSec = target
                        onSeekStart(target)
                    },
                    onHorizontalDrag = { change, _ ->
                        change.consume()
                        val target = ((change.position.x / barWidthPx).coerceIn(0f, 1f)) * safeDur
                        lastDragSec = target
                        onSeekChange(target)
                    },
                    onDragEnd = { onSeekFinish(lastDragSec) },
                    onDragCancel = { onSeekFinish(lastDragSec) },
                )
            },
        contentAlignment = Alignment.CenterStart,
    ) {
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(3.dp)
                .clip(RoundedCornerShape(999.dp))
                .background(Color.White.copy(alpha = 0.24f)),
        ) {
            Box(
                modifier = Modifier
                    .fillMaxWidth(frac)
                    .height(3.dp)
                    .background(accentColor),
            )
        }
        Box(
            modifier = Modifier
                .fillMaxWidth(frac)
                .height(12.dp),
            contentAlignment = Alignment.CenterEnd,
        ) {
            Box(
                modifier = Modifier
                    .size(12.dp)
                    .clip(CircleShape)
                    .background(accentColor),
            )
        }
    }
}

@Composable
private fun PlayerPillToggle(
    icon: ImageVector,
    active: Boolean,
    contentDescription: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    Surface(
        modifier = modifier
            .height(42.dp)
            .clip(RoundedCornerShape(999.dp))
            .clickable(onClick = onClick),
        shape = RoundedCornerShape(999.dp),
        color = if (active) Color.White.copy(alpha = 0.14f) else Color.White.copy(alpha = 0.08f),
        border = if (active) BorderStroke(1.5.dp, Color.White.copy(alpha = 0.85f)) else null,
    ) {
        Box(contentAlignment = Alignment.Center) {
            Icon(
                imageVector = icon,
                contentDescription = contentDescription,
                tint = if (active) Color.White else Color.White.copy(alpha = 0.72f),
                modifier = Modifier.size(21.dp),
            )
        }
    }
}

@Composable
private fun BottomUtilityPill(
    icon: ImageVector,
    label: String,
    active: Boolean,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    Surface(
        modifier = modifier
            .height(46.dp)
            .clip(RoundedCornerShape(14.dp))
            .clickable(onClick = onClick),
        shape = RoundedCornerShape(14.dp),
        color = if (active) YaMusicColors.YandexYellow.copy(alpha = 0.18f) else Color(0xFF1A1A1E),
    ) {
        Row(
            modifier = Modifier.padding(horizontal = 10.dp),
            horizontalArrangement = Arrangement.Center,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(
                imageVector = icon,
                contentDescription = label,
                tint = if (active) YaMusicColors.YandexYellow else Color.White.copy(alpha = 0.85f),
                modifier = Modifier.size(18.dp),
            )
            Spacer(modifier = Modifier.width(6.dp))
            Text(
                text = label,
                color = if (active) YaMusicColors.YandexYellow else Color.White.copy(alpha = 0.85f),
                fontSize = 12.sp,
                fontWeight = FontWeight.SemiBold,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}
