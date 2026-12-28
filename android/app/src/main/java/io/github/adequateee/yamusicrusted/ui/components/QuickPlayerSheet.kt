package io.github.adequateee.yamusicrusted.ui.components

import android.os.SystemClock
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Album
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material.icons.rounded.FavoriteBorder
import androidx.compose.material.icons.rounded.KeyboardArrowDown
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Repeat
import androidx.compose.material.icons.rounded.RepeatOne
import androidx.compose.material.icons.rounded.Shuffle
import androidx.compose.material.icons.rounded.SkipNext
import androidx.compose.material.icons.rounded.SkipPrevious
import androidx.compose.material.icons.rounded.ThumbDown
import androidx.compose.material.icons.rounded.ThumbDownOffAlt
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledIconButton
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconButtonDefaults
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
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.adequateee.yamusicrusted.R
import io.github.adequateee.yamusicrusted.core.PlayerRepository
import io.github.adequateee.yamusicrusted.ui.theme.AppIcons
import io.github.adequateee.yamusicrusted.ui.theme.YaMusicColors
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import uniffi.yamusic.PlayerSnapshot
import uniffi.yamusic.RepeatDto
import uniffi.yamusic.SourceDto
import uniffi.yamusic.TrackDto

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun QuickPlayerSheet(
    snapshot: PlayerSnapshot,
    onDismiss: () -> Unit,
    onOpenTarget: (String) -> Unit,
) {
    val track = snapshot.track ?: run {
        LaunchedEffect(Unit) { onDismiss() }
        return
    }
    val colors = MaterialTheme.colorScheme
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    val isPlaying = snapshot.playing
    val isLoading = snapshot.loading
    val accent = if (track.isVk) YaMusicColors.VkBlue else YaMusicColors.YandexYellow
    val onAccent = if (track.isVk) Color.White else Color(0xFF141414)
    val coverTint = rgbToColor(track.colorRgb) ?: accent

    var dragging by remember { mutableStateOf(false) }
    var dragPosSec by remember { mutableFloatStateOf(0f) }
    var displayPosSec by remember(track.id) {
        mutableFloatStateOf(
            if (snapshot.positionSec.isFinite()) snapshot.positionSec.coerceAtLeast(0f) else 0f,
        )
    }

    val durationSec = maxOf(
        if (snapshot.durationSec.isFinite()) snapshot.durationSec.coerceAtLeast(0f) else 0f,
        (track.durationMs.toDouble() / 1000.0).toFloat().coerceAtLeast(0f),
    )

    LaunchedEffect(snapshot.positionSec, track.id, dragging) {
        if (!dragging && snapshot.positionSec.isFinite()) {
            displayPosSec = snapshot.positionSec.coerceAtLeast(0f)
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
    val sourceLabel = when (val src = snapshot.source) {
        is SourceDto.Wave -> stringResource(R.string.player_source_wave)
        is SourceDto.VkMix -> stringResource(R.string.player_source_vk_mix)
        is SourceDto.MixedWave -> stringResource(R.string.player_source_mixed_wave)
        is SourceDto.Seed -> src.title.ifBlank { src.header.ifBlank { stringResource(R.string.quick_player_title) } }
        is SourceDto.List -> src.title.ifBlank { stringResource(R.string.quick_player_title) }
    }

    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = sheetState,
        containerColor = colors.background,
        contentColor = colors.onBackground,
        dragHandle = null,
    ) {
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .background(
                    Brush.verticalGradient(
                        listOf(
                            coverTint.copy(alpha = 0.28f),
                            colors.background,
                            colors.background,
                        ),
                    ),
                ),
        ) {
            LazyColumn(
                modifier = Modifier
                    .fillMaxWidth()
                    .navigationBarsPadding(),
                contentPadding = PaddingValues(horizontal = 20.dp, vertical = 12.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                item(key = "header") {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        IconButton(onClick = onDismiss) {
                            Icon(
                                imageVector = Icons.Rounded.KeyboardArrowDown,
                                contentDescription = stringResource(R.string.common_close),
                                tint = colors.onBackground,
                                modifier = Modifier.size(28.dp),
                            )
                        }
                        Text(
                            text = sourceLabel,
                            color = colors.onBackground,
                            fontSize = 14.sp,
                            fontWeight = FontWeight.SemiBold,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                            textAlign = TextAlign.Center,
                            modifier = Modifier.weight(1f),
                        )
                        if (!track.isVk && track.albumId.isNotBlank()) {
                            IconButton(
                                onClick = {
                                    onDismiss()
                                    onOpenTarget("album:${track.albumId}")
                                },
                            ) {
                                Icon(
                                    imageVector = Icons.Rounded.Album,
                                    contentDescription = stringResource(R.string.quick_player_open_album),
                                    tint = colors.onSurfaceVariant,
                                )
                            }
                        } else {
                            Spacer(modifier = Modifier.size(48.dp))
                        }
                    }
                }

                item(key = "artwork") {
                    Box(
                        modifier = Modifier.fillMaxWidth(),
                        contentAlignment = Alignment.Center,
                    ) {
                        CoverArt(
                            coverUrl = track.coverUrl,
                            contentDescription = stringResource(R.string.player_cd_cover),
                            isVk = track.isVk,
                            accentColor = rgbToColor(track.colorRgb),
                            placeholderIconSize = 64.dp,
                            modifier = Modifier
                                .widthIn(max = 300.dp)
                                .fillMaxWidth(0.84f)
                                .aspectRatio(1f)
                                .clip(RoundedCornerShape(22.dp)),
                        )
                    }
                }

                item(key = "meta") {
                    Column(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalAlignment = Alignment.CenterHorizontally,
                        verticalArrangement = Arrangement.spacedBy(4.dp),
                    ) {
                        Text(
                            text = track.displayTitle(),
                            color = colors.onBackground,
                            fontSize = 22.sp,
                            fontWeight = FontWeight.Bold,
                            maxLines = 2,
                            overflow = TextOverflow.Ellipsis,
                            textAlign = TextAlign.Center,
                        )
                        Text(
                            text = track.artists,
                            color = colors.onSurfaceVariant,
                            fontSize = 15.sp,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                            textAlign = TextAlign.Center,
                        )
                        Row(
                            modifier = Modifier.padding(top = 4.dp),
                            horizontalArrangement = Arrangement.spacedBy(6.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            CompactBadge(
                                text = stringResource(
                                    if (track.isVk) R.string.player_source_badge_vk else R.string.player_source_badge_ya,
                                ),
                                backgroundColor = accent,
                                contentColor = onAccent,
                            )
                            if (track.explicit) {
                                CompactBadge(
                                    text = stringResource(R.string.player_explicit_badge),
                                    backgroundColor = colors.surfaceVariant,
                                    contentColor = colors.onSurfaceVariant,
                                )
                            }
                            if (track.overridden) {
                                Icon(
                                    imageVector = AppIcons.Shaka,
                                    contentDescription = null,
                                    tint = colors.onSurfaceVariant,
                                    modifier = Modifier.size(16.dp),
                                )
                            }
                            if (snapshot.format.isNotBlank()) {
                                CompactBadge(
                                    text = snapshot.format,
                                    backgroundColor = colors.surfaceVariant,
                                    contentColor = colors.onSurfaceVariant,
                                )
                            }
                        }
                    }
                }

                item(key = "progress") {
                    Column(modifier = Modifier.fillMaxWidth()) {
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
                            },
                            valueRange = 0f..sliderMax,
                            enabled = durationSec > 0f,
                            colors = SliderDefaults.colors(
                                thumbColor = accent,
                                activeTrackColor = accent,
                                inactiveTrackColor = colors.surfaceVariant,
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
                                color = colors.onSurfaceVariant,
                                fontSize = 11.sp,
                                fontFamily = FontFamily.Monospace,
                            )
                            Text(
                                text = formatSeconds(durationSec),
                                color = colors.onSurfaceVariant,
                                fontSize = 11.sp,
                                fontFamily = FontFamily.Monospace,
                            )
                        }
                    }
                }

                item(key = "controls") {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceEvenly,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        IconButton(onClick = { PlayerRepository.toggleDislike() }) {
                            Icon(
                                imageVector = if (snapshot.disliked) Icons.Rounded.ThumbDown else Icons.Rounded.ThumbDownOffAlt,
                                contentDescription = stringResource(R.string.player_cd_dislike),
                                tint = if (snapshot.disliked) YaMusicColors.ErrorRed else colors.onSurfaceVariant,
                                modifier = Modifier.size(24.dp),
                            )
                        }

                        IconButton(
                            onClick = { PlayerRepository.prev() },
                            modifier = Modifier.size(50.dp),
                        ) {
                            Icon(
                                imageVector = Icons.Rounded.SkipPrevious,
                                contentDescription = stringResource(R.string.player_cd_prev),
                                tint = colors.onBackground,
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
                                    contentDescription = stringResource(
                                        if (isPlaying) R.string.player_cd_pause else R.string.player_cd_play,
                                    ),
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
                                contentDescription = stringResource(R.string.player_cd_next),
                                tint = colors.onBackground,
                                modifier = Modifier.size(36.dp),
                            )
                        }

                        IconButton(onClick = { PlayerRepository.toggleLike() }) {
                            Icon(
                                imageVector = if (snapshot.liked) Icons.Rounded.Favorite else Icons.Rounded.FavoriteBorder,
                                contentDescription = stringResource(R.string.player_cd_like),
                                tint = if (snapshot.liked) YaMusicColors.YandexYellow else colors.onSurfaceVariant,
                                modifier = Modifier.size(24.dp),
                            )
                        }
                    }
                }

                item(key = "modes") {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.Center,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        val shuffle = snapshot.shuffle
                        val repeat = snapshot.repeat

                        IconButton(onClick = { PlayerRepository.setShuffle(!shuffle) }) {
                            Icon(
                                imageVector = Icons.Rounded.Shuffle,
                                contentDescription = stringResource(R.string.player_cd_shuffle),
                                tint = if (shuffle) YaMusicColors.YandexYellow else colors.onSurfaceVariant,
                            )
                        }

                        Spacer(modifier = Modifier.width(24.dp))

                        TextButton(
                            onClick = {
                                val next = when (repeat) {
                                    RepeatDto.OFF -> RepeatDto.ALL
                                    RepeatDto.ALL -> RepeatDto.ONE
                                    RepeatDto.ONE -> RepeatDto.OFF
                                }
                                PlayerRepository.setRepeat(next)
                            },
                        ) {
                            Icon(
                                imageVector = if (repeat == RepeatDto.ONE) Icons.Rounded.RepeatOne else Icons.Rounded.Repeat,
                                contentDescription = stringResource(R.string.player_cd_repeat),
                                tint = if (repeat != RepeatDto.OFF) YaMusicColors.YandexYellow else colors.onSurfaceVariant,
                                modifier = Modifier.size(22.dp),
                            )
                            Spacer(modifier = Modifier.width(6.dp))
                            Text(
                                text = stringResource(
                                    when (repeat) {
                                        RepeatDto.OFF -> R.string.player_repeat_off
                                        RepeatDto.ALL -> R.string.player_repeat_all
                                        RepeatDto.ONE -> R.string.player_repeat_one
                                    },
                                ),
                                color = if (repeat != RepeatDto.OFF) YaMusicColors.YandexYellow else colors.onSurfaceVariant,
                                fontSize = 13.sp,
                            )
                        }
                    }
                }

                item(key = "queue_header") {
                    Column {
                        HorizontalDivider(color = colors.outline.copy(alpha = 0.5f))
                        Spacer(modifier = Modifier.height(12.dp))
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.SpaceBetween,
                        ) {
                            Text(
                                text = stringResource(R.string.quick_player_queue_title),
                                color = colors.onBackground,
                                fontSize = 17.sp,
                                fontWeight = FontWeight.Bold,
                            )
                            if (snapshot.upcoming.isNotEmpty()) {
                                Surface(
                                    shape = RoundedCornerShape(999.dp),
                                    color = colors.surfaceVariant,
                                ) {
                                    Text(
                                        text = snapshot.upcoming.size.toString(),
                                        modifier = Modifier.padding(horizontal = 9.dp, vertical = 2.dp),
                                        color = colors.onSurfaceVariant,
                                        fontSize = 12.sp,
                                        fontWeight = FontWeight.SemiBold,
                                    )
                                }
                            }
                        }
                    }
                }

                if (snapshot.upcoming.isEmpty()) {
                    item(key = "queue_empty") {
                        Surface(
                            modifier = Modifier.fillMaxWidth(),
                            shape = RoundedCornerShape(14.dp),
                            color = colors.surface,
                            border = BorderStroke(1.dp, colors.outline),
                        ) {
                            Text(
                                text = stringResource(R.string.player_queue_empty),
                                modifier = Modifier.padding(18.dp),
                                color = colors.onSurfaceVariant,
                                fontSize = 13.sp,
                                textAlign = TextAlign.Center,
                            )
                        }
                    }
                } else {
                    itemsIndexed(
                        items = snapshot.upcoming,
                        key = { idx, item -> "q_${idx}_${item.id}" },
                    ) { idx, item ->
                        QuickQueueRow(
                            track = item,
                            onClick = { PlayerRepository.jumpQueue(idx) },
                            onRemove = { PlayerRepository.removeQueue(idx) },
                        )
                    }
                }

                item(key = "bottom_pad") {
                    Spacer(modifier = Modifier.height(12.dp))
                }
            }
        }
    }
}

@Composable
private fun QuickQueueRow(
    track: TrackDto,
    onClick: () -> Unit,
    onRemove: () -> Unit,
) {
    val colors = MaterialTheme.colorScheme
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(12.dp))
            .clickable(onClick = onClick)
            .padding(start = 4.dp, end = 0.dp, top = 5.dp, bottom = 5.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        CoverArt(
            coverUrl = track.coverUrl,
            contentDescription = stringResource(R.string.player_cd_cover),
            isVk = track.isVk,
            accentColor = rgbToColor(track.colorRgb),
            placeholderIconSize = 18.dp,
            modifier = Modifier
                .size(44.dp)
                .clip(RoundedCornerShape(8.dp)),
        )
        Spacer(modifier = Modifier.width(10.dp))
        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = track.displayTitle(),
                color = colors.onSurface,
                fontSize = 14.sp,
                fontWeight = FontWeight.Medium,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                text = track.artists,
                color = colors.onSurfaceVariant,
                fontSize = 12.sp,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        if (track.durationMs > 0UL) {
            Spacer(modifier = Modifier.width(6.dp))
            Text(
                text = formatDurationMs(track.durationMs),
                color = colors.onSurfaceVariant,
                fontSize = 11.sp,
                fontFamily = FontFamily.Monospace,
            )
        }
        IconButton(
            onClick = onRemove,
            modifier = Modifier.size(38.dp),
        ) {
            Icon(
                imageVector = Icons.Rounded.Close,
                contentDescription = stringResource(R.string.player_cd_remove_queue),
                tint = colors.onSurfaceVariant,
                modifier = Modifier.size(18.dp),
            )
        }
    }
}
