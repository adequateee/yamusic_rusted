package io.github.adequateee.yamusicrusted.ui.wave

import android.os.SystemClock
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.AutoAwesome
import androidx.compose.material.icons.rounded.CastConnected
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material.icons.rounded.FavoriteBorder
import androidx.compose.material.icons.rounded.GraphicEq
import androidx.compose.material.icons.rounded.ManageAccounts
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.Person
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material.icons.rounded.SkipNext
import androidx.compose.material.icons.rounded.ThumbDown
import androidx.compose.material.icons.rounded.ThumbDownOffAlt
import androidx.compose.material.icons.rounded.Tune
import androidx.compose.material.icons.rounded.Waves
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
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
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import coil3.compose.SubcomposeAsyncImage
import io.github.adequateee.yamusicrusted.core.CatalogRepository
import io.github.adequateee.yamusicrusted.core.PlayerRepository
import io.github.adequateee.yamusicrusted.ui.components.CompactBadge
import io.github.adequateee.yamusicrusted.ui.components.CoverArt
import io.github.adequateee.yamusicrusted.ui.components.displayTitle
import io.github.adequateee.yamusicrusted.ui.components.rgbToColor
import io.github.adequateee.yamusicrusted.ui.player.DevicesSheet
import io.github.adequateee.yamusicrusted.ui.theme.WaveBackground
import io.github.adequateee.yamusicrusted.ui.theme.WavePaletteKind
import io.github.adequateee.yamusicrusted.ui.theme.YaMusicColors
import java.util.Locale
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import uniffi.yamusic.AuthState
import uniffi.yamusic.SourceDto
import uniffi.yamusic.TrackDto
import uniffi.yamusic.WaveSettingGroupDto
import uniffi.yamusic.WheelItemDto

private const val YANDEX_WAVE_STATION = "user:onyourwave"
private const val METER_POLL_MS = 60L

@Composable
fun WaveScreen(
    onOpenAccounts: () -> Unit,
    onOpenSearch: () -> Unit,
    onOpenPlayer: () -> Unit,
    onOpenTarget: (String) -> Unit,
    modifier: Modifier = Modifier,
) {
    val isRu = remember { Locale.getDefault().language == "ru" }
    val scope = rememberCoroutineScope()

    val snapshot by PlayerRepository.snapshot.collectAsStateWithLifecycle()
    val remoteState by PlayerRepository.remoteState.collectAsStateWithLifecycle()
    val authState by PlayerRepository.authState.collectAsStateWithLifecycle()
    val meter by PlayerRepository.meter.collectAsStateWithLifecycle()

    val isControllingRemote = PlayerRepository.isControllingRemote(snapshot, remoteState)
    val track = if (isControllingRemote) remoteState.track else snapshot?.track
    val source = snapshot?.source
    val isPlaying = if (isControllingRemote) remoteState.playing else (snapshot?.playing == true)
    val isLoading = !isControllingRemote && (snapshot?.loading == true)

    val rawPosSec = if (isControllingRemote) {
        val elapsed = if (remoteState.playing && remoteState.updatedAtMs > 0uL) {
            ((System.currentTimeMillis() - remoteState.updatedAtMs.toLong()).coerceAtLeast(0L)) / 1000f
        } else {
            0f
        }
        remoteState.positionSec + elapsed
    } else {
        snapshot?.positionSec ?: 0f
    }
    val rawDurSec = if (isControllingRemote) remoteState.durationSec else (snapshot?.durationSec ?: 0f)
    val safeDurSec = maxOf(
        if (rawDurSec.isFinite()) rawDurSec.coerceAtLeast(0f) else 0f,
        ((track?.durationMs ?: 0uL).toDouble() / 1000.0).toFloat().coerceAtLeast(0f),
    )

    var displayPosSec by remember(track?.id) {
        mutableFloatStateOf(if (rawPosSec.isFinite()) rawPosSec.coerceAtLeast(0f) else 0f)
    }
    LaunchedEffect(rawPosSec, track?.id) {
        if (rawPosSec.isFinite()) {
            displayPosSec = rawPosSec.coerceAtLeast(0f)
        }
    }
    LaunchedEffect(isPlaying, isLoading, safeDurSec, track?.id) {
        if (isPlaying && !isLoading) {
            var lastTickMs = SystemClock.elapsedRealtime()
            while (isActive) {
                delay(250L)
                val now = SystemClock.elapsedRealtime()
                val delta = (now - lastTickMs) / 1000f
                lastTickMs = now
                val next = displayPosSec + delta
                displayPosSec = if (safeDurSec > 0f) next.coerceAtMost(safeDurSec) else next
            }
        }
    }
    val progress = if (safeDurSec > 0f) (displayPosSec / safeDurSec).coerceIn(0f, 1f) else 0f

    var wheelItems by remember { mutableStateOf<List<WheelItemDto>>(emptyList()) }
    var wheelLoading by remember { mutableStateOf(false) }

    var activeSeeds by remember { mutableStateOf<List<String>>(emptyList()) }

    var showSettingsSheet by remember { mutableStateOf(false) }
    var showDevicesSheet by remember { mutableStateOf(false) }
    var settingGroups by remember { mutableStateOf<List<WaveSettingGroupDto>>(emptyList()) }
    var settingsLoading by remember { mutableStateOf(false) }
    var settingsError by remember { mutableStateOf<String?>(null) }

    val sourceKey = remember(source) {
        when (source) {
            is SourceDto.Seed -> "seed:${source.station}"
            is SourceDto.VkMix -> "vkmix"
            is SourceDto.MixedWave -> "mixed"
            is SourceDto.List -> "list:${source.kind}:${source.id}"
            else -> "wave"
        }
    }

    fun loadWheel(forceRefresh: Boolean = false) {
        if (!authState.yandexLoggedIn) {
            wheelItems = emptyList()
            wheelLoading = false
            return
        }
        scope.launch {
            wheelLoading = true
            try {
                val seeds = try {
                    CatalogRepository.getActiveWaveSeeds()
                } catch (e: CancellationException) {
                    throw e
                } catch (_: Throwable) {
                    emptyList()
                }
                activeSeeds = seeds
                wheelItems = CatalogRepository.getWaveWheel(
                    seeds = seeds,
                    forceRefresh = forceRefresh,
                )
            } catch (e: CancellationException) {
                throw e
            } catch (_: Throwable) {
                // Keep previous wheel items on transient failure.
            } finally {
                wheelLoading = false
            }
        }
    }

    fun loadWaveSettings(forceRefresh: Boolean = false) {
        scope.launch {
            settingsLoading = true
            settingsError = null
            try {
                activeSeeds = try {
                    CatalogRepository.getActiveWaveSeeds()
                } catch (e: CancellationException) {
                    throw e
                } catch (_: Throwable) {
                    activeSeeds
                }
                settingGroups = CatalogRepository.getWaveSettings(forceRefresh = forceRefresh)
            } catch (e: CancellationException) {
                throw e
            } catch (t: Throwable) {
                settingsError = t.message
            } finally {
                settingsLoading = false
            }
        }
    }

    LaunchedEffect(authState.yandexLoggedIn, sourceKey) {
        if (authState.yandexLoggedIn) {
            loadWheel(forceRefresh = false)
        } else {
            wheelItems = emptyList()
            activeSeeds = emptyList()
        }
    }

    LaunchedEffect(isPlaying, isLoading, isControllingRemote) {
        if (isPlaying && !isLoading && !isControllingRemote) {
            while (isActive) {
                PlayerRepository.pollMeter()
                delay(METER_POLL_MS)
            }
        }
    }

    val paletteKind = when (source) {
        is SourceDto.VkMix -> WavePaletteKind.VkMix
        is SourceDto.MixedWave -> WavePaletteKind.MixedWave
        else -> WavePaletteKind.YandexWave
    }

    val hasActiveCustomSeed = (source is SourceDto.Seed) || activeSeeds.any { it != YANDEX_WAVE_STATION }
    val chipLabel = when {
        source is SourceDto.Seed && source.title.isNotBlank() -> source.title
        source is SourceDto.VkMix -> if (isRu) "VK Микс" else "VK Mix"
        source is SourceDto.MixedWave -> if (isRu) "Микс волн" else "Mixed Wave"
        hasActiveCustomSeed -> if (isRu) "Настроена" else "Tuned"
        else -> if (isRu) "Моя волна" else "My Wave"
    }

    val heroTitle = when {
        track != null && track.artists.isNotBlank() -> track.artists.uppercase(Locale.getDefault())
        source is SourceDto.Seed && source.title.isNotBlank() -> source.title
        source is SourceDto.VkMix -> if (isRu) "VK МИКС" else "VK MIX"
        source is SourceDto.MixedWave -> if (isRu) "МИКС ВОЛН" else "MIXED WAVE"
        else -> if (isRu) "МОЯ ВОЛНА" else "MY WAVE"
    }

    Box(
        modifier = modifier
            .fillMaxSize()
            .background(Color.Black),
    ) {
        WaveBackground(
            playing = isPlaying && !isLoading && !isControllingRemote,
            energy = meter.energy,
            bass = meter.bass,
            paletteKind = paletteKind,
            trackColorRgb = track?.colorRgb,
            moodHue = track?.moodHue,
            modifier = Modifier.fillMaxSize(),
        )

        Column(
            modifier = Modifier
                .fillMaxSize()
                .statusBarsPadding()
                .padding(bottom = 6.dp),
        ) {
            WaveTopBar(
                authState = authState,
                chipLabel = chipLabel,
                hasReset = hasActiveCustomSeed && authState.yandexLoggedIn,
                activeSource = source,
                isControllingRemote = isControllingRemote,
                isRu = isRu,
                onOpenSettings = {
                    showSettingsSheet = true
                    if (settingGroups.isEmpty() || settingsError != null) {
                        loadWaveSettings(forceRefresh = false)
                    }
                },
                onResetWave = {
                    activeSeeds = emptyList()
                    CatalogRepository.tuneWave(emptyList())
                    loadWheel(forceRefresh = true)
                },
                onSelectWave = { PlayerRepository.startWave() },
                onSelectVkMix = { PlayerRepository.startVkMix() },
                onSelectMixed = { PlayerRepository.startMixedWave() },
                onOpenSearch = onOpenSearch,
                onOpenAccountsOrDevices = {
                    if (isControllingRemote) {
                        showDevicesSheet = true
                    } else {
                        onOpenAccounts()
                    }
                },
            )

            if (isControllingRemote) {
                Row(
                    modifier = Modifier
                        .align(Alignment.CenterHorizontally)
                        .clip(RoundedCornerShape(999.dp))
                        .background(Color.Black.copy(alpha = 0.36f))
                        .clickable { showDevicesSheet = true }
                        .padding(horizontal = 12.dp, vertical = 4.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(5.dp),
                ) {
                    Icon(
                        imageVector = Icons.Rounded.CastConnected,
                        contentDescription = null,
                        tint = YaMusicColors.YandexYellow,
                        modifier = Modifier.size(13.dp),
                    )
                    Text(
                        text = if (isRu) {
                            "играет на ${remoteState.deviceTitle}"
                        } else {
                            "playing on ${remoteState.deviceTitle}"
                        },
                        color = YaMusicColors.YandexYellow,
                        fontSize = 11.sp,
                        fontWeight = FontWeight.SemiBold,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }

            // Central Hero Stage: Artist Title + Cutout/Cover + Triple Translucent Bar
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .weight(1f)
                    .padding(horizontal = 20.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.Center,
            ) {
                Text(
                    text = heroTitle,
                    color = Color.White,
                    fontSize = 29.sp,
                    fontWeight = FontWeight.Black,
                    letterSpacing = 0.4.sp,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                    textAlign = TextAlign.Center,
                    lineHeight = 32.sp,
                )

                Spacer(modifier = Modifier.height(10.dp))

                HeroVisualStage(
                    track = track,
                    bass = if (isPlaying && !isLoading && !isControllingRemote) meter.bass else 0f,
                    onClick = {
                        if (track != null) {
                            onOpenPlayer()
                        } else if (authState.yandexLoggedIn) {
                            PlayerRepository.startWave()
                        } else if (authState.vkLoggedIn) {
                            PlayerRepository.startVkMix()
                        } else {
                            onOpenAccounts()
                        }
                    },
                )

                Spacer(modifier = Modifier.height(18.dp))

                // Triple Translucent Control Bar: [Play/Pause] [Track Pill w/ Progress] [Like]
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Box(
                        modifier = Modifier
                            .size(58.dp)
                            .clip(CircleShape)
                            .background(Color.White.copy(alpha = 0.14f))
                            .clickable {
                                if (track != null) {
                                    PlayerRepository.playPauseSmart()
                                } else {
                                    when {
                                        authState.yandexLoggedIn -> PlayerRepository.startWave()
                                        authState.vkLoggedIn -> PlayerRepository.startVkMix()
                                        else -> onOpenAccounts()
                                    }
                                }
                            },
                        contentAlignment = Alignment.Center,
                    ) {
                        if (isLoading) {
                            CircularProgressIndicator(
                                modifier = Modifier.size(24.dp),
                                color = Color.White,
                                strokeWidth = 2.5.dp,
                            )
                        } else {
                            Icon(
                                imageVector = if (isPlaying) Icons.Rounded.Pause else Icons.Rounded.PlayArrow,
                                contentDescription = if (isRu) "Воспроизведение" else "Play or pause",
                                tint = Color.White,
                                modifier = Modifier.size(30.dp),
                            )
                        }
                    }

                    // Center Track-Title Pill with embedded progress fill
                    Box(
                        modifier = Modifier
                            .weight(1f)
                            .height(58.dp)
                            .clip(RoundedCornerShape(999.dp))
                            .background(Color.White.copy(alpha = 0.12f))
                            .clickable(enabled = track != null, onClick = onOpenPlayer),
                    ) {
                        if (progress > 0f && track != null) {
                            Box(
                                modifier = Modifier
                                    .fillMaxHeight()
                                    .fillMaxWidth(progress)
                                    .background(Color.White.copy(alpha = 0.14f)),
                            )
                        }
                        Row(
                            modifier = Modifier
                                .fillMaxSize()
                                .padding(horizontal = 18.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.Center,
                        ) {
                            Text(
                                text = track?.displayTitle()?.uppercase(Locale.getDefault())
                                    ?: if (isRu) "ЗАПУСТИТЬ ПОТОК" else "START STREAM",
                                color = Color.White,
                                fontSize = 14.sp,
                                fontWeight = FontWeight.Bold,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                                modifier = Modifier.weight(1f, fill = false),
                            )
                            if (track?.explicit == true) {
                                Spacer(modifier = Modifier.width(6.dp))
                                CompactBadge(
                                    text = "E",
                                    backgroundColor = Color.White.copy(alpha = 0.2f),
                                    contentColor = Color.White,
                                )
                            }
                        }
                    }

                    // Right circular action: Like (local) or Devices (remote)
                    Box(
                        modifier = Modifier
                            .size(58.dp)
                            .clip(CircleShape)
                            .background(Color.White.copy(alpha = 0.14f))
                            .clickable {
                                if (isControllingRemote) {
                                    showDevicesSheet = true
                                } else if (track != null) {
                                    PlayerRepository.toggleLike()
                                }
                            },
                        contentAlignment = Alignment.Center,
                    ) {
                        if (isControllingRemote) {
                            Icon(
                                imageVector = Icons.Rounded.CastConnected,
                                contentDescription = if (isRu) "Устройства" else "Devices",
                                tint = YaMusicColors.YandexYellow,
                                modifier = Modifier.size(24.dp),
                            )
                        } else {
                            val liked = snapshot?.liked == true
                            Icon(
                                imageVector = if (liked) Icons.Rounded.Favorite else Icons.Rounded.FavoriteBorder,
                                contentDescription = if (isRu) "Нравится" else "Like",
                                tint = if (liked) YaMusicColors.HeartRed else Color.White,
                                modifier = Modifier.size(26.dp),
                            )
                        }
                    }
                }

                // Compact secondary row: Dislike / Next / VK Mix quick switch
                Row(
                    modifier = Modifier.padding(top = 8.dp),
                    horizontalArrangement = Arrangement.spacedBy(18.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    if (!isControllingRemote && track != null) {
                        IconButton(
                            onClick = { PlayerRepository.toggleDislike() },
                            modifier = Modifier.size(36.dp),
                        ) {
                            val disliked = snapshot?.disliked == true
                            Icon(
                                imageVector = if (disliked) Icons.Rounded.ThumbDown else Icons.Rounded.ThumbDownOffAlt,
                                contentDescription = if (isRu) "Не нравится" else "Dislike",
                                tint = if (disliked) YaMusicColors.ErrorRed else Color.White.copy(alpha = 0.62f),
                                modifier = Modifier.size(19.dp),
                            )
                        }
                    }
                    if (track != null) {
                        IconButton(
                            onClick = { PlayerRepository.nextSmart() },
                            modifier = Modifier.size(36.dp),
                        ) {
                            Icon(
                                imageVector = Icons.Rounded.SkipNext,
                                contentDescription = if (isRu) "Дальше" else "Next",
                                tint = Color.White.copy(alpha = 0.72f),
                                modifier = Modifier.size(23.dp),
                            )
                        }
                    }
                    if (authState.vkLoggedIn && authState.yandexLoggedIn) {
                        CompactSourceToggle(
                            activeSource = source,
                            isRu = isRu,
                            onSelectWave = { PlayerRepository.startWave() },
                            onSelectVkMix = { PlayerRepository.startVkMix() },
                            onSelectMixed = { PlayerRepository.startMixedWave() },
                        )
                    }
                }
            }

            // Frameless Wave Wheel directly on OLED #000000 (no header text or refresh button clutter)
            if (authState.yandexLoggedIn && (wheelItems.isNotEmpty() || wheelLoading)) {
                WaveWheelStrip(
                    items = wheelItems,
                    loading = wheelLoading,
                    onSelectItem = { item ->
                        handleWheelItemClick(item) { newSeeds ->
                            activeSeeds = newSeeds
                            loadWheel(forceRefresh = true)
                        }
                    },
                )
            }
        }
    }

    if (showSettingsSheet) {
        WaveSettingsSheet(
            groups = settingGroups,
            activeSeeds = activeSeeds,
            loading = settingsLoading,
            error = settingsError,
            onRetry = { loadWaveSettings(forceRefresh = true) },
            onApply = { selectedSeeds ->
                showSettingsSheet = false
                activeSeeds = selectedSeeds
                CatalogRepository.tuneWave(selectedSeeds)
                loadWheel(forceRefresh = true)
            },
            onReset = {
                showSettingsSheet = false
                activeSeeds = emptyList()
                CatalogRepository.tuneWave(emptyList())
                loadWheel(forceRefresh = true)
            },
            onDismiss = { showSettingsSheet = false },
        )
    }

    if (showDevicesSheet) {
        DevicesSheet(onDismiss = { showDevicesSheet = false })
    }
}

@Composable
private fun WaveTopBar(
    authState: AuthState,
    chipLabel: String,
    hasReset: Boolean,
    activeSource: SourceDto?,
    isControllingRemote: Boolean,
    isRu: Boolean,
    onOpenSettings: () -> Unit,
    onResetWave: () -> Unit,
    onSelectWave: () -> Unit,
    onSelectVkMix: () -> Unit,
    onSelectMixed: () -> Unit,
    onOpenSearch: () -> Unit,
    onOpenAccountsOrDevices: () -> Unit,
) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(horizontal = 12.dp, vertical = 6.dp),
        horizontalArrangement = Arrangement.SpaceBetween,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(2.dp),
        ) {
            IconButton(onClick = onOpenAccountsOrDevices) {
                Icon(
                    imageVector = if (isControllingRemote) Icons.Rounded.CastConnected else Icons.Rounded.ManageAccounts,
                    contentDescription = if (isRu) "Аккаунты и устройства" else "Accounts and devices",
                    tint = if (isControllingRemote) YaMusicColors.YandexYellow else Color.White.copy(alpha = 0.92f),
                    modifier = Modifier.size(23.dp),
                )
            }
            if (authState.yandexLoggedIn && !hasReset && activeSource !is SourceDto.VkMix && activeSource !is SourceDto.MixedWave) {
                IconButton(onClick = onOpenSettings) {
                    Icon(
                        imageVector = Icons.Rounded.Tune,
                        contentDescription = if (isRu) "Настройка волны" else "Tune wave",
                        tint = Color.White.copy(alpha = 0.88f),
                        modifier = Modifier.size(21.dp),
                    )
                }
            }
        }

        if (authState.yandexLoggedIn) {
            Row(
                modifier = Modifier
                    .weight(1f, fill = false)
                    .padding(horizontal = 6.dp)
                    .clip(RoundedCornerShape(999.dp))
                    .background(Color.Black.copy(alpha = 0.34f))
                    .clickable(onClick = onOpenSettings)
                    .padding(start = 14.dp, end = if (hasReset) 6.dp else 14.dp, top = 7.dp, bottom = 7.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Text(
                    text = chipLabel,
                    color = if (hasReset) YaMusicColors.YandexYellow else Color.White,
                    fontSize = 13.sp,
                    fontWeight = FontWeight.Bold,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f, fill = false),
                )
                if (hasReset) {
                    Box(
                        modifier = Modifier
                            .size(24.dp)
                            .clip(CircleShape)
                            .background(YaMusicColors.YandexYellow)
                            .clickable(onClick = onResetWave),
                        contentAlignment = Alignment.Center,
                    ) {
                        Icon(
                            imageVector = Icons.Rounded.Close,
                            contentDescription = if (isRu) "Сбросить" else "Reset",
                            tint = Color(0xFF141414),
                            modifier = Modifier.size(15.dp),
                        )
                    }
                }
            }
        } else if (authState.vkLoggedIn) {
            CompactSourceToggle(
                activeSource = activeSource,
                isRu = isRu,
                onSelectWave = onSelectWave,
                onSelectVkMix = onSelectVkMix,
                onSelectMixed = onSelectMixed,
            )
        } else {
            Spacer(modifier = Modifier.width(8.dp))
        }

        IconButton(onClick = onOpenSearch) {
            Icon(
                imageVector = Icons.Rounded.Search,
                contentDescription = if (isRu) "Поиск" else "Search",
                tint = Color.White.copy(alpha = 0.92f),
                modifier = Modifier.size(24.dp),
            )
        }
    }
}

@Composable
private fun HeroVisualStage(
    track: TrackDto?,
    bass: Float,
    onClick: () -> Unit,
) {
    val pulseScale = 1f + (bass.coerceIn(0f, 1.0f) * 0.03f)
    val cutoutUrl = track?.cutoutUrl?.trim()?.takeIf { it.isNotEmpty() }

    if (cutoutUrl != null) {
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(250.dp)
                .clickable(onClick = onClick),
            contentAlignment = Alignment.BottomCenter,
        ) {
            SubcomposeAsyncImage(
                model = cutoutUrl,
                contentDescription = track.artists,
                contentScale = ContentScale.Fit,
                modifier = Modifier
                    .fillMaxWidth()
                    .height(246.dp)
                    .graphicsLayer(compositingStrategy = CompositingStrategy.Offscreen)
                    .drawWithContent {
                        drawContent()
                        drawRect(
                            brush = Brush.verticalGradient(
                                0f to Color.Black,
                                0.65f to Color.Black,
                                1f to Color.Transparent,
                            ),
                            blendMode = BlendMode.DstIn,
                        )
                    },
            )
            CoverArt(
                coverUrl = track.coverUrl,
                contentDescription = track.title,
                isVk = track.isVk,
                accentColor = rgbToColor(track.colorRgb),
                modifier = Modifier
                    .padding(bottom = 4.dp)
                    .size(104.dp)
                    .graphicsLayer {
                        scaleX = pulseScale
                        scaleY = pulseScale
                    }
                    .shadow(16.dp, RoundedCornerShape(16.dp))
                    .clip(RoundedCornerShape(16.dp)),
            )
        }
    } else if (track != null) {
        Box(
            modifier = Modifier
                .size(196.dp)
                .graphicsLayer {
                    scaleX = pulseScale
                    scaleY = pulseScale
                }
                .shadow(24.dp, RoundedCornerShape(22.dp))
                .clip(RoundedCornerShape(22.dp))
                .clickable(onClick = onClick),
            contentAlignment = Alignment.Center,
        ) {
            CoverArt(
                coverUrl = track.coverUrl,
                contentDescription = track.title,
                isVk = track.isVk,
                accentColor = rgbToColor(track.colorRgb),
                placeholderIconSize = 52.dp,
                modifier = Modifier.fillMaxSize(),
            )
        }
    } else {
        Box(
            modifier = Modifier
                .size(164.dp)
                .clip(CircleShape)
                .background(Color.White.copy(alpha = 0.08f))
                .clickable(onClick = onClick),
            contentAlignment = Alignment.Center,
        ) {
            Icon(
                imageVector = Icons.Rounded.AutoAwesome,
                contentDescription = null,
                tint = YaMusicColors.YandexYellow,
                modifier = Modifier.size(64.dp),
            )
        }
    }
}

@Composable
private fun CompactSourceToggle(
    activeSource: SourceDto?,
    isRu: Boolean,
    onSelectWave: () -> Unit,
    onSelectVkMix: () -> Unit,
    onSelectMixed: () -> Unit,
) {
    Row(
        modifier = Modifier
            .clip(RoundedCornerShape(999.dp))
            .background(Color.Black.copy(alpha = 0.34f))
            .padding(3.dp),
        horizontalArrangement = Arrangement.spacedBy(2.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        val isWave = activeSource == null || activeSource is SourceDto.Wave || activeSource is SourceDto.Seed
        val isVk = activeSource is SourceDto.VkMix
        val isMixed = activeSource is SourceDto.MixedWave

        MiniPill(
            label = if (isRu) "Яндекс" else "Ya",
            selected = isWave,
            selectedBg = YaMusicColors.YandexYellow,
            selectedFg = Color(0xFF141414),
            onClick = onSelectWave,
        )
        MiniPill(
            label = "VK",
            selected = isVk,
            selectedBg = YaMusicColors.VkBlue,
            selectedFg = Color.White,
            onClick = onSelectVkMix,
        )
        MiniPill(
            label = if (isRu) "Микс" else "Mix",
            selected = isMixed,
            selectedBg = YaMusicColors.YandexOrange,
            selectedFg = Color.White,
            onClick = onSelectMixed,
        )
    }
}

@Composable
private fun MiniPill(
    label: String,
    selected: Boolean,
    selectedBg: Color,
    selectedFg: Color,
    onClick: () -> Unit,
) {
    val bg by animateColorAsState(
        targetValue = if (selected) selectedBg else Color.Transparent,
        animationSpec = tween(220),
        label = "miniPillBg",
    )
    val fg by animateColorAsState(
        targetValue = if (selected) selectedFg else Color.White.copy(alpha = 0.65f),
        animationSpec = tween(220),
        label = "miniPillFg",
    )
    Text(
        text = label,
        color = fg,
        fontSize = 11.sp,
        fontWeight = if (selected) FontWeight.Bold else FontWeight.Medium,
        modifier = Modifier
            .clip(RoundedCornerShape(999.dp))
            .background(bg)
            .clickable(onClick = onClick)
            .padding(horizontal = 10.dp, vertical = 4.dp),
    )
}

@Composable
private fun WaveWheelStrip(
    items: List<WheelItemDto>,
    loading: Boolean,
    onSelectItem: (WheelItemDto) -> Unit,
) {
    if (items.isEmpty() && loading) {
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(126.dp),
            contentAlignment = Alignment.Center,
        ) {
            CircularProgressIndicator(
                modifier = Modifier.size(22.dp),
                color = YaMusicColors.YandexYellow,
                strokeWidth = 2.dp,
            )
        }
        return
    }
    LazyRow(
        modifier = Modifier
            .fillMaxWidth()
            .padding(top = 6.dp),
        contentPadding = PaddingValues(horizontal = 12.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.Bottom,
    ) {
        itemsIndexed(
            items = items,
            key = { index, item -> "${index}_${item.name}_${item.seeds.joinToString(",")}" },
        ) { _, item ->
            WheelItemAuraCard(
                item = item,
                onClick = { onSelectItem(item) },
            )
        }
    }
}

@Composable
private fun WheelItemAuraCard(
    item: WheelItemDto,
    onClick: () -> Unit,
) {
    val glowColor = remember(item.colorRgb, item.controlAccent) {
        val rgb = item.colorRgb
        when {
            rgb != null -> Color((rgb.toLong() and 0xFFFFFFL) or 0xFF000000L)
            item.controlAccent -> YaMusicColors.YandexYellow
            else -> Color(0xFF536DFE)
        }
    }
    val coverUrl = item.coverUrl?.trim()?.takeIf { it.isNotEmpty() }

    if (item.controlAccent) {
        // Pure transparent icon + yellow label directly on #000000 (no gray square!)
        Column(
            modifier = Modifier
                .width(114.dp)
                .clip(RoundedCornerShape(16.dp))
                .clickable(onClick = onClick)
                .padding(horizontal = 6.dp, vertical = 10.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.Center,
        ) {
            Box(
                modifier = Modifier.size(58.dp),
                contentAlignment = Alignment.Center,
            ) {
                if (coverUrl != null) {
                    SubcomposeAsyncImage(
                        model = coverUrl,
                        contentDescription = item.name,
                        contentScale = ContentScale.Fit,
                        error = {
                            Icon(
                                imageVector = Icons.Rounded.Waves,
                                contentDescription = null,
                                tint = YaMusicColors.YandexYellow,
                                modifier = Modifier.size(40.dp),
                            )
                        },
                        modifier = Modifier.fillMaxSize(),
                    )
                } else {
                    Icon(
                        imageVector = Icons.Rounded.Waves,
                        contentDescription = null,
                        tint = YaMusicColors.YandexYellow,
                        modifier = Modifier.size(40.dp),
                    )
                }
            }
            Spacer(modifier = Modifier.height(6.dp))
            Text(
                text = item.name,
                color = YaMusicColors.YandexYellow,
                fontSize = 13.sp,
                fontWeight = FontWeight.Bold,
                maxLines = 2,
                lineHeight = 15.sp,
                textAlign = TextAlign.Center,
                overflow = TextOverflow.Ellipsis,
            )
        }
        return
    }

    // Artist or mood/activity/genre item: frameless radial aura dome fading into #000000
    Box(
        modifier = Modifier
            .width(126.dp)
            .height(136.dp)
            .clip(RoundedCornerShape(24.dp))
            .clickable(onClick = onClick),
        contentAlignment = Alignment.TopCenter,
    ) {
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(126.dp)
                .align(Alignment.BottomCenter)
                .background(
                    Brush.radialGradient(
                        0f to glowColor.copy(alpha = 0.56f),
                        0.58f to glowColor.copy(alpha = 0.22f),
                        1f to Color.Transparent,
                    ),
                ),
        )

        Column(
            modifier = Modifier
                .fillMaxSize()
                .padding(horizontal = 8.dp, vertical = 6.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.Top,
        ) {
            Box(
                modifier = Modifier
                    .size(if (item.round) 68.dp else 62.dp)
                    .then(if (item.round) Modifier.clip(CircleShape) else Modifier),
                contentAlignment = Alignment.Center,
            ) {
                if (coverUrl != null) {
                    SubcomposeAsyncImage(
                        model = coverUrl,
                        contentDescription = item.name,
                        contentScale = if (item.round) ContentScale.Crop else ContentScale.Fit,
                        error = {
                            Icon(
                                imageVector = if (item.round) Icons.Rounded.Person else Icons.Rounded.GraphicEq,
                                contentDescription = null,
                                tint = Color.White.copy(alpha = 0.78f),
                                modifier = Modifier.size(32.dp),
                            )
                        },
                        modifier = Modifier.fillMaxSize(),
                    )
                } else {
                    Icon(
                        imageVector = if (item.round) Icons.Rounded.Person else Icons.Rounded.AutoAwesome,
                        contentDescription = null,
                        tint = Color.White.copy(alpha = 0.85f),
                        modifier = Modifier.size(32.dp),
                    )
                }
            }

            Spacer(modifier = Modifier.height(6.dp))

            if (item.description.isNotBlank()) {
                Text(
                    text = item.description,
                    color = Color.White.copy(alpha = 0.65f),
                    fontSize = 10.sp,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    textAlign = TextAlign.Center,
                )
            }

            Text(
                text = item.name,
                color = Color.White,
                fontSize = 13.sp,
                fontWeight = FontWeight.Bold,
                maxLines = 2,
                lineHeight = 15.sp,
                overflow = TextOverflow.Ellipsis,
                textAlign = TextAlign.Center,
            )
        }
    }
}

private fun handleWheelItemClick(
    item: WheelItemDto,
    onTuned: (List<String>) -> Unit,
) {
    val seeds = item.seeds.filter { it.isNotBlank() }
    if (seeds.isEmpty()) {
        PlayerRepository.startWave()
        return
    }
    if (seeds.size == 1 && seeds.first() == YANDEX_WAVE_STATION) {
        onTuned(emptyList())
        CatalogRepository.tuneWave(emptyList())
        return
    }
    val nonWaveSeed = seeds.firstOrNull { it != YANDEX_WAVE_STATION }
    if (nonWaveSeed != null && !nonWaveSeed.startsWith("setting") && seeds.size == 1) {
        val station = if (nonWaveSeed.startsWith("artist-tracks:")) {
            "artist:${nonWaveSeed.removePrefix("artist-tracks:")}"
        } else {
            nonWaveSeed
        }
        CatalogRepository.startSeed(
            station = station,
            header = item.description,
            title = item.name,
        )
    } else {
        onTuned(seeds)
        CatalogRepository.tuneWave(seeds)
    }
}
