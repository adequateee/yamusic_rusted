package io.github.adequateee.yamusicrusted.ui.pages

import androidx.compose.foundation.background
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
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.ChevronRight
import androidx.compose.material.icons.rounded.DownloadForOffline
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material.icons.rounded.History
import androidx.compose.material.icons.rounded.LibraryMusic
import androidx.compose.material.icons.rounded.ManageAccounts
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.Settings
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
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
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.adequateee.yamusicrusted.R
import io.github.adequateee.yamusicrusted.core.CatalogRepository
import io.github.adequateee.yamusicrusted.core.OfflineRepository
import io.github.adequateee.yamusicrusted.ui.components.CoverArt
import io.github.adequateee.yamusicrusted.ui.components.TrackRow
import io.github.adequateee.yamusicrusted.ui.theme.YaMusicColors
import java.util.Locale
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch
import uniffi.yamusic.AuthState
import uniffi.yamusic.CollectionDto

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun CollectionScreen(
    authState: AuthState,
    bottomContentPadding: Dp,
    onOpenTarget: (String) -> Unit,
    onOpenAccounts: () -> Unit,
    onOpenSettings: () -> Unit = {},
    modifier: Modifier = Modifier,
) {
    val colors = MaterialTheme.colorScheme
    val isDark = colors.background.luminance() < 0.5f
    val scope = rememberCoroutineScope()
    val errorTemplate = stringResource(R.string.collection_error)
    val isRu = remember { Locale.getDefault().language == "ru" }
    val offlineTracks by OfflineRepository.tracks.collectAsStateWithLifecycle()
    val offlineBytes by OfflineRepository.storageBytes.collectAsStateWithLifecycle()

    var collection by remember { mutableStateOf<CollectionDto?>(null) }
    var loading by remember { mutableStateOf(true) }
    var refreshing by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }

    suspend fun load(forceRefresh: Boolean) {
        if (forceRefresh) {
            refreshing = true
        } else if (collection == null) {
            loading = true
        }
        error = null
        try {
            collection = CatalogRepository.getCollection(forceRefresh = forceRefresh)
        } catch (e: CancellationException) {
            throw e
        } catch (t: Throwable) {
            error = String.format(errorTemplate, t.message ?: t::class.java.simpleName)
        } finally {
            loading = false
            refreshing = false
        }
    }

    LaunchedEffect(Unit) {
        OfflineRepository.refresh()
        load(forceRefresh = false)
    }

    Column(
        modifier = modifier
            .fillMaxSize()
            .background(colors.background)
            .statusBarsPadding(),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(start = 16.dp, end = 8.dp, top = 10.dp, bottom = 6.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Text(
                text = stringResource(R.string.collection_title),
                color = colors.onBackground,
                fontSize = 26.sp,
                fontWeight = FontWeight.Bold,
            )
            Row(verticalAlignment = Alignment.CenterVertically) {
                IconButton(
                    onClick = { scope.launch { load(forceRefresh = true) } },
                    enabled = !loading && !refreshing,
                ) {
                    Icon(
                        imageVector = Icons.Rounded.Refresh,
                        contentDescription = stringResource(R.string.common_refresh),
                        tint = colors.onSurfaceVariant,
                    )
                }
                IconButton(onClick = onOpenAccounts) {
                    Icon(
                        imageVector = Icons.Rounded.ManageAccounts,
                        contentDescription = stringResource(R.string.player_cd_accounts),
                        tint = colors.onSurfaceVariant,
                    )
                }
                IconButton(onClick = onOpenSettings) {
                    Icon(
                        imageVector = Icons.Rounded.Settings,
                        contentDescription = stringResource(R.string.settings_cd_open),
                        tint = colors.onSurfaceVariant,
                    )
                }
            }
        }

        PullToRefreshBox(
            isRefreshing = refreshing,
            onRefresh = { scope.launch { load(forceRefresh = true) } },
            modifier = Modifier.weight(1f),
        ) {
            val data = collection
            when {
                loading && data == null -> LoadingState()
                error != null && data == null -> ErrorState(
                    message = error.orEmpty(),
                    onRetry = { scope.launch { load(forceRefresh = true) } },
                )
                else -> {
                    LazyColumn(
                        modifier = Modifier.fillMaxSize(),
                        contentPadding = PaddingValues(top = 6.dp, bottom = bottomContentPadding + 16.dp),
                        verticalArrangement = Arrangement.spacedBy(24.dp),
                    ) {
                        // Hero "Мне нравится >" с горизонтальными колонками по 3 последних трека
                        if (authState.yandexLoggedIn && data != null) {
                            item(key = "hero_likes") {
                                Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                                    Row(
                                        modifier = Modifier
                                            .fillMaxWidth()
                                            .clickable { onOpenTarget("likes") }
                                            .padding(horizontal = 16.dp, vertical = 2.dp),
                                        verticalAlignment = Alignment.CenterVertically,
                                        horizontalArrangement = Arrangement.spacedBy(14.dp),
                                    ) {
                                        Box(
                                            modifier = Modifier
                                                .size(56.dp)
                                                .clip(RoundedCornerShape(14.dp))
                                                .background(Color(0xFF2B1717)),
                                            contentAlignment = Alignment.Center,
                                        ) {
                                            if (!data.likesCover.isNullOrBlank()) {
                                                CoverArt(
                                                    coverUrl = data.likesCover,
                                                    contentDescription = stringResource(R.string.collection_likes),
                                                    modifier = Modifier.fillMaxSize(),
                                                )
                                            } else {
                                                Icon(
                                                    imageVector = Icons.Rounded.Favorite,
                                                    contentDescription = null,
                                                    tint = YaMusicColors.HeartRed,
                                                    modifier = Modifier.size(28.dp),
                                                )
                                            }
                                        }
                                        Column(modifier = Modifier.weight(1f)) {
                                            Row(verticalAlignment = Alignment.CenterVertically) {
                                                Text(
                                                    text = stringResource(R.string.collection_likes),
                                                    color = colors.onBackground,
                                                    fontSize = 22.sp,
                                                    fontWeight = FontWeight.ExtraBold,
                                                )
                                                Icon(
                                                    imageVector = Icons.Rounded.ChevronRight,
                                                    contentDescription = null,
                                                    tint = colors.onSurfaceVariant,
                                                    modifier = Modifier.size(24.dp),
                                                )
                                            }
                                            if (data.likesCount > 0UL) {
                                                Text(
                                                    text = stringResource(R.string.common_tracks_count, data.likesCount.toInt()),
                                                    color = colors.onSurfaceVariant,
                                                    fontSize = 13.sp,
                                                )
                                            }
                                        }
                                    }

                                    if (data.likesPreview.isNotEmpty()) {
                                        val columns = remember(data.likesPreview) {
                                            data.likesPreview.chunked(3)
                                        }
                                        val previewIds = remember(data.likesPreview) {
                                            data.likesPreview.map { it.id }
                                        }
                                        LazyRow(
                                            contentPadding = PaddingValues(horizontal = 4.dp),
                                            horizontalArrangement = Arrangement.spacedBy(4.dp),
                                        ) {
                                            itemsIndexed(columns) { colIdx, colTracks ->
                                                Column(modifier = Modifier.width(308.dp)) {
                                                    colTracks.forEachIndexed { rowIdx, track ->
                                                        val globalIdx = colIdx * 3 + rowIdx
                                                        TrackRow(
                                                            track = track,
                                                            isCurrent = false,
                                                            isPlaying = false,
                                                            onClick = {
                                                                CatalogRepository.playList(
                                                                    kind = "likes",
                                                                    id = "likes",
                                                                    title = if (isRu) "Мне нравится" else "Liked",
                                                                    trackIds = previewIds,
                                                                    startIndex = globalIdx,
                                                                )
                                                            },
                                                            onMenuClick = { onOpenTarget("likes") },
                                                        )
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }

                        // Компактная полоса быстрого доступа без дыр в сетке
                        item(key = "quick_strip") {
                            LazyRow(
                                contentPadding = PaddingValues(horizontal = 16.dp),
                                horizontalArrangement = Arrangement.spacedBy(10.dp),
                            ) {
                                if (authState.vkLoggedIn) {
                                    item(key = "vk_audios") {
                                        CompactCollectionPill(
                                            title = stringResource(R.string.collection_vk_audios),
                                            subtitle = if (data != null && data.vkAudiosCount > 0UL) {
                                                stringResource(R.string.common_tracks_count, data.vkAudiosCount.toInt())
                                            } else {
                                                "VK"
                                            },
                                            icon = Icons.Rounded.LibraryMusic,
                                            iconTint = YaMusicColors.VkBlue,
                                            isDark = isDark,
                                            onClick = { onOpenTarget("vk:my_audios") },
                                        )
                                    }
                                }
                                item(key = "offline") {
                                    CompactCollectionPill(
                                        title = stringResource(R.string.collection_offline),
                                        subtitle = if (offlineTracks.isNotEmpty()) {
                                            "${offlineTracks.size} · ${formatStorageSize(offlineBytes, isRu)}"
                                        } else {
                                            stringResource(R.string.collection_offline_subtitle)
                                        },
                                        icon = Icons.Rounded.DownloadForOffline,
                                        iconTint = Color(0xFF10B981),
                                        isDark = isDark,
                                        onClick = { onOpenTarget("offline") },
                                    )
                                }
                                item(key = "history") {
                                    CompactCollectionPill(
                                        title = stringResource(R.string.collection_history),
                                        subtitle = if (isRu) "Недавно" else "Recent",
                                        icon = Icons.Rounded.History,
                                        iconTint = colors.onSurface,
                                        isDark = isDark,
                                        onClick = { onOpenTarget("history") },
                                    )
                                }
                            }
                        }

                        // Крупные круглые портреты любимых исполнителей (как в оригинале)
                        if (data != null && data.yandexArtists.isNotEmpty()) {
                            item(key = "artists") {
                                Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                                    SectionHeader(
                                        title = stringResource(R.string.collection_section_artists),
                                        count = data.yandexArtists.size,
                                    )
                                    LazyRow(
                                        contentPadding = PaddingValues(horizontal = 16.dp),
                                        horizontalArrangement = Arrangement.spacedBy(14.dp),
                                    ) {
                                        itemsIndexed(
                                            items = data.yandexArtists,
                                            key = { idx, a -> "${idx}_${a.target}_${a.title}" },
                                        ) { _, artist ->
                                            Column(
                                                modifier = Modifier
                                                    .width(120.dp)
                                                    .clip(RoundedCornerShape(16.dp))
                                                    .clickable {
                                                        if (artist.target.isNotBlank()) onOpenTarget(artist.target)
                                                    },
                                                horizontalAlignment = Alignment.CenterHorizontally,
                                            ) {
                                                CoverArt(
                                                    coverUrl = artist.coverUrl,
                                                    contentDescription = artist.title,
                                                    isArtist = true,
                                                    placeholderIconSize = 44.dp,
                                                    modifier = Modifier
                                                        .size(116.dp)
                                                        .clip(CircleShape),
                                                )
                                                Spacer(modifier = Modifier.height(8.dp))
                                                Text(
                                                    text = artist.title,
                                                    color = colors.onBackground,
                                                    fontSize = 13.sp,
                                                    fontWeight = FontWeight.SemiBold,
                                                    maxLines = 1,
                                                    overflow = TextOverflow.Ellipsis,
                                                    textAlign = TextAlign.Center,
                                                )
                                            }
                                        }
                                    }
                                }
                            }
                        }

                        if (data != null && data.yandexPlaylists.isNotEmpty()) {
                            item(key = "ya_playlists") {
                                Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                                    SectionHeader(
                                        title = stringResource(R.string.collection_section_yandex_playlists),
                                        count = data.yandexPlaylists.size,
                                    )
                                    CardShelf(
                                        cards = data.yandexPlaylists,
                                        onCardClick = { if (it.target.isNotBlank()) onOpenTarget(it.target) },
                                    )
                                }
                            }
                        }

                        if (data != null && data.vkPlaylists.isNotEmpty()) {
                            item(key = "vk_playlists") {
                                Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                                    SectionHeader(
                                        title = stringResource(R.string.collection_section_vk_playlists),
                                        count = data.vkPlaylists.size,
                                    )
                                    CardShelf(
                                        cards = data.vkPlaylists,
                                        onCardClick = { if (it.target.isNotBlank()) onOpenTarget(it.target) },
                                    )
                                }
                            }
                        }

                        if (data != null && data.yandexAlbums.isNotEmpty()) {
                            item(key = "albums") {
                                Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                                    SectionHeader(
                                        title = stringResource(R.string.collection_section_albums),
                                        count = data.yandexAlbums.size,
                                    )
                                    CardShelf(
                                        cards = data.yandexAlbums,
                                        onCardClick = { if (it.target.isNotBlank()) onOpenTarget(it.target) },
                                    )
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun CompactCollectionPill(
    title: String,
    subtitle: String,
    icon: ImageVector,
    iconTint: Color,
    isDark: Boolean,
    onClick: () -> Unit,
) {
    val bg = if (isDark) Color(0xFF141418) else Color(0xFFF3F2EE)
    Row(
        modifier = Modifier
            .height(58.dp)
            .clip(RoundedCornerShape(14.dp))
            .background(bg)
            .clickable(onClick = onClick)
            .padding(horizontal = 14.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Icon(
            imageVector = icon,
            contentDescription = null,
            tint = iconTint,
            modifier = Modifier.size(22.dp),
        )
        Column {
            Text(
                text = title,
                color = MaterialTheme.colorScheme.onSurface,
                fontSize = 14.sp,
                fontWeight = FontWeight.Bold,
                maxLines = 1,
            )
            if (subtitle.isNotBlank()) {
                Text(
                    text = subtitle,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    fontSize = 11.sp,
                    maxLines = 1,
                )
            }
        }
    }
}
