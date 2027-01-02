package io.github.adequateee.yamusicrusted.ui.pages

import android.widget.Toast
import androidx.compose.foundation.background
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
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material.icons.rounded.Download
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.Share
import androidx.compose.material.icons.rounded.Shuffle
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledTonalButton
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
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.adequateee.yamusicrusted.R
import io.github.adequateee.yamusicrusted.core.CatalogRepository
import io.github.adequateee.yamusicrusted.core.OfflineRepository
import io.github.adequateee.yamusicrusted.core.PlayerRepository
import io.github.adequateee.yamusicrusted.ui.components.CoverArt
import io.github.adequateee.yamusicrusted.ui.components.TrackContextSheet
import io.github.adequateee.yamusicrusted.ui.components.TrackRow
import io.github.adequateee.yamusicrusted.ui.components.rgbToColor
import io.github.adequateee.yamusicrusted.ui.components.shareUrlIntent
import io.github.adequateee.yamusicrusted.ui.theme.YaMusicColors
import java.util.Locale
import kotlin.random.Random
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch
import uniffi.yamusic.TrackDto
import uniffi.yamusic.TrackListPageDto

sealed interface TrackListSource {
    data object Likes : TrackListSource
    data object VkMyAudios : TrackListSource
    data class Album(val id: String) : TrackListSource
    data class Playlist(val uid: String, val kind: String) : TrackListSource
    data class VkPlaylist(
        val ownerId: String,
        val playlistId: String,
        val accessKey: String,
    ) : TrackListSource
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun TrackListScreen(
    source: TrackListSource,
    currentTrackId: String?,
    isPlaying: Boolean,
    bottomContentPadding: Dp,
    onBack: () -> Unit,
    onOpenTarget: (String) -> Unit,
    modifier: Modifier = Modifier,
) {
    val context = LocalContext.current
    val colors = MaterialTheme.colorScheme
    val scope = rememberCoroutineScope()
    val errorTemplate = stringResource(R.string.tracklist_error)
    val isRu = remember { Locale.getDefault().language == "ru" }

    var page by remember(source) { mutableStateOf<TrackListPageDto?>(null) }
    var loading by remember(source) { mutableStateOf(true) }
    var refreshing by remember(source) { mutableStateOf(false) }
    var error by remember(source) { mutableStateOf<String?>(null) }
    var menuTrack by remember { mutableStateOf<TrackDto?>(null) }

    suspend fun load(forceRefresh: Boolean) {
        if (forceRefresh) {
            refreshing = true
        } else if (page == null) {
            loading = true
        }
        error = null
        try {
            page = when (source) {
                is TrackListSource.Likes -> CatalogRepository.getLikesPage(forceRefresh)
                is TrackListSource.VkMyAudios -> CatalogRepository.getVkAudiosPage(forceRefresh)
                is TrackListSource.Album -> CatalogRepository.getAlbumPage(source.id, forceRefresh)
                is TrackListSource.Playlist -> CatalogRepository.getPlaylistPage(source.uid, source.kind, forceRefresh)
                is TrackListSource.VkPlaylist -> CatalogRepository.getVkPlaylistPage(
                    ownerId = source.ownerId,
                    playlistId = source.playlistId,
                    accessKey = source.accessKey,
                    forceRefresh = forceRefresh,
                )
            }
        } catch (e: CancellationException) {
            throw e
        } catch (t: Throwable) {
            error = String.format(errorTemplate, t.message ?: t::class.java.simpleName)
        } finally {
            loading = false
            refreshing = false
        }
    }

    LaunchedEffect(source) {
        load(forceRefresh = false)
    }

    val loadedPage = page
    val isVkSource = source is TrackListSource.VkMyAudios ||
        source is TrackListSource.VkPlaylist ||
        (source is TrackListSource.Album && source.id.startsWith("vk:"))
    val accent = rgbToColor(loadedPage?.accentRgb)
        ?: if (isVkSource) YaMusicColors.VkBlue else YaMusicColors.YandexYellow

    val playKind = when (source) {
        is TrackListSource.Likes -> "likes"
        is TrackListSource.VkMyAudios -> "tracks"
        is TrackListSource.Album -> "album"
        is TrackListSource.Playlist -> "playlist"
        is TrackListSource.VkPlaylist -> "playlist"
    }
    val playId = when (source) {
        is TrackListSource.Likes -> "likes"
        is TrackListSource.VkMyAudios -> "vk:my_audios"
        is TrackListSource.Album -> source.id
        is TrackListSource.Playlist -> "${source.uid}:${source.kind}"
        is TrackListSource.VkPlaylist -> "vk:playlist:${source.ownerId}:${source.playlistId}:${source.accessKey}"
    }

    val trackIds = remember(loadedPage?.tracks) {
        loadedPage?.tracks?.map { it.id }.orEmpty()
    }

    Column(
        modifier = modifier
            .fillMaxSize()
            .background(colors.background),
    ) {
        PullToRefreshBox(
            isRefreshing = refreshing,
            onRefresh = { scope.launch { load(forceRefresh = true) } },
            modifier = Modifier.fillMaxSize(),
        ) {
            when {
                loading && loadedPage == null -> {
                    Column(modifier = Modifier.fillMaxSize().statusBarsPadding()) {
                        IconButton(onClick = onBack, modifier = Modifier.padding(4.dp)) {
                            Icon(
                                imageVector = Icons.AutoMirrored.Rounded.ArrowBack,
                                contentDescription = stringResource(R.string.common_back),
                                tint = colors.onBackground,
                            )
                        }
                        LoadingState()
                    }
                }
                error != null && loadedPage == null -> {
                    Column(modifier = Modifier.fillMaxSize().statusBarsPadding()) {
                        IconButton(onClick = onBack, modifier = Modifier.padding(4.dp)) {
                            Icon(
                                imageVector = Icons.AutoMirrored.Rounded.ArrowBack,
                                contentDescription = stringResource(R.string.common_back),
                                tint = colors.onBackground,
                            )
                        }
                        ErrorState(
                            message = error.orEmpty(),
                            onRetry = { scope.launch { load(forceRefresh = true) } },
                        )
                    }
                }
                loadedPage != null -> {
                    LazyColumn(
                        modifier = Modifier.fillMaxSize(),
                        contentPadding = PaddingValues(bottom = bottomContentPadding + 16.dp),
                    ) {
                        item(key = "header") {
                            Box(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .background(
                                        Brush.verticalGradient(
                                            listOf(
                                                accent.copy(alpha = 0.48f),
                                                accent.copy(alpha = 0.14f),
                                                colors.background,
                                            ),
                                        ),
                                    )
                                    .statusBarsPadding()
                                    .padding(bottom = 16.dp),
                            ) {
                                Column(
                                    modifier = Modifier.fillMaxWidth(),
                                    horizontalAlignment = Alignment.CenterHorizontally,
                                ) {
                                    Row(
                                        modifier = Modifier
                                            .fillMaxWidth()
                                            .padding(horizontal = 4.dp, vertical = 4.dp),
                                        horizontalArrangement = Arrangement.SpaceBetween,
                                        verticalAlignment = Alignment.CenterVertically,
                                    ) {
                                        IconButton(onClick = onBack) {
                                            Icon(
                                                imageVector = Icons.AutoMirrored.Rounded.ArrowBack,
                                                contentDescription = stringResource(R.string.common_back),
                                                tint = colors.onBackground,
                                            )
                                        }
                                        Row {
                                            IconButton(
                                                onClick = {
                                                    OfflineRepository.enqueueDownloadCollection(
                                                        context = context,
                                                        key = playId,
                                                        title = loadedPage.title,
                                                        subtitle = loadedPage.subtitle,
                                                        trackIds = trackIds,
                                                    )
                                                    Toast.makeText(
                                                        context,
                                                        if (isRu) {
                                                            "Скачивание добавлено в очередь"
                                                        } else {
                                                            "Download queued"
                                                        },
                                                        Toast.LENGTH_SHORT,
                                                    ).show()
                                                },
                                                enabled = trackIds.isNotEmpty(),
                                            ) {
                                                Icon(
                                                    imageVector = Icons.Rounded.Download,
                                                    contentDescription = if (isRu) {
                                                        "Скачать офлайн"
                                                    } else {
                                                        "Download offline"
                                                    },
                                                    tint = if (trackIds.isNotEmpty()) {
                                                        colors.onBackground
                                                    } else {
                                                        colors.onBackground.copy(alpha = 0.38f)
                                                    },
                                                )
                                            }
                                            IconButton(
                                                onClick = { scope.launch { load(forceRefresh = true) } },
                                            ) {
                                                Icon(
                                                    imageVector = Icons.Rounded.Refresh,
                                                    contentDescription = stringResource(R.string.common_refresh),
                                                    tint = colors.onBackground,
                                                )
                                            }
                                            IconButton(
                                                onClick = {
                                                    val url = loadedPage.shareUrl.ifBlank {
                                                        when (source) {
                                                            is TrackListSource.Album -> runCatching {
                                                                CatalogRepository.shareUrl("album", source.id)
                                                            }.getOrDefault("")
                                                            is TrackListSource.Playlist -> runCatching {
                                                                CatalogRepository.shareUrl(
                                                                    "playlist",
                                                                    source.uid,
                                                                    source.kind,
                                                                )
                                                            }.getOrDefault("")
                                                            else -> ""
                                                        }
                                                    }
                                                    shareUrlIntent(context, url, loadedPage.title)
                                                },
                                            ) {
                                                Icon(
                                                    imageVector = Icons.Rounded.Share,
                                                    contentDescription = stringResource(R.string.common_share),
                                                    tint = colors.onBackground,
                                                )
                                            }
                                        }
                                    }

                                    CoverArt(
                                        coverUrl = loadedPage.coverUrl?.takeIf { it.isNotBlank() }
                                            ?: loadedPage.tracks.firstOrNull()?.coverUrl,
                                        contentDescription = loadedPage.title,
                                        isVk = isVkSource,
                                        accentColor = rgbToColor(loadedPage.accentRgb),
                                        placeholderIconSize = 54.dp,
                                        modifier = Modifier
                                            .size(188.dp)
                                            .clip(RoundedCornerShape(18.dp)),
                                    )

                                    Spacer(modifier = Modifier.height(16.dp))

                                    Text(
                                        text = loadedPage.title,
                                        color = colors.onBackground,
                                        fontSize = 23.sp,
                                        fontWeight = FontWeight.Bold,
                                        textAlign = TextAlign.Center,
                                        maxLines = 2,
                                        overflow = TextOverflow.Ellipsis,
                                        modifier = Modifier.padding(horizontal = 24.dp),
                                    )

                                    val subtitleParts = buildList {
                                        if (loadedPage.subtitle.isNotBlank()) add(loadedPage.subtitle)
                                        if (loadedPage.tracks.isNotEmpty()) {
                                            add(
                                                stringResource(
                                                    R.string.common_tracks_count,
                                                    loadedPage.tracks.size,
                                                ),
                                            )
                                        }
                                    }
                                    if (subtitleParts.isNotEmpty()) {
                                        Spacer(modifier = Modifier.height(4.dp))
                                        Text(
                                            text = subtitleParts.joinToString(" · "),
                                            color = colors.onSurfaceVariant,
                                            fontSize = 13.sp,
                                            textAlign = TextAlign.Center,
                                            maxLines = 2,
                                            overflow = TextOverflow.Ellipsis,
                                            modifier = Modifier.padding(horizontal = 24.dp),
                                        )
                                    }

                                    Spacer(modifier = Modifier.height(16.dp))

                                    Row(
                                        modifier = Modifier
                                            .fillMaxWidth()
                                            .padding(horizontal = 16.dp),
                                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                                    ) {
                                        Button(
                                            onClick = {
                                                PlayerRepository.setShuffle(false)
                                                CatalogRepository.playList(
                                                    kind = playKind,
                                                    id = playId,
                                                    title = loadedPage.title,
                                                    trackIds = trackIds,
                                                    startIndex = 0,
                                                )
                                            },
                                            enabled = trackIds.isNotEmpty(),
                                            shape = RoundedCornerShape(999.dp),
                                            colors = ButtonDefaults.buttonColors(
                                                containerColor = YaMusicColors.YandexYellow,
                                                contentColor = Color(0xFF141414),
                                            ),
                                            modifier = Modifier
                                                .weight(1f)
                                                .height(46.dp),
                                        ) {
                                            Icon(
                                                imageVector = Icons.Rounded.PlayArrow,
                                                contentDescription = null,
                                                modifier = Modifier.size(20.dp),
                                            )
                                            Spacer(modifier = Modifier.width(6.dp))
                                            Text(
                                                text = stringResource(R.string.common_play),
                                                fontWeight = FontWeight.SemiBold,
                                                maxLines = 1,
                                            )
                                        }

                                        FilledTonalButton(
                                            onClick = {
                                                if (trackIds.isNotEmpty()) {
                                                    PlayerRepository.setShuffle(true)
                                                    val start = if (trackIds.size > 1) {
                                                        Random.nextInt(trackIds.size)
                                                    } else {
                                                        0
                                                    }
                                                    CatalogRepository.playList(
                                                        kind = playKind,
                                                        id = playId,
                                                        title = loadedPage.title,
                                                        trackIds = trackIds,
                                                        startIndex = start,
                                                    )
                                                }
                                            },
                                            enabled = trackIds.isNotEmpty(),
                                            shape = RoundedCornerShape(999.dp),
                                            modifier = Modifier
                                                .weight(1f)
                                                .height(46.dp),
                                        ) {
                                            Icon(
                                                imageVector = Icons.Rounded.Shuffle,
                                                contentDescription = null,
                                                modifier = Modifier.size(18.dp),
                                            )
                                            Spacer(modifier = Modifier.width(6.dp))
                                            Text(
                                                text = stringResource(R.string.common_shuffle),
                                                fontWeight = FontWeight.SemiBold,
                                                maxLines = 1,
                                            )
                                        }
                                    }
                                }
                            }
                        }

                        if (loadedPage.tracks.isEmpty()) {
                            item(key = "empty") {
                                EmptyState(message = stringResource(R.string.tracklist_empty))
                            }
                        } else {
                            itemsIndexed(
                                items = loadedPage.tracks,
                                key = { idx, tr -> "${idx}_${tr.id}" },
                            ) { idx, track ->
                                TrackRow(
                                    track = track,
                                    isCurrent = track.id == currentTrackId,
                                    isPlaying = isPlaying,
                                    indexLabel = if (source is TrackListSource.Album) "${idx + 1}" else null,
                                    onClick = {
                                        CatalogRepository.playList(
                                            kind = playKind,
                                            id = playId,
                                            title = loadedPage.title,
                                            trackIds = trackIds,
                                            startIndex = idx,
                                        )
                                    },
                                    onMenuClick = { menuTrack = track },
                                )
                            }
                        }
                    }
                }
            }
        }
    }

    menuTrack?.let { selected ->
        TrackContextSheet(
            track = selected,
            onDismiss = { menuTrack = null },
            onOpenTarget = onOpenTarget,
        )
    }
}
