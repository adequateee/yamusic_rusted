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
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material.icons.rounded.FavoriteBorder
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material.icons.rounded.Share
import androidx.compose.material.icons.rounded.Waves
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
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
import io.github.adequateee.yamusicrusted.ui.components.CoverArt
import io.github.adequateee.yamusicrusted.ui.components.TrackContextSheet
import io.github.adequateee.yamusicrusted.ui.components.TrackRow
import io.github.adequateee.yamusicrusted.ui.components.rgbToColor
import io.github.adequateee.yamusicrusted.ui.components.shareUrlIntent
import io.github.adequateee.yamusicrusted.ui.theme.YaMusicColors
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch
import uniffi.yamusic.ArtistPageDto
import uniffi.yamusic.TrackDto

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ArtistScreen(
    artistId: String,
    currentTrackId: String?,
    isPlaying: Boolean,
    bottomContentPadding: Dp,
    onBack: () -> Unit,
    onOpenTarget: (String) -> Unit,
    onSwitchToWave: () -> Unit,
    modifier: Modifier = Modifier,
    yandexLoggedIn: Boolean = true,
    vkLoggedIn: Boolean = false,
) {
    val context = LocalContext.current
    val colors = MaterialTheme.colorScheme
    val scope = rememberCoroutineScope()
    val errorTemplate = stringResource(R.string.artist_error)
    val waveHeader = stringResource(R.string.artist_wave_header)
    val notFoundYandexTemplate = stringResource(R.string.artist_not_found_yandex)
    val notFoundVkTemplate = stringResource(R.string.artist_not_found_vk)

    var page by remember(artistId) { mutableStateOf<ArtistPageDto?>(null) }
    var loading by remember(artistId) { mutableStateOf(true) }
    var refreshing by remember(artistId) { mutableStateOf(false) }
    var error by remember(artistId) { mutableStateOf<String?>(null) }
    var menuTrack by remember { mutableStateOf<TrackDto?>(null) }
    var followed by remember(artistId) { mutableStateOf(false) }
    var followBusy by remember(artistId) { mutableStateOf(false) }
    var findingOther by remember(artistId) { mutableStateOf(false) }

    suspend fun load(forceRefresh: Boolean) {
        if (forceRefresh) {
            refreshing = true
        } else if (page == null) {
            loading = true
        }
        error = null
        try {
            val loaded = CatalogRepository.getArtistPage(artistId, forceRefresh)
            page = loaded
            if (loaded.isVk) {
                followed = loaded.followed == true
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

    LaunchedEffect(artistId) {
        load(forceRefresh = false)
    }

    val loadedPage = page
    val isVk = loadedPage?.isVk == true || artistId.startsWith("vk:")
    val accent = rgbToColor(loadedPage?.accentRgb)
        ?: if (isVk) YaMusicColors.VkBlue else YaMusicColors.YandexYellow
    val onAccent = if (isVk) Color.White else Color(0xFF141414)
    val popularIds = remember(loadedPage?.popularTracks) {
        loadedPage?.popularTracks?.map { it.id }.orEmpty()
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
                        verticalArrangement = Arrangement.spacedBy(18.dp),
                    ) {
                        item(key = "header") {
                            Box(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .background(
                                        Brush.verticalGradient(
                                            listOf(
                                                accent.copy(alpha = 0.5f),
                                                accent.copy(alpha = 0.14f),
                                                colors.background,
                                            ),
                                        ),
                                    )
                                    .statusBarsPadding()
                                    .padding(bottom = 10.dp),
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
                                            IconButton(onClick = { scope.launch { load(forceRefresh = true) } }) {
                                                Icon(
                                                    imageVector = Icons.Rounded.Refresh,
                                                    contentDescription = stringResource(R.string.common_refresh),
                                                    tint = colors.onBackground,
                                                )
                                            }
                                            IconButton(
                                                onClick = {
                                                    val url = loadedPage.shareUrl.ifBlank {
                                                        runCatching {
                                                            CatalogRepository.shareUrl("artist", artistId)
                                                        }.getOrDefault("")
                                                    }
                                                    shareUrlIntent(context, url, loadedPage.name)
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
                                        coverUrl = loadedPage.coverUrl,
                                        contentDescription = loadedPage.name,
                                        isArtist = true,
                                        accentColor = rgbToColor(loadedPage.accentRgb),
                                        placeholderIconSize = 60.dp,
                                        modifier = Modifier
                                            .size(168.dp)
                                            .clip(CircleShape),
                                    )

                                    Spacer(modifier = Modifier.height(14.dp))

                                    Text(
                                        text = loadedPage.name,
                                        color = colors.onBackground,
                                        fontSize = 26.sp,
                                        fontWeight = FontWeight.Bold,
                                        textAlign = TextAlign.Center,
                                        maxLines = 2,
                                        overflow = TextOverflow.Ellipsis,
                                        modifier = Modifier.padding(horizontal = 24.dp),
                                    )

                                    Spacer(modifier = Modifier.height(16.dp))

                                    Row(
                                        modifier = Modifier
                                            .fillMaxWidth()
                                            .padding(horizontal = 16.dp),
                                        horizontalArrangement = Arrangement.spacedBy(10.dp),
                                    ) {
                                        Button(
                                            onClick = {
                                                CatalogRepository.playList(
                                                    kind = "artist",
                                                    id = loadedPage.id,
                                                    title = loadedPage.name,
                                                    trackIds = popularIds,
                                                    startIndex = 0,
                                                )
                                            },
                                            enabled = popularIds.isNotEmpty(),
                                            shape = RoundedCornerShape(999.dp),
                                            colors = ButtonDefaults.buttonColors(
                                                containerColor = accent,
                                                contentColor = onAccent,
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
                                                text = stringResource(R.string.artist_popular),
                                                fontWeight = FontWeight.SemiBold,
                                                maxLines = 1,
                                            )
                                        }

                                        if (isVk) {
                                            FilledTonalButton(
                                                enabled = !followBusy,
                                                onClick = {
                                                    val next = !followed
                                                    followed = next
                                                    followBusy = true
                                                    scope.launch {
                                                        runCatching {
                                                            CatalogRepository.toggleVkArtistFollow(loadedPage.id, next)
                                                        }.onFailure { err ->
                                                            followed = !next
                                                            Toast.makeText(
                                                                context,
                                                                err.message ?: err::class.java.simpleName,
                                                                Toast.LENGTH_SHORT,
                                                            ).show()
                                                        }
                                                        followBusy = false
                                                    }
                                                },
                                                shape = RoundedCornerShape(999.dp),
                                                modifier = Modifier
                                                    .weight(1f)
                                                    .height(46.dp),
                                            ) {
                                                Icon(
                                                    imageVector = if (followed) Icons.Rounded.Favorite else Icons.Rounded.FavoriteBorder,
                                                    contentDescription = null,
                                                    modifier = Modifier.size(18.dp),
                                                )
                                                Spacer(modifier = Modifier.width(6.dp))
                                                Text(
                                                    text = stringResource(if (followed) R.string.artist_following else R.string.artist_follow),
                                                    fontWeight = FontWeight.SemiBold,
                                                    maxLines = 1,
                                                    overflow = TextOverflow.Ellipsis,
                                                )
                                            }
                                        } else {
                                            FilledTonalButton(
                                                onClick = {
                                                    CatalogRepository.startSeed(
                                                        station = "artist:$artistId",
                                                        header = waveHeader,
                                                        title = loadedPage.name,
                                                    )
                                                    onSwitchToWave()
                                                },
                                                shape = RoundedCornerShape(999.dp),
                                                modifier = Modifier
                                                    .weight(1f)
                                                    .height(46.dp),
                                            ) {
                                                Icon(
                                                    imageVector = Icons.Rounded.Waves,
                                                    contentDescription = null,
                                                    modifier = Modifier.size(18.dp),
                                                )
                                                Spacer(modifier = Modifier.width(6.dp))
                                                Text(
                                                    text = stringResource(R.string.common_artist_wave),
                                                    fontWeight = FontWeight.SemiBold,
                                                    maxLines = 1,
                                                    overflow = TextOverflow.Ellipsis,
                                                )
                                            }
                                        }
                                    }

                                    val canFindOther = loadedPage.name.isNotBlank() &&
                                        if (isVk) yandexLoggedIn else vkLoggedIn
                                    if (canFindOther) {
                                        Spacer(modifier = Modifier.height(10.dp))
                                        OutlinedButton(
                                            enabled = !findingOther,
                                            onClick = {
                                                val targetVk = !isVk
                                                findingOther = true
                                                scope.launch {
                                                    val res = runCatching {
                                                        CatalogRepository.findArtistInOtherService(
                                                            name = loadedPage.name,
                                                            targetVk = targetVk,
                                                        )
                                                    }
                                                    findingOther = false
                                                    res.onSuccess { foundId ->
                                                        if (foundId.isNullOrBlank()) {
                                                            val tpl = if (targetVk) notFoundVkTemplate else notFoundYandexTemplate
                                                            Toast.makeText(
                                                                context,
                                                                String.format(tpl, loadedPage.name),
                                                                Toast.LENGTH_SHORT,
                                                            ).show()
                                                        } else {
                                                            val target = if (targetVk) {
                                                                "vk:artist:${foundId.removePrefix("vk:")}"
                                                            } else {
                                                                "artist:$foundId"
                                                            }
                                                            onOpenTarget(target)
                                                        }
                                                    }.onFailure { err ->
                                                        Toast.makeText(
                                                            context,
                                                            err.message ?: err::class.java.simpleName,
                                                            Toast.LENGTH_SHORT,
                                                        ).show()
                                                    }
                                                }
                                            },
                                            shape = RoundedCornerShape(999.dp),
                                            modifier = Modifier
                                                .fillMaxWidth()
                                                .padding(horizontal = 16.dp)
                                                .height(40.dp),
                                        ) {
                                            Icon(
                                                imageVector = Icons.Rounded.Search,
                                                contentDescription = null,
                                                modifier = Modifier.size(18.dp),
                                            )
                                            Spacer(modifier = Modifier.width(6.dp))
                                            Text(
                                                text = stringResource(
                                                    if (isVk) R.string.artist_find_in_yandex else R.string.artist_find_in_vk,
                                                ),
                                                fontWeight = FontWeight.Medium,
                                                maxLines = 1,
                                            )
                                        }
                                    }
                                }
                            }
                        }

                        if (loadedPage.popularTracks.isNotEmpty()) {
                            item(key = "popular_header") {
                                SectionHeader(
                                    title = stringResource(R.string.artist_popular),
                                    count = loadedPage.popularTracks.size,
                                )
                            }
                            itemsIndexed(
                                items = loadedPage.popularTracks,
                                key = { idx, tr -> "pop_${idx}_${tr.id}" },
                            ) { idx, track ->
                                TrackRow(
                                    track = track,
                                    isCurrent = track.id == currentTrackId,
                                    isPlaying = isPlaying,
                                    onClick = {
                                        CatalogRepository.playList(
                                            kind = "artist",
                                            id = loadedPage.id,
                                            title = loadedPage.name,
                                            trackIds = popularIds,
                                            startIndex = idx,
                                        )
                                    },
                                    onMenuClick = { menuTrack = track },
                                )
                            }
                        } else if (
                            loadedPage.albums.isEmpty() &&
                            loadedPage.singles.isEmpty() &&
                            loadedPage.similarArtists.isEmpty()
                        ) {
                            item(key = "artist_empty") {
                                EmptyState(message = stringResource(R.string.artist_empty))
                            }
                        }

                        if (loadedPage.albums.isNotEmpty()) {
                            item(key = "albums") {
                                Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                                    SectionHeader(title = stringResource(R.string.artist_albums))
                                    CardShelf(
                                        cards = loadedPage.albums,
                                        onCardClick = { if (it.target.isNotBlank()) onOpenTarget(it.target) },
                                    )
                                }
                            }
                        }

                        if (loadedPage.singles.isNotEmpty()) {
                            item(key = "singles") {
                                Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                                    SectionHeader(title = stringResource(R.string.artist_singles))
                                    CardShelf(
                                        cards = loadedPage.singles,
                                        onCardClick = { if (it.target.isNotBlank()) onOpenTarget(it.target) },
                                    )
                                }
                            }
                        }

                        if (loadedPage.similarArtists.isNotEmpty()) {
                            item(key = "similar") {
                                Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                                    SectionHeader(title = stringResource(R.string.artist_similar))
                                    CardShelf(
                                        cards = loadedPage.similarArtists,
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

    menuTrack?.let { selected ->
        TrackContextSheet(
            track = selected,
            onDismiss = { menuTrack = null },
            onOpenTarget = onOpenTarget,
        )
    }
}
