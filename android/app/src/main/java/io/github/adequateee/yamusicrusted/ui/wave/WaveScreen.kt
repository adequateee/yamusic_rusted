package io.github.adequateee.yamusicrusted.ui.wave

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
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
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material.icons.rounded.FavoriteBorder
import androidx.compose.material.icons.rounded.GraphicEq
import androidx.compose.material.icons.rounded.ManageAccounts
import androidx.compose.material.icons.rounded.MusicNote
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.Person
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.SkipNext
import androidx.compose.material.icons.rounded.ThumbDown
import androidx.compose.material.icons.rounded.ThumbDownOffAlt
import androidx.compose.material.icons.rounded.Tune
import androidx.compose.material.icons.rounded.Waves
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import coil3.compose.AsyncImage
import io.github.adequateee.yamusicrusted.core.CatalogRepository
import io.github.adequateee.yamusicrusted.core.PlayerRepository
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
    onOpenTarget: (String) -> Unit,
    modifier: Modifier = Modifier,
) {
    val isRu = remember { Locale.getDefault().language == "ru" }
    val scope = rememberCoroutineScope()

    val snapshot by PlayerRepository.snapshot.collectAsStateWithLifecycle()
    val authState by PlayerRepository.authState.collectAsStateWithLifecycle()
    val meter by PlayerRepository.meter.collectAsStateWithLifecycle()

    val track = snapshot?.track
    val source = snapshot?.source
    val isPlaying = snapshot?.playing == true
    val isLoading = snapshot?.loading == true

    var wheelItems by remember { mutableStateOf<List<WheelItemDto>>(emptyList()) }
    var wheelLoading by remember { mutableStateOf(false) }
    var wheelError by remember { mutableStateOf<String?>(null) }

    var activeSeeds by remember { mutableStateOf<List<String>>(emptyList()) }

    var showSettingsSheet by remember { mutableStateOf(false) }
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
            wheelError = null
            wheelLoading = false
            return
        }
        scope.launch {
            wheelLoading = true
            wheelError = null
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
            } catch (t: Throwable) {
                wheelError = t.message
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

    LaunchedEffect(isPlaying, isLoading) {
        if (isPlaying && !isLoading) {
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

    val headerSubtitle = when (source) {
        is SourceDto.Seed -> source.header.ifBlank {
            if (isRu) "Волна по подборке" else "Seed wave"
        }
        is SourceDto.VkMix -> if (isRu) "Поток ВКонтакте" else "VK stream"
        is SourceDto.MixedWave -> if (isRu) "Яндекс + ВКонтакте" else "Yandex + VK"
        else -> if (isRu) "Бесконечный поток для вас" else "Endless stream for you"
    }

    val heroTitle = when (source) {
        is SourceDto.Seed -> source.title.ifBlank {
            if (isRu) "Моя волна" else "My Wave"
        }
        is SourceDto.VkMix -> if (isRu) "VK Микс" else "VK Mix"
        is SourceDto.MixedWave -> if (isRu) "Микс волн" else "Mixed Wave"
        else -> if (isRu) "Моя волна" else "My Wave"
    }

    val accentColor = when (paletteKind) {
        WavePaletteKind.VkMix -> YaMusicColors.VkBlue
        WavePaletteKind.MixedWave -> YaMusicColors.YandexYellow
        WavePaletteKind.YandexWave -> YaMusicColors.YandexYellow
    }

    Box(modifier = modifier.fillMaxSize()) {
        WaveBackground(
            playing = isPlaying && !isLoading,
            energy = meter.energy,
            bass = meter.bass,
            paletteKind = paletteKind,
            trackColorRgb = track?.colorRgb,
            modifier = Modifier.fillMaxSize(),
        )

        Column(
            modifier = Modifier
                .fillMaxSize()
                .statusBarsPadding()
                .padding(bottom = 12.dp),
        ) {
            WaveTopBar(
                authState = authState,
                isRu = isRu,
                hasActiveSettings = activeSeeds.any { it != YANDEX_WAVE_STATION },
                onOpenSettings = {
                    showSettingsSheet = true
                    if (settingGroups.isEmpty() || settingsError != null) {
                        loadWaveSettings(forceRefresh = false)
                    }
                },
                onOpenAccounts = onOpenAccounts,
            )

            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .weight(1f)
                    .padding(horizontal = 24.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.Center,
            ) {
                Text(
                    text = headerSubtitle,
                    color = Color.White.copy(alpha = 0.72f),
                    fontSize = 13.sp,
                    fontWeight = FontWeight.Medium,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )

                Spacer(modifier = Modifier.height(6.dp))

                Text(
                    text = heroTitle,
                    color = Color.White,
                    fontSize = 32.sp,
                    fontWeight = FontWeight.ExtraBold,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                    textAlign = TextAlign.Center,
                )

                Spacer(modifier = Modifier.height(28.dp))

                WaveHeroPlayButton(
                    isPlaying = isPlaying,
                    isLoading = isLoading,
                    bass = if (isPlaying && !isLoading) meter.bass else 0f,
                    accentColor = accentColor,
                    isRu = isRu,
                    onClick = {
                        if (track != null) {
                            PlayerRepository.playPause()
                        } else {
                            when {
                                authState.yandexLoggedIn -> PlayerRepository.startWave()
                                authState.vkLoggedIn -> PlayerRepository.startVkMix()
                                else -> onOpenAccounts()
                            }
                        }
                    },
                )

                Spacer(modifier = Modifier.height(24.dp))

                if (track != null) {
                    CurrentTrackBlock(
                        track = track,
                        liked = snapshot?.liked == true,
                        disliked = snapshot?.disliked == true,
                        isRu = isRu,
                        onOpenAlbum = {
                            if (!track.isVk && track.albumId.isNotBlank()) {
                                onOpenTarget("album:${track.albumId}")
                            }
                        },
                        onToggleLike = { PlayerRepository.toggleLike() },
                        onToggleDislike = { PlayerRepository.toggleDislike() },
                        onNext = { PlayerRepository.next() },
                    )
                } else {
                    Text(
                        text = if (isRu) {
                            "Нажмите Play, чтобы запустить поток"
                        } else {
                            "Tap Play to start your stream"
                        },
                        color = Color.White.copy(alpha = 0.65f),
                        fontSize = 14.sp,
                        textAlign = TextAlign.Center,
                    )
                }

                Spacer(modifier = Modifier.height(24.dp))

                WaveSourceSwitcher(
                    authState = authState,
                    activeSource = source,
                    isRu = isRu,
                    onSelectWave = { PlayerRepository.startWave() },
                    onSelectVkMix = { PlayerRepository.startVkMix() },
                    onSelectMixed = { PlayerRepository.startMixedWave() },
                )
            }

            if (authState.yandexLoggedIn) {
                WaveWheelSection(
                    items = wheelItems,
                    loading = wheelLoading,
                    error = wheelError,
                    isRu = isRu,
                    onRefresh = { loadWheel(forceRefresh = true) },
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
}

@Composable
private fun WaveTopBar(
    authState: AuthState,
    isRu: Boolean,
    hasActiveSettings: Boolean,
    onOpenSettings: () -> Unit,
    onOpenAccounts: () -> Unit,
) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(horizontal = 16.dp, vertical = 10.dp),
        horizontalArrangement = Arrangement.SpaceBetween,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (authState.yandexLoggedIn) {
            Surface(
                modifier = Modifier
                    .clip(RoundedCornerShape(999.dp))
                    .clickable(onClick = onOpenSettings),
                shape = RoundedCornerShape(999.dp),
                color = Color.Black.copy(alpha = 0.34f),
                border = BorderStroke(1.dp, Color.White.copy(alpha = 0.16f)),
            ) {
                Row(
                    modifier = Modifier.padding(horizontal = 14.dp, vertical = 9.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Icon(
                        imageVector = Icons.Rounded.Tune,
                        contentDescription = null,
                        tint = Color.White,
                        modifier = Modifier.size(18.dp),
                    )
                    Text(
                        text = if (isRu) "Настройка волны" else "Tune wave",
                        color = Color.White,
                        fontSize = 13.sp,
                        fontWeight = FontWeight.SemiBold,
                    )
                    if (hasActiveSettings) {
                        Box(
                            modifier = Modifier
                                .size(7.dp)
                                .clip(CircleShape)
                                .background(YaMusicColors.YandexYellow),
                        )
                    }
                }
            }
        } else {
            Spacer(modifier = Modifier.width(8.dp))
        }

        Surface(
            modifier = Modifier
                .clip(RoundedCornerShape(999.dp))
                .clickable(onClick = onOpenAccounts),
            shape = RoundedCornerShape(999.dp),
            color = Color.Black.copy(alpha = 0.34f),
            border = BorderStroke(1.dp, Color.White.copy(alpha = 0.16f)),
        ) {
            Row(
                modifier = Modifier.padding(horizontal = 12.dp, vertical = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Row(horizontalArrangement = Arrangement.spacedBy(3.dp)) {
                    if (authState.yandexLoggedIn) {
                        Box(
                            modifier = Modifier
                                .size(7.dp)
                                .clip(CircleShape)
                                .background(YaMusicColors.YandexYellow),
                        )
                    }
                    if (authState.vkLoggedIn) {
                        Box(
                            modifier = Modifier
                                .size(7.dp)
                                .clip(CircleShape)
                                .background(YaMusicColors.VkBlue),
                        )
                    }
                }
                Icon(
                    imageVector = Icons.Rounded.ManageAccounts,
                    contentDescription = if (isRu) "Аккаунты" else "Accounts",
                    tint = Color.White,
                    modifier = Modifier.size(20.dp),
                )
            }
        }
    }
}

@Composable
private fun WaveHeroPlayButton(
    isPlaying: Boolean,
    isLoading: Boolean,
    bass: Float,
    accentColor: Color,
    isRu: Boolean,
    onClick: () -> Unit,
) {
    val pulseScale = 1f + (bass.coerceIn(0f, 1.2f) * 0.06f)

    Box(
        contentAlignment = Alignment.Center,
        modifier = Modifier
            .size(104.dp)
            .graphicsLayer {
                scaleX = pulseScale
                scaleY = pulseScale
            }
            .shadow(
                elevation = 24.dp,
                shape = CircleShape,
                ambientColor = accentColor.copy(alpha = 0.45f),
                spotColor = accentColor.copy(alpha = 0.45f),
            )
            .clip(CircleShape)
            .background(
                Brush.radialGradient(
                    colors = listOf(
                        Color.White.copy(alpha = 0.28f),
                        Color.Black.copy(alpha = 0.36f),
                    ),
                ),
            )
            .border(
                width = 1.5.dp,
                color = Color.White.copy(alpha = 0.38f),
                shape = CircleShape,
            )
            .clickable(onClick = onClick),
    ) {
        if (isLoading) {
            CircularProgressIndicator(
                modifier = Modifier.size(40.dp),
                color = Color.White,
                strokeWidth = 3.dp,
            )
        } else {
            Icon(
                imageVector = if (isPlaying) Icons.Rounded.Pause else Icons.Rounded.PlayArrow,
                contentDescription = if (isPlaying) {
                    if (isRu) "Пауза" else "Pause"
                } else {
                    if (isRu) "Воспроизвести" else "Play"
                },
                tint = Color.White,
                modifier = Modifier.size(50.dp),
            )
        }
    }
}

@Composable
private fun CurrentTrackBlock(
    track: TrackDto,
    liked: Boolean,
    disliked: Boolean,
    isRu: Boolean,
    onOpenAlbum: () -> Unit,
    onToggleLike: () -> Unit,
    onToggleDislike: () -> Unit,
    onNext: () -> Unit,
) {
    val displayTitle = remember(track.title, track.version) {
        if (track.version.isNotBlank()) "${track.title} (${track.version})" else track.title
    }
    val canOpenAlbum = !track.isVk && track.albumId.isNotBlank()

    Column(
        modifier = Modifier.fillMaxWidth(),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        Text(
            text = displayTitle,
            color = Color.White,
            fontSize = 19.sp,
            fontWeight = FontWeight.Bold,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            textAlign = TextAlign.Center,
            modifier = if (canOpenAlbum) {
                Modifier
                    .clip(RoundedCornerShape(8.dp))
                    .clickable(onClick = onOpenAlbum)
                    .padding(horizontal = 8.dp, vertical = 2.dp)
            } else {
                Modifier.padding(horizontal = 8.dp, vertical = 2.dp)
            },
        )
        Text(
            text = track.artists,
            color = Color.White.copy(alpha = 0.72f),
            fontSize = 14.sp,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            textAlign = TextAlign.Center,
        )

        Row(
            modifier = Modifier.padding(top = 6.dp),
            horizontalArrangement = Arrangement.spacedBy(12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            IconButton(onClick = onToggleDislike) {
                Icon(
                    imageVector = if (disliked) Icons.Rounded.ThumbDown else Icons.Rounded.ThumbDownOffAlt,
                    contentDescription = if (isRu) "Не нравится" else "Dislike",
                    tint = if (disliked) YaMusicColors.ErrorRed else Color.White.copy(alpha = 0.8f),
                    modifier = Modifier.size(22.dp),
                )
            }
            IconButton(onClick = onToggleLike) {
                Icon(
                    imageVector = if (liked) Icons.Rounded.Favorite else Icons.Rounded.FavoriteBorder,
                    contentDescription = if (isRu) "Нравится" else "Like",
                    tint = if (liked) YaMusicColors.YandexYellow else Color.White.copy(alpha = 0.88f),
                    modifier = Modifier.size(24.dp),
                )
            }
            IconButton(onClick = onNext) {
                Icon(
                    imageVector = Icons.Rounded.SkipNext,
                    contentDescription = if (isRu) "Следующий трек" else "Next track",
                    tint = Color.White.copy(alpha = 0.88f),
                    modifier = Modifier.size(26.dp),
                )
            }
        }
    }
}

@Composable
private fun WaveSourceSwitcher(
    authState: AuthState,
    activeSource: SourceDto?,
    isRu: Boolean,
    onSelectWave: () -> Unit,
    onSelectVkMix: () -> Unit,
    onSelectMixed: () -> Unit,
) {
    Surface(
        shape = RoundedCornerShape(999.dp),
        color = Color.Black.copy(alpha = 0.34f),
        border = BorderStroke(1.dp, Color.White.copy(alpha = 0.14f)),
    ) {
        Row(
            modifier = Modifier.padding(4.dp),
            horizontalArrangement = Arrangement.spacedBy(4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            WaveSourcePill(
                label = if (isRu) "Моя волна" else "My Wave",
                icon = Icons.Rounded.Waves,
                selected = activeSource == null || activeSource is SourceDto.Wave || activeSource is SourceDto.Seed,
                enabled = authState.yandexLoggedIn,
                selectedColor = YaMusicColors.YandexYellow,
                selectedContentColor = Color(0xFF141414),
                onClick = onSelectWave,
            )
            WaveSourcePill(
                label = if (isRu) "VK Микс" else "VK Mix",
                icon = Icons.Rounded.GraphicEq,
                selected = activeSource is SourceDto.VkMix,
                enabled = authState.vkLoggedIn,
                selectedColor = YaMusicColors.VkBlue,
                selectedContentColor = Color.White,
                onClick = onSelectVkMix,
            )
            WaveSourcePill(
                label = if (isRu) "Микс" else "Mixed",
                icon = Icons.Rounded.AutoAwesome,
                selected = activeSource is SourceDto.MixedWave,
                enabled = authState.yandexLoggedIn && authState.vkLoggedIn,
                selectedColor = YaMusicColors.YandexOrange,
                selectedContentColor = Color.White,
                onClick = onSelectMixed,
            )
        }
    }
}

@Composable
private fun WaveSourcePill(
    label: String,
    icon: ImageVector,
    selected: Boolean,
    enabled: Boolean,
    selectedColor: Color,
    selectedContentColor: Color,
    onClick: () -> Unit,
) {
    val bg by animateColorAsState(
        targetValue = if (selected) selectedColor else Color.Transparent,
        animationSpec = tween(250),
        label = "sourcePillBg",
    )
    val contentColor by animateColorAsState(
        targetValue = when {
            selected -> selectedContentColor
            enabled -> Color.White.copy(alpha = 0.86f)
            else -> Color.White.copy(alpha = 0.34f)
        },
        animationSpec = tween(250),
        label = "sourcePillFg",
    )

    Row(
        modifier = Modifier
            .clip(RoundedCornerShape(999.dp))
            .background(bg)
            .clickable(enabled = enabled, onClick = onClick)
            .padding(horizontal = 12.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(5.dp),
    ) {
        Icon(
            imageVector = icon,
            contentDescription = null,
            tint = contentColor,
            modifier = Modifier.size(16.dp),
        )
        Text(
            text = label,
            color = contentColor,
            fontSize = 12.sp,
            fontWeight = if (selected) FontWeight.Bold else FontWeight.Medium,
            maxLines = 1,
        )
    }
}

@Composable
private fun WaveWheelSection(
    items: List<WheelItemDto>,
    loading: Boolean,
    error: String?,
    isRu: Boolean,
    onRefresh: () -> Unit,
    onSelectItem: (WheelItemDto) -> Unit,
) {
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .padding(top = 4.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 16.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Text(
                text = if (isRu) "Колесо волн" else "Wave wheel",
                color = Color.White.copy(alpha = 0.9f),
                fontSize = 16.sp,
                fontWeight = FontWeight.Bold,
            )
            IconButton(
                onClick = onRefresh,
                enabled = !loading,
                modifier = Modifier.size(32.dp),
            ) {
                if (loading) {
                    CircularProgressIndicator(
                        modifier = Modifier.size(16.dp),
                        color = Color.White.copy(alpha = 0.8f),
                        strokeWidth = 2.dp,
                    )
                } else {
                    Icon(
                        imageVector = Icons.Rounded.Refresh,
                        contentDescription = if (isRu) "Обновить" else "Refresh",
                        tint = Color.White.copy(alpha = 0.72f),
                        modifier = Modifier.size(18.dp),
                    )
                }
            }
        }

        when {
            items.isEmpty() && error != null -> {
                Text(
                    text = if (isRu) "Не удалось загрузить колесо волн" else "Couldn't load wave wheel",
                    color = Color.White.copy(alpha = 0.6f),
                    fontSize = 13.sp,
                    modifier = Modifier.padding(horizontal = 16.dp, vertical = 12.dp),
                )
            }
            items.isEmpty() && loading -> {
                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .height(112.dp),
                    contentAlignment = Alignment.Center,
                ) {
                    CircularProgressIndicator(
                        modifier = Modifier.size(24.dp),
                        color = YaMusicColors.YandexYellow,
                        strokeWidth = 2.dp,
                    )
                }
            }
            items.isNotEmpty() -> {
                LazyRow(
                    modifier = Modifier.fillMaxWidth(),
                    contentPadding = PaddingValues(horizontal = 16.dp),
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    itemsIndexed(
                        items = items,
                        key = { index, item -> "${index}_${item.name}_${item.seeds.joinToString(",")}" },
                    ) { _, item ->
                        WheelItemCard(
                            item = item,
                            onClick = { onSelectItem(item) },
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun WheelItemCard(
    item: WheelItemDto,
    onClick: () -> Unit,
) {
    val glowColor = remember(item.colorRgb, item.controlAccent) {
        val rgb = item.colorRgb
        when {
            rgb != null -> Color((rgb.toLong() and 0xFFFFFFL) or 0xFF000000L)
            item.controlAccent -> YaMusicColors.YandexYellow
            else -> YaMusicColors.YandexOrange
        }
    }
    val coverShape = if (item.round) CircleShape else RoundedCornerShape(16.dp)
    val coverUrl = item.coverUrl?.trim()?.takeIf { it.isNotEmpty() }

    Column(
        modifier = Modifier
            .width(108.dp)
            .clip(RoundedCornerShape(16.dp))
            .clickable(onClick = onClick)
            .padding(vertical = 4.dp),
        horizontalAlignment = if (item.round) Alignment.CenterHorizontally else Alignment.Start,
    ) {
        Box(
            modifier = Modifier
                .size(96.dp)
                .shadow(
                    elevation = 12.dp,
                    shape = coverShape,
                    ambientColor = glowColor.copy(alpha = 0.55f),
                    spotColor = glowColor.copy(alpha = 0.55f),
                )
                .clip(coverShape)
                .background(
                    Brush.linearGradient(
                        listOf(
                            glowColor.copy(alpha = 0.85f),
                            glowColor.copy(alpha = 0.35f),
                            Color(0xFF141414),
                        ),
                    ),
                )
                .border(
                    width = 1.dp,
                    color = glowColor.copy(alpha = 0.5f),
                    shape = coverShape,
                ),
            contentAlignment = Alignment.Center,
        ) {
            Icon(
                imageVector = if (item.round) Icons.Rounded.Person else Icons.Rounded.MusicNote,
                contentDescription = null,
                tint = Color.White.copy(alpha = 0.7f),
                modifier = Modifier.size(32.dp),
            )
            if (coverUrl != null) {
                AsyncImage(
                    model = coverUrl,
                    contentDescription = item.name,
                    contentScale = ContentScale.Crop,
                    modifier = Modifier.fillMaxSize(),
                )
            }
        }

        Spacer(modifier = Modifier.height(6.dp))

        Text(
            text = item.name,
            color = Color.White,
            fontSize = 12.sp,
            fontWeight = FontWeight.SemiBold,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
            lineHeight = 14.sp,
            textAlign = if (item.round) TextAlign.Center else TextAlign.Start,
            modifier = Modifier.fillMaxWidth(),
        )

        if (item.description.isNotBlank()) {
            Spacer(modifier = Modifier.height(1.dp))
            Text(
                text = item.description,
                color = Color.White.copy(alpha = 0.6f),
                fontSize = 10.sp,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                textAlign = if (item.round) TextAlign.Center else TextAlign.Start,
                modifier = Modifier.fillMaxWidth(),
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
