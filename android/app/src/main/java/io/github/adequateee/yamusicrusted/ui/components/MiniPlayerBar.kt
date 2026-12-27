package io.github.adequateee.yamusicrusted.ui.components

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material.icons.rounded.FavoriteBorder
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.adequateee.yamusicrusted.R
import io.github.adequateee.yamusicrusted.ui.theme.YaMusicColors
import kotlin.math.roundToInt
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import uniffi.yamusic.PlayerSnapshot

@Composable
fun MiniPlayerBar(
    snapshot: PlayerSnapshot,
    onOpenPlayer: () -> Unit,
    onTogglePlayPause: () -> Unit,
    onToggleLike: () -> Unit,
    onNext: () -> Unit,
    onPrev: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val track = snapshot.track ?: return
    val colors = MaterialTheme.colorScheme
    val isPlaying = snapshot.playing
    val isLoading = snapshot.loading
    val liked = snapshot.liked
    val accent = if (track.isVk) YaMusicColors.VkBlue else YaMusicColors.YandexYellow

    val durationSec = maxOf(
        if (snapshot.durationSec.isFinite()) snapshot.durationSec.coerceAtLeast(0f) else 0f,
        (track.durationMs.toDouble() / 1000.0).toFloat().coerceAtLeast(0f),
    )

    var displayPosSec by remember(track.id) {
        mutableFloatStateOf(
            if (snapshot.positionSec.isFinite()) snapshot.positionSec.coerceAtLeast(0f) else 0f,
        )
    }

    LaunchedEffect(snapshot.positionSec, track.id) {
        if (snapshot.positionSec.isFinite()) {
            displayPosSec = snapshot.positionSec.coerceAtLeast(0f)
        }
    }

    LaunchedEffect(isPlaying, isLoading, durationSec, track.id) {
        if (isPlaying && !isLoading) {
            var lastTickMs = android.os.SystemClock.elapsedRealtime()
            while (isActive) {
                delay(250L)
                val now = android.os.SystemClock.elapsedRealtime()
                val delta = (now - lastTickMs) / 1000f
                lastTickMs = now
                val next = displayPosSec + delta
                displayPosSec = if (durationSec > 0f) next.coerceAtMost(durationSec) else next
            }
        }
    }

    val progress = if (durationSec > 0f) {
        (displayPosSec / durationSec).coerceIn(0f, 1f)
    } else {
        0f
    }

    var dragOffsetX by remember { mutableFloatStateOf(0f) }
    val animatedOffsetX by animateFloatAsState(
        targetValue = dragOffsetX,
        animationSpec = tween(durationMillis = if (dragOffsetX == 0f) 180 else 0),
        label = "miniPlayerSwipe",
    )
    val swipeThresholdPx = with(LocalDensity.current) { 72.dp.toPx() }
    val maxOffsetPx = with(LocalDensity.current) { 120.dp.toPx() }
    val openCd = stringResource(R.string.mini_player_cd_open)

    Surface(
        modifier = modifier
            .fillMaxWidth()
            .offset { IntOffset(animatedOffsetX.roundToInt(), 0) }
            .clip(RoundedCornerShape(16.dp))
            .semantics { contentDescription = openCd }
            .pointerInput(track.id) {
                detectHorizontalDragGestures(
                    onDragStart = { dragOffsetX = 0f },
                    onHorizontalDrag = { change, dragAmount ->
                        change.consume()
                        dragOffsetX = (dragOffsetX + dragAmount).coerceIn(-maxOffsetPx, maxOffsetPx)
                    },
                    onDragEnd = {
                        val total = dragOffsetX
                        dragOffsetX = 0f
                        when {
                            total <= -swipeThresholdPx -> onNext()
                            total >= swipeThresholdPx -> onPrev()
                        }
                    },
                    onDragCancel = { dragOffsetX = 0f },
                )
            }
            .clickable(onClick = onOpenPlayer),
        shape = RoundedCornerShape(16.dp),
        color = colors.surface.copy(alpha = 0.96f),
        border = BorderStroke(1.dp, colors.outline.copy(alpha = 0.7f)),
        shadowElevation = 8.dp,
    ) {
        Column(modifier = Modifier.fillMaxWidth()) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(start = 10.dp, end = 6.dp, top = 8.dp, bottom = 7.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                CoverArt(
                    coverUrl = track.coverUrl,
                    contentDescription = stringResource(R.string.player_cd_cover),
                    isVk = track.isVk,
                    accentColor = rgbToColor(track.colorRgb),
                    placeholderIconSize = 20.dp,
                    modifier = Modifier
                        .size(44.dp)
                        .clip(RoundedCornerShape(10.dp)),
                )

                Spacer(modifier = Modifier.width(12.dp))

                Column(
                    modifier = Modifier.weight(1f),
                    verticalArrangement = Arrangement.spacedBy(1.dp),
                ) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(5.dp),
                    ) {
                        Text(
                            text = track.displayTitle(),
                            color = colors.onSurface,
                            fontSize = 14.sp,
                            fontWeight = FontWeight.SemiBold,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                            modifier = Modifier.weight(1f, fill = false),
                        )
                        if (track.explicit) {
                            CompactBadge(
                                text = stringResource(R.string.player_explicit_badge),
                                backgroundColor = colors.surfaceVariant,
                                contentColor = colors.onSurfaceVariant,
                            )
                        }
                        if (track.isVk) {
                            CompactBadge(
                                text = stringResource(R.string.player_source_badge_vk),
                                backgroundColor = YaMusicColors.VkBlue,
                                contentColor = Color.White,
                            )
                        }
                    }
                    Text(
                        text = track.artists,
                        color = colors.onSurfaceVariant,
                        fontSize = 12.sp,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }

                IconButton(
                    onClick = onToggleLike,
                    modifier = Modifier.size(40.dp),
                ) {
                    Icon(
                        imageVector = if (liked) Icons.Rounded.Favorite else Icons.Rounded.FavoriteBorder,
                        contentDescription = stringResource(R.string.player_cd_like),
                        tint = if (liked) YaMusicColors.YandexYellow else colors.onSurfaceVariant,
                        modifier = Modifier.size(21.dp),
                    )
                }

                IconButton(
                    onClick = onTogglePlayPause,
                    modifier = Modifier.size(42.dp),
                ) {
                    if (isLoading) {
                        CircularProgressIndicator(
                            modifier = Modifier.size(20.dp),
                            strokeWidth = 2.dp,
                            color = accent,
                        )
                    } else {
                        Icon(
                            imageVector = if (isPlaying) Icons.Rounded.Pause else Icons.Rounded.PlayArrow,
                            contentDescription = stringResource(
                                if (isPlaying) R.string.player_cd_pause else R.string.player_cd_play,
                            ),
                            tint = colors.onSurface,
                            modifier = Modifier.size(28.dp),
                        )
                    }
                }
            }

            // Тонкая полоса прогресса внизу мини-плеера
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(2.5.dp)
                    .background(colors.surfaceVariant.copy(alpha = 0.65f)),
            ) {
                Box(
                    modifier = Modifier
                        .fillMaxHeight()
                        .fillMaxWidth(progress)
                        .background(accent),
                )
            }
        }
    }
}
