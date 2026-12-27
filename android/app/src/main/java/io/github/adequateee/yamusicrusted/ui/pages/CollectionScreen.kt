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
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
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
import androidx.compose.material3.Surface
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
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.adequateee.yamusicrusted.R
import io.github.adequateee.yamusicrusted.core.CatalogRepository
import io.github.adequateee.yamusicrusted.core.OfflineRepository
import io.github.adequateee.yamusicrusted.ui.components.CompactBadge
import io.github.adequateee.yamusicrusted.ui.components.CoverArt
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
                        verticalArrangement = Arrangement.spacedBy(20.dp),
                    ) {
                        item(key = "quick_tiles") {
                            Column(
                                modifier = Modifier.padding(horizontal = 16.dp),
                                verticalArrangement = Arrangement.spacedBy(12.dp),
                            ) {
                                Row(
                                    modifier = Modifier.fillMaxWidth(),
                                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                                ) {
                                    QuickCollectionTile(
                                        title = stringResource(R.string.collection_likes),
                                        subtitle = if (data != null && data.likesCount > 0UL) {
                                            stringResource(R.string.common_tracks_count, data.likesCount.toInt())
                                        } else {
                                            ""
                                        },
                                        icon = Icons.Rounded.Favorite,
                                        gradient = Brush.linearGradient(
                                            listOf(Color(0xFFFF5E62), Color(0xFFFF9966)),
                                        ),
                                        coverUrl = data?.likesCover,
                                        onClick = { onOpenTarget("likes") },
                                        modifier = Modifier.weight(1f),
                                    )

                                    if (authState.vkLoggedIn) {
                                        QuickCollectionTile(
                                            title = stringResource(R.string.collection_vk_audios),
                                            subtitle = if (data != null && data.vkAudiosCount > 0UL) {
                                                stringResource(
                                                    R.string.common_tracks_count,
                                                    data.vkAudiosCount.toInt(),
                                                )
                                            } else {
                                                ""
                                            },
                                            icon = Icons.Rounded.LibraryMusic,
                                            gradient = Brush.linearGradient(
                                                listOf(Color(0xFF1D4ED8), YaMusicColors.VkBlue),
                                            ),
                                            coverUrl = data?.vkAudiosPreview?.firstOrNull()?.coverUrl,
                                            onClick = { onOpenTarget("vk:my_audios") },
                                            modifier = Modifier.weight(1f),
                                        )
                                    } else {
                                        QuickCollectionTile(
                                            title = stringResource(R.string.collection_history),
                                            subtitle = "",
                                            icon = Icons.Rounded.History,
                                            gradient = Brush.linearGradient(
                                                listOf(Color(0xFF334155), Color(0xFF64748B)),
                                            ),
                                            coverUrl = null,
                                            onClick = { onOpenTarget("history") },
                                            modifier = Modifier.weight(1f),
                                        )
                                    }
                                }

                                Row(
                                    modifier = Modifier.fillMaxWidth(),
                                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                                ) {
                                    if (authState.vkLoggedIn) {
                                        QuickCollectionTile(
                                            title = stringResource(R.string.collection_history),
                                            subtitle = "",
                                            icon = Icons.Rounded.History,
                                            gradient = Brush.linearGradient(
                                                listOf(Color(0xFF334155), Color(0xFF64748B)),
                                            ),
                                            coverUrl = null,
                                            onClick = { onOpenTarget("history") },
                                            modifier = Modifier.weight(1f),
                                        )
                                    }

                                    QuickCollectionTile(
                                        title = stringResource(R.string.collection_offline),
                                        subtitle = if (offlineTracks.isNotEmpty()) {
                                            val countText = stringResource(
                                                R.string.common_tracks_count,
                                                offlineTracks.size,
                                            )
                                            "$countText · ${formatStorageSize(offlineBytes, isRu)}"
                                        } else {
                                            stringResource(R.string.collection_offline_subtitle)
                                        },
                                        icon = Icons.Rounded.DownloadForOffline,
                                        gradient = Brush.linearGradient(
                                            listOf(Color(0xFF065F46), Color(0xFF10B981)),
                                        ),
                                        coverUrl = null,
                                        onClick = { onOpenTarget("offline") },
                                        modifier = Modifier.weight(1f),
                                    )

                                    if (!authState.vkLoggedIn) {
                                        Spacer(modifier = Modifier.weight(1f))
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

                        if (data != null && data.yandexArtists.isNotEmpty()) {
                            item(key = "artists") {
                                Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                                    SectionHeader(
                                        title = stringResource(R.string.collection_section_artists),
                                        count = data.yandexArtists.size,
                                    )
                                    CardShelf(
                                        cards = data.yandexArtists,
                                        onCardClick = { if (it.target.isNotBlank()) onOpenTarget(it.target) },
                                        cardSize = 132.dp,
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
private fun QuickCollectionTile(
    title: String,
    subtitle: String,
    icon: ImageVector,
    gradient: Brush,
    coverUrl: String?,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    badge: String? = null,
) {
    Surface(
        modifier = modifier
            .height(104.dp)
            .alpha(if (enabled) 1f else 0.62f)
            .clip(RoundedCornerShape(16.dp))
            .clickable(enabled = enabled, onClick = onClick),
        shape = RoundedCornerShape(16.dp),
        color = Color.Transparent,
    ) {
        Box(
            modifier = Modifier
                .fillMaxSize()
                .background(gradient),
        ) {
            if (!coverUrl.isNullOrBlank()) {
                CoverArt(
                    coverUrl = coverUrl,
                    contentDescription = title,
                    modifier = Modifier
                        .fillMaxSize()
                        .alpha(0.32f),
                )
            }

            Column(
                modifier = Modifier
                    .fillMaxSize()
                    .padding(14.dp),
                verticalArrangement = Arrangement.SpaceBetween,
            ) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Icon(
                        imageVector = icon,
                        contentDescription = null,
                        tint = Color.White,
                        modifier = Modifier.size(24.dp),
                    )
                    if (badge != null) {
                        CompactBadge(
                            text = badge,
                            backgroundColor = Color.White.copy(alpha = 0.22f),
                            contentColor = Color.White,
                        )
                    }
                }
                Column {
                    Text(
                        text = title,
                        color = Color.White,
                        fontSize = 15.sp,
                        fontWeight = FontWeight.Bold,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    if (subtitle.isNotBlank()) {
                        Text(
                            text = subtitle,
                            color = Color.White.copy(alpha = 0.82f),
                            fontSize = 11.sp,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
            }
        }
    }
}
