package io.github.adequateee.yamusicrusted.ui.components

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.widget.Toast
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.MusicNote
import androidx.compose.material.icons.rounded.Person
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import coil3.compose.SubcomposeAsyncImage
import io.github.adequateee.yamusicrusted.R
import io.github.adequateee.yamusicrusted.ui.theme.YaMusicColors
import java.util.Locale
import uniffi.yamusic.TrackDto

@Composable
fun CoverArt(
    coverUrl: String?,
    contentDescription: String?,
    modifier: Modifier = Modifier,
    isVk: Boolean = false,
    isArtist: Boolean = false,
    accentColor: Color? = null,
    placeholderIconSize: Dp = 24.dp,
) {
    val cleanUrl = coverUrl?.trim()?.takeIf { it.isNotEmpty() }
    val isDark = MaterialTheme.colorScheme.background.luminance() < 0.5f
    val fallbackBg = when {
        accentColor != null -> Brush.linearGradient(
            listOf(
                accentColor.copy(alpha = 0.72f),
                accentColor.copy(alpha = 0.35f),
                YaMusicColors.BgSecondaryDark,
            ),
        )
        isVk -> Brush.linearGradient(
            listOf(Color(0xFF1D3B8B), YaMusicColors.VkBlue, Color(0xFF0E172A)),
        )
        isDark -> Brush.linearGradient(listOf(Color(0xFF1D1D22), Color(0xFF16161A)))
        else -> Brush.linearGradient(listOf(Color(0xFFEAE8E3), Color(0xFFDFDDD7)))
    }
    val placeholderTint = if (isDark || accentColor != null || isVk) {
        Color.White.copy(alpha = 0.36f)
    } else {
        Color.Black.copy(alpha = 0.30f)
    }

    Box(
        modifier = modifier.background(fallbackBg),
        contentAlignment = Alignment.Center,
    ) {
        if (cleanUrl != null) {
            SubcomposeAsyncImage(
                model = cleanUrl,
                contentDescription = contentDescription,
                contentScale = ContentScale.Crop,
                error = {
                    Icon(
                        imageVector = if (isArtist) Icons.Rounded.Person else Icons.Rounded.MusicNote,
                        contentDescription = null,
                        tint = placeholderTint,
                        modifier = Modifier.size(placeholderIconSize),
                    )
                },
                modifier = Modifier.fillMaxSize(),
            )
        } else {
            Icon(
                imageVector = if (isArtist) Icons.Rounded.Person else Icons.Rounded.MusicNote,
                contentDescription = null,
                tint = placeholderTint,
                modifier = Modifier.size(placeholderIconSize),
            )
        }
    }
}

@Composable
fun CompactBadge(
    text: String,
    backgroundColor: Color,
    contentColor: Color,
    modifier: Modifier = Modifier,
) {
    Surface(
        modifier = modifier,
        shape = RoundedCornerShape(4.dp),
        color = backgroundColor,
    ) {
        Text(
            text = text,
            modifier = Modifier.padding(horizontal = 4.dp, vertical = 1.dp),
            color = contentColor,
            fontSize = 9.sp,
            fontWeight = FontWeight.Bold,
            lineHeight = 11.sp,
        )
    }
}

fun TrackDto.displayTitle(): String {
    return if (version.isNotBlank()) "$title ($version)" else title
}

fun rgbToColor(rgb: UInt?): Color? {
    if (rgb == null) return null
    val masked = rgb.toLong() and 0xFFFFFFL
    return Color(masked or 0xFF000000L)
}

fun formatDurationMs(durationMs: ULong): String {
    val totalSec = (durationMs.toDouble() / 1000.0).coerceAtLeast(0.0)
    return formatSeconds(totalSec.toFloat())
}

fun formatSeconds(seconds: Float): String {
    val safe = if (seconds.isFinite()) seconds.coerceAtLeast(0f) else 0f
    val total = safe.toInt()
    val h = total / 3600
    val m = (total % 3600) / 60
    val s = total % 60
    return if (h > 0) {
        String.format(Locale.US, "%d:%02d:%02d", h, m, s)
    } else {
        String.format(Locale.US, "%d:%02d", m, s)
    }
}

fun shareUrlIntent(context: Context, url: String, title: String = "") {
    val trimmed = url.trim()
    if (trimmed.isEmpty()) {
        Toast.makeText(context, context.getString(R.string.common_share_error), Toast.LENGTH_SHORT).show()
        return
    }
    val body = if (title.isNotBlank()) "$title\n$trimmed" else trimmed
    val intent = Intent(Intent.ACTION_SEND).apply {
        type = "text/plain"
        putExtra(Intent.EXTRA_TEXT, body)
        addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    }
    try {
        val chooser = Intent.createChooser(intent, context.getString(R.string.track_menu_share)).apply {
            addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        }
        context.startActivity(chooser)
    } catch (_: ActivityNotFoundException) {
        Toast.makeText(context, context.getString(R.string.common_share_error), Toast.LENGTH_SHORT).show()
    }
}

@Composable
fun cardSurfaceColor(): Color = MaterialTheme.colorScheme.surface
