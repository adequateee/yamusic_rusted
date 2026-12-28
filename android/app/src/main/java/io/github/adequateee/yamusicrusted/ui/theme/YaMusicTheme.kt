package io.github.adequateee.yamusicrusted.ui.theme

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import java.util.Locale

object YaMusicColors {
    // Dark palette
    val BgPrimaryDark = Color(0xFF000000)
    val BgSecondaryDark = Color(0xFF141414)
    val BgPlaceholderDark = Color(0x14FFFFFF)
    val TextPrimaryDark = Color(0xE6FFFFFF)
    val TextSecondaryDark = Color(0x80FFFFFF)

    // Light palette
    val BgPrimaryLight = Color(0xFFFFFFFF)
    val BgSecondaryLight = Color(0xFFF6F5F3)
    val BgPlaceholderLight = Color(0x08000000)
    val TextPrimaryLight = Color(0xE6000000)
    val TextSecondaryLight = Color(0x80000000)

    // Brand & semantic accents
    val YandexYellow = Color(0xFFFFDB4D)
    val YandexOrange = Color(0xFFFF5500)
    val VkBlue = Color(0xFF3A71F9)
    val HeartRed = Color(0xFFFF4B3A)
    val ErrorRed = Color(0xFFE5312E)
    val GoodGreen = Color(0xFF3BB33B)
}

private val DarkColorScheme = darkColorScheme(
    primary = YaMusicColors.YandexYellow,
    onPrimary = Color(0xFF141414),
    primaryContainer = Color(0xFF3A310A),
    onPrimaryContainer = YaMusicColors.YandexYellow,
    secondary = YaMusicColors.VkBlue,
    onSecondary = Color.White,
    secondaryContainer = Color(0xFF182A59),
    onSecondaryContainer = Color(0xFFDCE6FF),
    tertiary = YaMusicColors.YandexOrange,
    onTertiary = Color.White,
    background = YaMusicColors.BgPrimaryDark,
    onBackground = YaMusicColors.TextPrimaryDark,
    surface = YaMusicColors.BgSecondaryDark,
    onSurface = YaMusicColors.TextPrimaryDark,
    surfaceVariant = YaMusicColors.BgPlaceholderDark,
    onSurfaceVariant = YaMusicColors.TextSecondaryDark,
    surfaceContainerLowest = YaMusicColors.BgPrimaryDark,
    surfaceContainerLow = Color(0xFF0C0C0C),
    surfaceContainer = YaMusicColors.BgSecondaryDark,
    surfaceContainerHigh = Color(0xFF1C1C1C),
    surfaceContainerHighest = Color(0xFF242424),
    outline = Color(0x26FFFFFF),
    outlineVariant = Color(0x14FFFFFF),
    error = YaMusicColors.ErrorRed,
    onError = Color.White,
)

private val LightColorScheme = lightColorScheme(
    primary = YaMusicColors.YandexYellow,
    onPrimary = Color(0xFF141414),
    primaryContainer = Color(0xFFFFF1B8),
    onPrimaryContainer = Color(0xFF2B2200),
    secondary = YaMusicColors.VkBlue,
    onSecondary = Color.White,
    secondaryContainer = Color(0xFFE0E8FF),
    onSecondaryContainer = Color(0xFF0D235C),
    tertiary = YaMusicColors.YandexOrange,
    onTertiary = Color.White,
    background = YaMusicColors.BgPrimaryLight,
    onBackground = YaMusicColors.TextPrimaryLight,
    surface = YaMusicColors.BgSecondaryLight,
    onSurface = YaMusicColors.TextPrimaryLight,
    surfaceVariant = YaMusicColors.BgPlaceholderLight,
    onSurfaceVariant = YaMusicColors.TextSecondaryLight,
    surfaceContainerLowest = YaMusicColors.BgPrimaryLight,
    surfaceContainerLow = Color(0xFFFAF9F7),
    surfaceContainer = YaMusicColors.BgSecondaryLight,
    surfaceContainerHigh = Color(0xFFEFEEEB),
    surfaceContainerHighest = Color(0xFFE8E6E2),
    outline = Color(0x1F000000),
    outlineVariant = Color(0x0F000000),
    error = YaMusicColors.ErrorRed,
    onError = Color.White,
)

@Composable
fun YaMusicTheme(
    themeMode: String = "system",
    content: @Composable () -> Unit,
) {
    val useDark = when (themeMode.lowercase(Locale.ROOT)) {
        "dark" -> true
        "light" -> false
        else -> isSystemInDarkTheme()
    }

    MaterialTheme(
        colorScheme = if (useDark) DarkColorScheme else LightColorScheme,
        content = content,
    )
}
