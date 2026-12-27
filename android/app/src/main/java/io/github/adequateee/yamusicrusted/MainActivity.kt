package io.github.adequateee.yamusicrusted

import android.Manifest
import android.content.ComponentName
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import android.os.SystemClock
import android.util.Log
import androidx.activity.ComponentActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.AutoAwesome
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.ErrorOutline
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material.icons.rounded.FavoriteBorder
import androidx.compose.material.icons.rounded.GraphicEq
import androidx.compose.material.icons.rounded.ManageAccounts
import androidx.compose.material.icons.rounded.MusicNote
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Repeat
import androidx.compose.material.icons.rounded.RepeatOne
import androidx.compose.material.icons.rounded.Shuffle
import androidx.compose.material.icons.rounded.SkipNext
import androidx.compose.material.icons.rounded.SkipPrevious
import androidx.compose.material.icons.rounded.ThumbDown
import androidx.compose.material.icons.rounded.ThumbDownOffAlt
import androidx.compose.material.icons.rounded.Waves
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.FilledIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.content.ContextCompat
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.lifecycleScope
import androidx.media3.session.MediaController
import androidx.media3.session.SessionToken
import coil3.compose.AsyncImage
import com.google.common.util.concurrent.ListenableFuture
import io.github.adequateee.yamusicrusted.core.PlayerRepository
import io.github.adequateee.yamusicrusted.media.MusicLibraryService
import io.github.adequateee.yamusicrusted.ui.auth.AuthScreen
import java.util.Locale
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import uniffi.yamusic.AuthState
import uniffi.yamusic.MeterSnapshot
import uniffi.yamusic.PlayerSnapshot
import uniffi.yamusic.PlayerStatusDto
import uniffi.yamusic.RepeatDto
import uniffi.yamusic.SourceDto
import uniffi.yamusic.TrackDto

private val BrandYellow = Color(0xFFFFDB4D)
private val BrandYellowOn = Color(0xFF141414)
private val VkBlue = Color(0xFF2756FF)
private val StatusGreen = Color(0xFF2ECC71)
private val StatusRed = Color(0xFFFF5C5C)

private val DarkPalette = darkColorScheme(
    primary = BrandYellow,
    onPrimary = BrandYellowOn,
    secondary = VkBlue,
    onSecondary = Color.White,
    background = Color(0xFF0D0D0F),
    onBackground = Color(0xFFF3F3F5),
    surface = Color(0xFF17171C),
    onSurface = Color(0xFFF3F3F5),
    surfaceVariant = Color(0xFF23232A),
    onSurfaceVariant = Color(0xFFA0A0AB),
    outline = Color(0xFF2A2A32),
    error = StatusRed,
)

private val LightPalette = lightColorScheme(
    primary = BrandYellow,
    onPrimary = BrandYellowOn,
    secondary = VkBlue,
    onSecondary = Color.White,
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
    private var controllerFuture: ListenableFuture<MediaController>? = null
    private var mediaController: MediaController? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()

        val info = App.bootstrap
        val bootstrapError = App.bootstrapError

        setContent {
            val useDark = when (info?.theme?.lowercase(Locale.ROOT)) {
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
                    if (bootstrapError != null && info == null) {
                        BootstrapErrorScreen(error = bootstrapError)
                    } else {
                        YaMusicRoot()
                    }
                }
            }
        }
    }

    override fun onStart() {
        super.onStart()
        connectMediaController()
        if (App.bootstrap != null) {
            lifecycleScope.launch {
                try {
                    PlayerRepository.refreshAuthState()
                } catch (e: CancellationException) {
                    throw e
                } catch (t: Throwable) {
                    Log.w(TAG, "Failed to refresh auth state on start", t)
                }
            }
        }
    }

    override fun onStop() {
        mediaController = null
        controllerFuture?.let { MediaController.releaseFuture(it) }
        controllerFuture = null
        super.onStop()
    }

    private fun connectMediaController() {
        val token = SessionToken(this, ComponentName(this, MusicLibraryService::class.java))
        val future = MediaController.Builder(this, token).buildAsync()
        controllerFuture = future
        future.addListener(
            {
                if (controllerFuture === future) {
                    try {
                        mediaController = future.get()
                    } catch (t: Throwable) {
                        Log.w(TAG, "MediaController connection failed", t)
                    }
                }
            },
            ContextCompat.getMainExecutor(this),
        )
    }

    companion object {
        private const val TAG = "MainActivity"
    }
}

@Composable
private fun YaMusicRoot() {
    val context = LocalContext.current
    val authState by PlayerRepository.authState.collectAsStateWithLifecycle()
    val snapshot by PlayerRepository.snapshot.collectAsStateWithLifecycle()
    val meter by PlayerRepository.meter.collectAsStateWithLifecycle()

    var requestedNotifications by rememberSaveable { mutableStateOf(false) }
    val notifPermissionLauncher = rememberLauncherForActivityResult(
        contract = ActivityResultContracts.RequestPermission(),
    ) { }

    LaunchedEffect(Unit) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU && !requestedNotifications) {
            val granted = ContextCompat.checkSelfPermission(
                context,
                Manifest.permission.POST_NOTIFICATIONS,
            ) == PackageManager.PERMISSION_GRANTED
            if (!granted) {
                requestedNotifications = true
                notifPermissionLauncher.launch(Manifest.permission.POST_NOTIFICATIONS)
            }
        }
    }

    val hasAnyAccount = authState.yandexLoggedIn || authState.vkLoggedIn
    var showAccounts by rememberSaveable { mutableStateOf(false) }

    LaunchedEffect(hasAnyAccount) {
        if (!hasAnyAccount) {
            showAccounts = false
        }
    }

    if (!hasAnyAccount || showAccounts) {
        AuthScreen(
            authState = authState,
            canNavigateBack = hasAnyAccount,
            onDone = { showAccounts = false },
        )
    } else {
        PlayerScreen(
            authState = authState,
            snapshot = snapshot,
            meter = meter,
            onOpenAccounts = { showAccounts = true },
        )
    }
}

@Composable
private fun PlayerScreen(
    authState: AuthState,
    snapshot: PlayerSnapshot?,
    meter: MeterSnapshot,
    onOpenAccounts: () -> Unit,
) {
    val colors = MaterialTheme.colorScheme
    val track = snapshot?.track
    val isPlaying = snapshot?.playing == true
    val isLoading = snapshot?.loading == true
    val upcoming = remember(snapshot?.upcoming) { snapshot?.upcoming.orEmpty().take(15) }

    var dragging by remember { mutableStateOf(false) }
    var dragPosSec by remember { mutableFloatStateOf(0f) }
    var displayPosSec by remember { mutableFloatStateOf(0f) }

    val durationSec = maxOf(
        safeNonNegative(snapshot?.durationSec ?: 0f),
        safeNonNegative((track?.durationMs?.toFloat() ?: 0f) / 1000f),
    )

    LaunchedEffect(snapshot?.positionSec, track?.id, dragging) {
        if (!dragging) {
            displayPosSec = safeNonNegative(snapshot?.positionSec ?: 0f)
        }
    }

    LaunchedEffect(isPlaying, isLoading, dragging, durationSec, track?.id) {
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

    LaunchedEffect(isPlaying, isLoading) {
        if (isPlaying && !isLoading) {
            while (isActive) {
                PlayerRepository.pollMeter()
                delay(60L)
            }
        }
    }

    LazyColumn(
        modifier = Modifier
            .fillMaxSize()
            .background(colors.background)
            .systemBarsPadding(),
        contentPadding = PaddingValues(horizontal = 16.dp, vertical = 14.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        item(key = "header") {
            PlayerHeader(
                authState = authState,
                onOpenAccounts = onOpenAccounts,
            )
        }

        item(key = "sources") {
            SourceSelectorRow(
                authState = authState,
                activeSource = snapshot?.source,
            )
        }

        item(key = "track_card") {
            CurrentTrackCard(
                snapshot = snapshot,
                track = track,
                meter = meter,
                isPlaying = isPlaying,
                isLoading = isLoading,
                shownPositionSec = (if (dragging) dragPosSec else displayPosSec).coerceAtLeast(0f),
                durationSec = durationSec,
                onSeekChange = { value ->
                    dragging = true
                    dragPosSec = value
                },
                onSeekFinish = {
                    val target = dragPosSec
                    dragging = false
                    displayPosSec = target
                    PlayerRepository.seek(target)
                },
            )
        }

        item(key = "queue_header") {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(top = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Text(
                    text = stringResource(R.string.player_up_next),
                    color = colors.onBackground,
                    fontSize = 18.sp,
                    fontWeight = FontWeight.Bold,
                )
                if (upcoming.isNotEmpty()) {
                    Surface(
                        shape = RoundedCornerShape(999.dp),
                        color = colors.surfaceVariant,
                    ) {
                        Text(
                            text = upcoming.size.toString(),
                            modifier = Modifier.padding(horizontal = 10.dp, vertical = 3.dp),
                            color = colors.onSurfaceVariant,
                            fontSize = 12.sp,
                            fontWeight = FontWeight.SemiBold,
                        )
                    }
                }
            }
        }

        if (upcoming.isEmpty()) {
            item(key = "queue_empty") {
                Surface(
                    modifier = Modifier.fillMaxWidth(),
                    shape = RoundedCornerShape(16.dp),
                    color = colors.surface,
                    border = BorderStroke(1.dp, colors.outline),
                ) {
                    Text(
                        text = stringResource(R.string.player_queue_empty),
                        modifier = Modifier.padding(20.dp),
                        color = colors.onSurfaceVariant,
                        fontSize = 14.sp,
                        textAlign = TextAlign.Center,
                    )
                }
            }
        } else {
            itemsIndexed(
                items = upcoming,
                key = { index, item -> "${index}_${item.id}" },
            ) { index, item ->
                QueueTrackRow(
                    track = item,
                    onClick = { PlayerRepository.jumpQueue(index) },
                    onRemove = { PlayerRepository.removeQueue(index) },
                )
            }
        }

        item(key = "bottom_spacer") {
            Spacer(modifier = Modifier.height(12.dp))
        }
    }
}

@Composable
private fun PlayerHeader(
    authState: AuthState,
    onOpenAccounts: () -> Unit,
) {
    val colors = MaterialTheme.colorScheme
    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Text(
                text = stringResource(R.string.app_name),
                color = colors.onBackground,
                fontSize = 24.sp,
                fontWeight = FontWeight.Bold,
            )

            OutlinedButton(
                onClick = onOpenAccounts,
                shape = RoundedCornerShape(12.dp),
                border = BorderStroke(1.dp, colors.outline),
                contentPadding = PaddingValues(horizontal = 12.dp, vertical = 8.dp),
            ) {
                Icon(
                    imageVector = Icons.Rounded.ManageAccounts,
                    contentDescription = stringResource(R.string.player_cd_accounts),
                    tint = colors.onBackground,
                    modifier = Modifier.size(18.dp),
                )
                Spacer(modifier = Modifier.width(6.dp))
                Text(
                    text = stringResource(R.string.player_accounts),
                    color = colors.onBackground,
                    fontSize = 13.sp,
                    fontWeight = FontWeight.Medium,
                )
            }
        }

        Row(
            modifier = Modifier
                .fillMaxWidth()
                .horizontalScroll(rememberScrollState()),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            if (authState.yandexLoggedIn) {
                StatusChip(
                    dotColor = BrandYellow,
                    label = authState.yandexLogin.ifBlank { stringResource(R.string.player_chip_yandex) },
                    secondaryLabel = stringResource(
                        if (authState.hasPlus) R.string.player_plus_active else R.string.player_plus_inactive,
                    ),
                    highlight = authState.hasPlus,
                )
            }
            if (authState.vkLoggedIn) {
                StatusChip(
                    dotColor = VkBlue,
                    label = authState.vkName.ifBlank { stringResource(R.string.player_chip_vk) },
                    secondaryLabel = null,
                    highlight = false,
                )
            }
        }
    }
}

@Composable
private fun StatusChip(
    dotColor: Color,
    label: String,
    secondaryLabel: String?,
    highlight: Boolean,
) {
    val colors = MaterialTheme.colorScheme
    Surface(
        shape = RoundedCornerShape(999.dp),
        color = colors.surface,
        border = BorderStroke(1.dp, colors.outline),
    ) {
        Row(
            modifier = Modifier.padding(horizontal = 10.dp, vertical = 5.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            Box(
                modifier = Modifier
                    .size(8.dp)
                    .clip(CircleShape)
                    .background(dotColor),
            )
            Text(
                text = label,
                color = colors.onSurface,
                fontSize = 12.sp,
                fontWeight = FontWeight.Medium,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            if (secondaryLabel != null) {
                Text(
                    text = "· $secondaryLabel",
                    color = if (highlight) StatusGreen else colors.onSurfaceVariant,
                    fontSize = 11.sp,
                    fontWeight = FontWeight.SemiBold,
                )
            }
        }
    }
}

@Composable
private fun SourceSelectorRow(
    authState: AuthState,
    activeSource: SourceDto?,
) {
    Row(
        modifier = Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        SourceButton(
            label = stringResource(R.string.player_source_wave),
            icon = Icons.Rounded.Waves,
            selected = activeSource is SourceDto.Wave,
            enabled = authState.yandexLoggedIn,
            accent = BrandYellow,
            onAccent = BrandYellowOn,
            onClick = { PlayerRepository.startWave() },
            modifier = Modifier.weight(1f),
        )
        SourceButton(
            label = stringResource(R.string.player_source_vk_mix),
            icon = Icons.Rounded.GraphicEq,
            selected = activeSource is SourceDto.VkMix,
            enabled = authState.vkLoggedIn,
            accent = VkBlue,
            onAccent = Color.White,
            onClick = { PlayerRepository.startVkMix() },
            modifier = Modifier.weight(1f),
        )
        SourceButton(
            label = stringResource(R.string.player_source_mixed_wave),
            icon = Icons.Rounded.AutoAwesome,
            selected = activeSource is SourceDto.MixedWave,
            enabled = authState.yandexLoggedIn && authState.vkLoggedIn,
            accent = BrandYellow,
            onAccent = BrandYellowOn,
            onClick = { PlayerRepository.startMixedWave() },
            modifier = Modifier.weight(1f),
        )
    }
}

@Composable
private fun SourceButton(
    label: String,
    icon: ImageVector,
    selected: Boolean,
    enabled: Boolean,
    accent: Color,
    onAccent: Color,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = MaterialTheme.colorScheme
    val containerColor = when {
        selected -> accent
        enabled -> colors.surface
        else -> colors.surface.copy(alpha = 0.55f)
    }
    val contentColor = when {
        selected -> onAccent
        enabled -> colors.onSurface
        else -> colors.onSurfaceVariant.copy(alpha = 0.45f)
    }
    val borderColor = when {
        selected -> accent
        enabled -> colors.outline
        else -> colors.outline.copy(alpha = 0.5f)
    }

    Surface(
        modifier = modifier
            .height(58.dp)
            .clip(RoundedCornerShape(14.dp))
            .clickable(enabled = enabled, onClick = onClick),
        shape = RoundedCornerShape(14.dp),
        color = containerColor,
        border = BorderStroke(1.dp, borderColor),
    ) {
        Column(
            modifier = Modifier
                .fillMaxSize()
                .padding(horizontal = 6.dp, vertical = 6.dp),
            verticalArrangement = Arrangement.Center,
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Icon(
                imageVector = icon,
                contentDescription = null,
                tint = contentColor,
                modifier = Modifier.size(18.dp),
            )
            Spacer(modifier = Modifier.height(3.dp))
            Text(
                text = label,
                color = contentColor,
                fontSize = 11.sp,
                fontWeight = if (selected) FontWeight.Bold else FontWeight.Medium,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                textAlign = TextAlign.Center,
            )
        }
    }
}

@Composable
private fun CurrentTrackCard(
    snapshot: PlayerSnapshot?,
    track: TrackDto?,
    meter: MeterSnapshot,
    isPlaying: Boolean,
    isLoading: Boolean,
    shownPositionSec: Float,
    durationSec: Float,
    onSeekChange: (Float) -> Unit,
    onSeekFinish: () -> Unit,
) {
    val colors = MaterialTheme.colorScheme
    val status = snapshot?.status
    val errorText = when {
        !snapshot?.error.isNullOrBlank() -> snapshot?.error
        status is PlayerStatusDto.Failed -> status.message.ifBlank { stringResource(R.string.player_status_error) }
        else -> null
    }

    Surface(
        modifier = Modifier.fillMaxWidth(),
        shape = RoundedCornerShape(24.dp),
        color = colors.surface,
        border = BorderStroke(1.dp, colors.outline),
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(18.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            TrackCoverArt(
                coverUrl = track?.coverUrl,
                isVk = track?.isVk == true,
                modifier = Modifier
                    .widthIn(max = 240.dp)
                    .fillMaxWidth(0.76f)
                    .aspectRatio(1f)
                    .clip(RoundedCornerShape(18.dp)),
            )

            Column(
                modifier = Modifier.fillMaxWidth(),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                if (track != null) {
                    val displayTitle = if (track.version.isNotBlank()) {
                        "${track.title} (${track.version})"
                    } else {
                        track.title
                    }
                    Text(
                        text = displayTitle,
                        color = colors.onSurface,
                        fontSize = 20.sp,
                        fontWeight = FontWeight.Bold,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                        textAlign = TextAlign.Center,
                    )
                    Text(
                        text = track.artists,
                        color = colors.onSurfaceVariant,
                        fontSize = 14.sp,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        textAlign = TextAlign.Center,
                    )

                    Row(
                        modifier = Modifier.padding(top = 4.dp),
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        MetaPill(
                            text = stringResource(
                                if (track.isVk) R.string.player_source_badge_vk else R.string.player_source_badge_ya,
                            ),
                            accent = if (track.isVk) VkBlue else BrandYellow,
                            onAccent = if (track.isVk) Color.White else BrandYellowOn,
                        )
                        if (track.explicit) {
                            MetaPill(
                                text = stringResource(R.string.player_explicit_badge),
                                accent = colors.surfaceVariant,
                                onAccent = colors.onSurfaceVariant,
                            )
                        }
                        if (!snapshot?.format.isNullOrBlank()) {
                            MetaPill(
                                text = snapshot?.format.orEmpty(),
                                accent = colors.surfaceVariant,
                                onAccent = colors.onSurfaceVariant,
                            )
                        }
                    }
                } else {
                    Text(
                        text = stringResource(R.string.player_nothing_playing),
                        color = colors.onSurface,
                        fontSize = 19.sp,
                        fontWeight = FontWeight.SemiBold,
                    )
                    Text(
                        text = stringResource(R.string.player_choose_source),
                        color = colors.onSurfaceVariant,
                        fontSize = 13.sp,
                        textAlign = TextAlign.Center,
                    )
                }
            }

            if (status is PlayerStatusDto.Connecting || isLoading) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.Center,
                ) {
                    CircularProgressIndicator(
                        modifier = Modifier.size(14.dp),
                        strokeWidth = 2.dp,
                        color = BrandYellow,
                    )
                    Spacer(modifier = Modifier.width(8.dp))
                    Text(
                        text = stringResource(
                            if (isLoading) R.string.player_status_loading else R.string.player_status_connecting,
                        ),
                        color = colors.onSurfaceVariant,
                        fontSize = 12.sp,
                    )
                }
            }

            if (errorText != null) {
                Surface(
                    modifier = Modifier.fillMaxWidth(),
                    shape = RoundedCornerShape(12.dp),
                    color = colors.error.copy(alpha = 0.12f),
                    border = BorderStroke(1.dp, colors.error.copy(alpha = 0.45f)),
                ) {
                    Row(
                        modifier = Modifier.padding(horizontal = 12.dp, vertical = 8.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Icon(
                            imageVector = Icons.Rounded.ErrorOutline,
                            contentDescription = null,
                            tint = colors.error,
                            modifier = Modifier.size(16.dp),
                        )
                        Spacer(modifier = Modifier.width(8.dp))
                        Text(
                            text = errorText,
                            color = colors.error,
                            fontSize = 12.sp,
                            maxLines = 3,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
            }

            // Позиция воспроизведения
            Column(modifier = Modifier.fillMaxWidth()) {
                val sliderMax = maxOf(durationSec, 1f)
                Slider(
                    value = shownPositionSec.coerceIn(0f, sliderMax),
                    onValueChange = onSeekChange,
                    onValueChangeFinished = onSeekFinish,
                    valueRange = 0f..sliderMax,
                    enabled = track != null && durationSec > 0f,
                    colors = SliderDefaults.colors(
                        thumbColor = BrandYellow,
                        activeTrackColor = BrandYellow,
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
                        text = formatSeconds(shownPositionSec),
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

            // Живой AudioMeter
            AudioMeterStrip(
                meter = meter,
                active = isPlaying && !isLoading,
            )

            // Основные контролы
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceEvenly,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                val disliked = snapshot?.disliked == true
                IconButton(
                    onClick = { PlayerRepository.toggleDislike() },
                    enabled = track != null,
                ) {
                    Icon(
                        imageVector = if (disliked) Icons.Rounded.ThumbDown else Icons.Rounded.ThumbDownOffAlt,
                        contentDescription = stringResource(R.string.player_cd_dislike),
                        tint = if (disliked) colors.error else colors.onSurfaceVariant,
                        modifier = Modifier.size(24.dp),
                    )
                }

                IconButton(
                    onClick = { PlayerRepository.prev() },
                    enabled = track != null,
                    modifier = Modifier.size(48.dp),
                ) {
                    Icon(
                        imageVector = Icons.Rounded.SkipPrevious,
                        contentDescription = stringResource(R.string.player_cd_prev),
                        tint = if (track != null) colors.onSurface else colors.onSurfaceVariant.copy(alpha = 0.4f),
                        modifier = Modifier.size(34.dp),
                    )
                }

                FilledIconButton(
                    onClick = { PlayerRepository.playPause() },
                    modifier = Modifier.size(64.dp),
                    shape = CircleShape,
                    colors = IconButtonDefaults.filledIconButtonColors(
                        containerColor = BrandYellow,
                        contentColor = BrandYellowOn,
                    ),
                ) {
                    if (isLoading) {
                        CircularProgressIndicator(
                            modifier = Modifier.size(26.dp),
                            strokeWidth = 3.dp,
                            color = BrandYellowOn,
                        )
                    } else {
                        Icon(
                            imageVector = if (isPlaying) Icons.Rounded.Pause else Icons.Rounded.PlayArrow,
                            contentDescription = stringResource(
                                if (isPlaying) R.string.player_cd_pause else R.string.player_cd_play,
                            ),
                            modifier = Modifier.size(34.dp),
                        )
                    }
                }

                IconButton(
                    onClick = { PlayerRepository.next() },
                    enabled = track != null,
                    modifier = Modifier.size(48.dp),
                ) {
                    Icon(
                        imageVector = Icons.Rounded.SkipNext,
                        contentDescription = stringResource(R.string.player_cd_next),
                        tint = if (track != null) colors.onSurface else colors.onSurfaceVariant.copy(alpha = 0.4f),
                        modifier = Modifier.size(34.dp),
                    )
                }

                val liked = snapshot?.liked == true
                IconButton(
                    onClick = { PlayerRepository.toggleLike() },
                    enabled = track != null,
                ) {
                    Icon(
                        imageVector = if (liked) Icons.Rounded.Favorite else Icons.Rounded.FavoriteBorder,
                        contentDescription = stringResource(R.string.player_cd_like),
                        tint = if (liked) BrandYellow else colors.onSurfaceVariant,
                        modifier = Modifier.size(24.dp),
                    )
                }
            }

            // Шаффл и повтор
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.Center,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                val shuffle = snapshot?.shuffle == true
                val repeat = snapshot?.repeat ?: RepeatDto.OFF

                IconButton(
                    onClick = { PlayerRepository.setShuffle(!shuffle) },
                ) {
                    Icon(
                        imageVector = Icons.Rounded.Shuffle,
                        contentDescription = stringResource(R.string.player_cd_shuffle),
                        tint = if (shuffle) BrandYellow else colors.onSurfaceVariant,
                        modifier = Modifier.size(22.dp),
                    )
                }

                Spacer(modifier = Modifier.width(24.dp))

                Row(
                    modifier = Modifier
                        .clip(RoundedCornerShape(999.dp))
                        .clickable {
                            val next = when (repeat) {
                                RepeatDto.OFF -> RepeatDto.ALL
                                RepeatDto.ALL -> RepeatDto.ONE
                                RepeatDto.ONE -> RepeatDto.OFF
                            }
                            PlayerRepository.setRepeat(next)
                        }
                        .padding(horizontal = 12.dp, vertical = 6.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    Icon(
                        imageVector = if (repeat == RepeatDto.ONE) Icons.Rounded.RepeatOne else Icons.Rounded.Repeat,
                        contentDescription = stringResource(R.string.player_cd_repeat),
                        tint = if (repeat != RepeatDto.OFF) BrandYellow else colors.onSurfaceVariant,
                        modifier = Modifier.size(22.dp),
                    )
                    Text(
                        text = stringResource(
                            when (repeat) {
                                RepeatDto.OFF -> R.string.player_repeat_off
                                RepeatDto.ALL -> R.string.player_repeat_all
                                RepeatDto.ONE -> R.string.player_repeat_one
                            },
                        ),
                        color = if (repeat != RepeatDto.OFF) BrandYellow else colors.onSurfaceVariant,
                        fontSize = 12.sp,
                        fontWeight = FontWeight.Medium,
                    )
                }
            }
        }
    }
}

@Composable
private fun AudioMeterStrip(
    meter: MeterSnapshot,
    active: Boolean,
) {
    val colors = MaterialTheme.colorScheme
    val energy by animateFloatAsState(
        targetValue = if (active) safeFraction(meter.energy) else 0f,
        animationSpec = tween(durationMillis = 70),
        label = "meterEnergy",
    )
    val bass by animateFloatAsState(
        targetValue = if (active) safeFraction(meter.bass) else 0f,
        animationSpec = tween(durationMillis = 70),
        label = "meterBass",
    )
    val beat by animateFloatAsState(
        targetValue = if (active) safeFraction(meter.beat) else 0f,
        animationSpec = tween(durationMillis = 70),
        label = "meterBeat",
    )

    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(horizontal = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Box(
            modifier = Modifier
                .size(8.dp)
                .clip(CircleShape)
                .background(BrandYellow.copy(alpha = 0.25f + beat * 0.75f)),
        )
        Column(
            modifier = Modifier.weight(1f),
            verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            MeterBar(
                label = stringResource(R.string.player_meter_energy),
                value = energy,
                brush = Brush.horizontalGradient(listOf(BrandYellow, Color(0xFFFF8C42))),
                trackColor = colors.surfaceVariant,
            )
            MeterBar(
                label = stringResource(R.string.player_meter_bass),
                value = bass,
                brush = Brush.horizontalGradient(listOf(VkBlue, Color(0xFF4CC9F0))),
                trackColor = colors.surfaceVariant,
            )
        }
    }
}

@Composable
private fun MeterBar(
    label: String,
    value: Float,
    brush: Brush,
    trackColor: Color,
) {
    val colors = MaterialTheme.colorScheme
    Row(
        modifier = Modifier.fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Text(
            text = label,
            color = colors.onSurfaceVariant,
            fontSize = 10.sp,
            modifier = Modifier.width(48.dp),
            maxLines = 1,
        )
        Box(
            modifier = Modifier
                .weight(1f)
                .height(6.dp)
                .clip(RoundedCornerShape(999.dp))
                .background(trackColor),
        ) {
            Box(
                modifier = Modifier
                    .fillMaxHeight()
                    .fillMaxWidth(value)
                    .clip(RoundedCornerShape(999.dp))
                    .background(brush),
            )
        }
    }
}

@Composable
private fun TrackCoverArt(
    coverUrl: String?,
    isVk: Boolean,
    modifier: Modifier = Modifier,
) {
    val safeUrl = coverUrl?.takeIf {
        it.startsWith("https://", ignoreCase = true) || it.startsWith("http://", ignoreCase = true)
    }
    val gradientColors = if (isVk) {
        listOf(Color(0xFF1E3A8A), Color(0xFF2756FF), Color(0xFF0F172A))
    } else {
        listOf(Color(0xFF3B2F0B), Color(0xFF8C6B15), Color(0xFF17171C))
    }

    Box(
        modifier = modifier.background(Brush.linearGradient(gradientColors)),
        contentAlignment = Alignment.Center,
    ) {
        Icon(
            imageVector = Icons.Rounded.MusicNote,
            contentDescription = null,
            tint = Color.White.copy(alpha = 0.65f),
            modifier = Modifier.size(40.dp),
        )
        if (safeUrl != null) {
            AsyncImage(
                model = safeUrl,
                contentDescription = stringResource(R.string.player_cd_cover),
                contentScale = ContentScale.Crop,
                modifier = Modifier.fillMaxSize(),
            )
        }
    }
}

@Composable
private fun MetaPill(
    text: String,
    accent: Color,
    onAccent: Color,
) {
    Surface(
        shape = RoundedCornerShape(6.dp),
        color = accent,
    ) {
        Text(
            text = text,
            modifier = Modifier.padding(horizontal = 7.dp, vertical = 2.dp),
            color = onAccent,
            fontSize = 10.sp,
            fontWeight = FontWeight.Bold,
        )
    }
}

@Composable
private fun QueueTrackRow(
    track: TrackDto,
    onClick: () -> Unit,
    onRemove: () -> Unit,
) {
    val colors = MaterialTheme.colorScheme
    Surface(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(14.dp))
            .clickable(onClick = onClick),
        shape = RoundedCornerShape(14.dp),
        color = colors.surface,
        border = BorderStroke(1.dp, colors.outline),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(start = 10.dp, top = 8.dp, bottom = 8.dp, end = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            TrackCoverArt(
                coverUrl = track.coverUrl,
                isVk = track.isVk,
                modifier = Modifier
                    .size(46.dp)
                    .clip(RoundedCornerShape(10.dp)),
            )
            Spacer(modifier = Modifier.width(12.dp))
            Column(
                modifier = Modifier.weight(1f),
                verticalArrangement = Arrangement.spacedBy(2.dp),
            ) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    Text(
                        text = if (track.version.isNotBlank()) {
                            "${track.title} (${track.version})"
                        } else {
                            track.title
                        },
                        color = colors.onSurface,
                        fontSize = 14.sp,
                        fontWeight = FontWeight.Medium,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f, fill = false),
                    )
                    if (track.isVk) {
                        MetaPill(
                            text = stringResource(R.string.player_source_badge_vk),
                            accent = VkBlue,
                            onAccent = Color.White,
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
            Spacer(modifier = Modifier.width(8.dp))
            Text(
                text = formatSeconds(track.durationMs.toFloat() / 1000f),
                color = colors.onSurfaceVariant,
                fontSize = 11.sp,
                fontFamily = FontFamily.Monospace,
            )
            IconButton(onClick = onRemove) {
                Icon(
                    imageVector = Icons.Rounded.Close,
                    contentDescription = stringResource(R.string.player_cd_remove_queue),
                    tint = colors.onSurfaceVariant,
                    modifier = Modifier.size(18.dp),
                )
            }
        }
    }
}

@Composable
private fun BootstrapErrorScreen(error: String) {
    val colors = MaterialTheme.colorScheme
    Column(
        modifier = Modifier
            .fillMaxSize()
            .systemBarsPadding()
            .padding(24.dp),
        verticalArrangement = Arrangement.Center,
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Icon(
            imageVector = Icons.Rounded.ErrorOutline,
            contentDescription = null,
            tint = colors.error,
            modifier = Modifier.size(40.dp),
        )
        Spacer(modifier = Modifier.height(12.dp))
        Text(
            text = stringResource(R.string.diag_status_error),
            color = colors.onBackground,
            fontSize = 20.sp,
            fontWeight = FontWeight.Bold,
        )
        Spacer(modifier = Modifier.height(12.dp))
        Surface(
            modifier = Modifier.fillMaxWidth(),
            shape = RoundedCornerShape(14.dp),
            color = colors.surface,
            border = BorderStroke(1.dp, colors.error.copy(alpha = 0.45f)),
        ) {
            Text(
                text = error,
                modifier = Modifier.padding(14.dp),
                color = colors.error,
                fontSize = 13.sp,
                fontFamily = FontFamily.Monospace,
            )
        }
    }
}

private fun safeFraction(value: Float): Float {
    return if (value.isFinite()) value.coerceIn(0f, 1f) else 0f
}

private fun safeNonNegative(value: Float): Float {
    return if (value.isFinite()) value.coerceAtLeast(0f) else 0f
}

private fun formatSeconds(seconds: Float): String {
    val total = safeNonNegative(seconds).toInt()
    val h = total / 3600
    val m = (total % 3600) / 60
    val s = total % 60
    return if (h > 0) {
        String.format(Locale.US, "%d:%02d:%02d", h, m, s)
    } else {
        String.format(Locale.US, "%d:%02d", m, s)
    }
}
