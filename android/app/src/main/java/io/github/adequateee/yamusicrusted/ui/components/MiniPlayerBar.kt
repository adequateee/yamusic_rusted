package io.github.adequateee.yamusicrusted.ui.components

import android.os.SystemClock
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.CastConnected
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material.icons.rounded.FavoriteBorder
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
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
import androidx.compose.ui.graphics.luminance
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
import io.github.adequateee.yamusicrusted.ui.theme.AppIcons
import io.github.adequateee.yamusicrusted.ui.theme.YaMusicColors
import kotlin.math.roundToInt
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import uniffi.yamusic.TrackDto

@Composable
fun MiniPlayerBar(
    track: TrackDto,
    isPlaying: Boolean,
    isLoading: Boolean,
    liked: Boolean,
    positionSec: Float,
    durationSec: Float,
    remoteDeviceTitle: String? = null,
    onOpenPlayer: () -> Unit,
    onTogglePlayPause: () -> Unit,
    onToggleLike: () -> Unit,
    onNext: () -> Unit,
    onPrev: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = MaterialTheme.colorScheme
    val isDark = colors.background.luminance() < 0.5f
    val containerColor = if (isDark) Color(0xFF19191D) else Color(0xFFF1F0ED)
    val progressFillColor = if (isDark) Color(0xFF2B2B32) else Color(0xFFE3E1DC)
    val titleColor = if (isDark) Color.White else colors.onSurface
    val subtitleColor = if (isDark) Color.White.copy(alpha = 0.58f) else colors.onSurfaceVariant
    val accent = if (track.isVk) YaMusicColors.VkBlue else YaMusicColors.YandexYellow

    val safeDurationSec = maxOf(
        if (durationSec.isFinite()) durationSec.coerceAtLeast(0f) else 0f,
        (track.durationMs.toDouble() / 1000.0).toFloat().coerceAtLeast(0f),
    )

    var displayPosSec by remember(track.id) {
        mutableFloatStateOf(if (positionSec.isFinite()) positionSec.coerceAtLeast(0f) else 0f)
    }

    LaunchedEffect(positionSec, track.id) {
        if (positionSec.isFinite()) {
            displayPosSec = positionSec.coerceAtLeast(0f)
        }
    }

    LaunchedEffect(isPlaying, isLoading, safeDurationSec, track.id) {
        if (isPlaying && !isLoading) {
            var lastTickMs = SystemClock.elapsedRealtime()
            while (isActive) {
                delay(250L)
                val now = SystemClock.elapsedRealtime()
                val delta = (now - lastTickMs) / 1000f
                lastTickMs = now
                val next = displayPosSec + delta
                displayPosSec = if (safeDurationSec > 0f) next.coerceAtMost(safeDurationSec) else next
            }
        }
    }

    val progress = if (safeDurationSec > 0f) {
        (displayPosSec / safeDurationSec).coerceIn(0f, 1f)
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
    val shape = RoundedCornerShape(14.dp)

    Box(
        modifier = modifier
            .fillMaxWidth()
            .height(60.dp)
            .offset { IntOffset(animatedOffsetX.roundToInt(), 0) }
            .clip(shape)
            .background(containerColor)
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
    ) {
        // Встроенная заливка прогресса во всю высоту карточки (как в оригинале)
        if (progress > 0f) {
            Box(
                modifier = Modifier
                    .fillMaxHeight()
                    .fillMaxWidth(progress)
                    .background(progressFillColor),
            )
        }

        Row(
            modifier = Modifier
                .fillMaxSize()
                .padding(start = 8.dp, end = 4.dp),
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
                    .clip(RoundedCornerShape(8.dp)),
            )

            Spacer(modifier = Modifier.width(11.dp))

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
                        color = titleColor,
                        fontSize = 14.sp,
                        fontWeight = FontWeight.SemiBold,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f, fill = false),
                    )
                    if (track.explicit) {
                        CompactBadge(
                            text = stringResource(R.string.player_explicit_badge),
                            backgroundColor = if (isDark) Color.White.copy(alpha = 0.12f) else colors.surfaceVariant,
                            contentColor = subtitleColor,
                        )
                    }
                    if (track.overridden) {
                        Icon(
                            imageVector = AppIcons.Shaka,
                            contentDescription = null,
                            tint = subtitleColor,
                            modifier = Modifier.size(15.dp),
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
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    if (!remoteDeviceTitle.isNullOrBlank()) {
                        Icon(
                            imageVector = Icons.Rounded.CastConnected,
                            contentDescription = null,
                            tint = YaMusicColors.YandexYellow,
                            modifier = Modifier.size(12.dp),
                        )
                        Text(
                            text = "$remoteDeviceTitle · ${track.artists}",
                            color = YaMusicColors.YandexYellow.copy(alpha = 0.9f),
                            fontSize = 12.sp,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    } else {
                        Text(
                            text = track.artists,
                            color = subtitleColor,
                            fontSize = 12.sp,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
            }

            if (remoteDeviceTitle == null) {
                IconButton(
                    onClick = onToggleLike,
                    modifier = Modifier.size(40.dp),
                ) {
                    Icon(
                        imageVector = if (liked) Icons.Rounded.Favorite else Icons.Rounded.FavoriteBorder,
                        contentDescription = stringResource(R.string.player_cd_like),
                        tint = if (liked) YaMusicColors.HeartRed else subtitleColor,
                        modifier = Modifier.size(21.dp),
                    )
                }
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
                        tint = titleColor,
                        modifier = Modifier.size(28.dp),
                    )
                }
            }
        }
    }
}
