package io.github.adequateee.yamusicrusted

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import uniffi.yamusic.AppBootstrapInfo

private val BrandYellow = Color(0xFFFFDD2D)
private val StatusGreen = Color(0xFF2ECC71)
private val StatusRed = Color(0xFFFF5C5C)

private val DarkPalette = darkColorScheme(
    primary = BrandYellow,
    onPrimary = Color(0xFF141414),
    background = Color(0xFF0D0D0F),
    onBackground = Color(0xFFF3F3F5),
    surface = Color(0xFF17171B),
    onSurface = Color(0xFFF3F3F5),
    surfaceVariant = Color(0xFF232329),
    onSurfaceVariant = Color(0xFFA0A0AB),
    outline = Color(0xFF292930),
    error = StatusRed,
)

private val LightPalette = lightColorScheme(
    primary = BrandYellow,
    onPrimary = Color(0xFF141414),
    background = Color(0xFFF6F6F8),
    onBackground = Color(0xFF141417),
    surface = Color(0xFFFFFFFF),
    onSurface = Color(0xFF141417),
    surfaceVariant = Color(0xFFECECF1),
    onSurfaceVariant = Color(0xFF60606B),
    outline = Color(0xFFE1E1E8),
    error = Color(0xFFD93838),
)

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()

        val info = App.bootstrap
        val error = App.bootstrapError
        val cachePath = cacheDir.absolutePath + "/yamusic_rusted"

        setContent {
            val useDark = when (info?.theme?.lowercase()) {
                "dark" -> true
                "light" -> false
                else -> isSystemInDarkTheme()
            }
            MaterialTheme(
                colorScheme = if (useDark) DarkPalette else LightPalette,
            ) {
                Surface(
                    modifier = Modifier.fillMaxSize(),
                    color = MaterialTheme.colorScheme.background,
                ) {
                    DiagnosticsScreen(
                        info = info,
                        cachePath = cachePath,
                        error = error,
                    )
                }
            }
        }
    }
}

@Composable
private fun DiagnosticsScreen(
    info: AppBootstrapInfo?,
    cachePath: String,
    error: String?,
) {
    val colors = MaterialTheme.colorScheme
    val isReady = info != null && error == null

    Column(
        modifier = Modifier
            .fillMaxSize()
            .systemBarsPadding()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 20.dp, vertical = 24.dp),
        verticalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        Text(
            text = stringResource(R.string.diag_badge),
            color = colors.primary,
            fontSize = 11.sp,
            fontWeight = FontWeight.Bold,
            letterSpacing = 1.2.sp,
        )

        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text(
                text = stringResource(R.string.app_name),
                color = colors.onBackground,
                fontSize = 28.sp,
                fontWeight = FontWeight.Bold,
            )

            Surface(
                shape = RoundedCornerShape(999.dp),
                color = if (isReady) StatusGreen.copy(alpha = 0.14f) else colors.error.copy(alpha = 0.14f),
                border = BorderStroke(
                    width = 1.dp,
                    color = if (isReady) StatusGreen.copy(alpha = 0.45f) else colors.error.copy(alpha = 0.45f),
                ),
            ) {
                Row(
                    modifier = Modifier.padding(horizontal = 12.dp, vertical = 6.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Box(
                        modifier = Modifier
                            .size(8.dp)
                            .clip(CircleShape)
                            .background(if (isReady) StatusGreen else colors.error),
                    )
                    Spacer(modifier = Modifier.width(8.dp))
                    Text(
                        text = if (isReady) {
                            stringResource(R.string.diag_status_ready)
                        } else {
                            stringResource(R.string.diag_status_error)
                        },
                        color = if (isReady) StatusGreen else colors.error,
                        fontSize = 13.sp,
                        fontWeight = FontWeight.Medium,
                    )
                }
            }
        }

        if (error != null) {
            SectionCard(title = stringResource(R.string.diag_status_error)) {
                Text(
                    text = error,
                    color = colors.error,
                    fontSize = 13.sp,
                    fontFamily = FontFamily.Monospace,
                )
            }
        }

        if (info != null) {
            SectionCard(title = stringResource(R.string.diag_section_core)) {
                InfoRow(
                    label = stringResource(R.string.diag_label_version),
                    value = "v${info.version}",
                    monospace = true,
                )
                CardDivider()
                InfoRow(
                    label = stringResource(R.string.diag_label_sample_rate),
                    value = stringResource(R.string.diag_unit_hz, info.sampleRate.toInt()),
                    monospace = true,
                )
                CardDivider()
                InfoRow(
                    label = stringResource(R.string.diag_label_config_dir),
                    value = info.configDir,
                    monospace = true,
                )
                CardDivider()
                InfoRow(
                    label = stringResource(R.string.diag_label_cache_dir),
                    value = cachePath,
                    monospace = true,
                )
            }

            SectionCard(title = stringResource(R.string.diag_section_tokens)) {
                TokenRow(
                    label = stringResource(R.string.diag_label_yandex_token),
                    connected = info.hasYandexToken,
                )
                CardDivider()
                TokenRow(
                    label = stringResource(R.string.diag_label_vk_token),
                    connected = info.hasVkToken,
                )
            }

            SectionCard(title = stringResource(R.string.diag_section_prefs)) {
                InfoRow(
                    label = stringResource(R.string.diag_label_theme),
                    value = info.theme,
                )
                CardDivider()
                InfoRow(
                    label = stringResource(R.string.diag_label_lang),
                    value = info.lang.uppercase(),
                )
            }
        }

        Spacer(modifier = Modifier.height(8.dp))
    }
}

@Composable
private fun SectionCard(
    title: String,
    content: @Composable () -> Unit,
) {
    val colors = MaterialTheme.colorScheme
    Surface(
        modifier = Modifier.fillMaxWidth(),
        shape = RoundedCornerShape(16.dp),
        color = colors.surface,
        border = BorderStroke(1.dp, colors.outline),
    ) {
        Column(
            modifier = Modifier.padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Text(
                text = title,
                color = colors.onSurfaceVariant,
                fontSize = 12.sp,
                fontWeight = FontWeight.SemiBold,
                letterSpacing = 0.4.sp,
            )
            content()
        }
    }
}

@Composable
private fun InfoRow(
    label: String,
    value: String,
    monospace: Boolean = false,
) {
    val colors = MaterialTheme.colorScheme
    Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
        Text(
            text = label,
            color = colors.onSurfaceVariant,
            fontSize = 12.sp,
        )
        Text(
            text = value,
            color = colors.onSurface,
            fontSize = if (monospace) 13.sp else 15.sp,
            fontFamily = if (monospace) FontFamily.Monospace else FontFamily.Default,
            fontWeight = FontWeight.Medium,
        )
    }
}

@Composable
private fun TokenRow(
    label: String,
    connected: Boolean,
) {
    val colors = MaterialTheme.colorScheme
    val dotColor = if (connected) StatusGreen else colors.onSurfaceVariant.copy(alpha = 0.45f)
    Row(
        modifier = Modifier.fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.SpaceBetween,
    ) {
        Text(
            text = label,
            color = colors.onSurface,
            fontSize = 15.sp,
            fontWeight = FontWeight.Medium,
        )
        Row(verticalAlignment = Alignment.CenterVertically) {
            Box(
                modifier = Modifier
                    .size(8.dp)
                    .clip(CircleShape)
                    .background(dotColor),
            )
            Spacer(modifier = Modifier.width(6.dp))
            Text(
                text = if (connected) {
                    stringResource(R.string.diag_token_present)
                } else {
                    stringResource(R.string.diag_token_missing)
                },
                color = if (connected) StatusGreen else colors.onSurfaceVariant,
                fontSize = 13.sp,
            )
        }
    }
}

@Composable
private fun CardDivider() {
    HorizontalDivider(
        thickness = 1.dp,
        color = MaterialTheme.colorScheme.outline.copy(alpha = 0.65f),
    )
}
