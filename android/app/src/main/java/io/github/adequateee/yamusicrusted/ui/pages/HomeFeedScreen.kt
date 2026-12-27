package io.github.adequateee.yamusicrusted.ui.pages

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Refresh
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
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.adequateee.yamusicrusted.R
import io.github.adequateee.yamusicrusted.core.CatalogRepository
import io.github.adequateee.yamusicrusted.ui.components.TrackContextSheet
import io.github.adequateee.yamusicrusted.ui.components.TrackRow
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch
import uniffi.yamusic.HomeFeedDto
import uniffi.yamusic.TrackDto

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun HomeFeedScreen(
    currentTrackId: String?,
    isPlaying: Boolean,
    bottomContentPadding: Dp,
    onOpenTarget: (String) -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = MaterialTheme.colorScheme
    val scope = rememberCoroutineScope()
    val errorTemplate = stringResource(R.string.home_error)

    var feed by remember { mutableStateOf<HomeFeedDto?>(null) }
    var loading by remember { mutableStateOf(true) }
    var refreshing by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    var menuTrack by remember { mutableStateOf<TrackDto?>(null) }

    suspend fun load(forceRefresh: Boolean) {
        if (forceRefresh) {
            refreshing = true
        } else if (feed == null) {
            loading = true
        }
        error = null
        try {
            feed = CatalogRepository.getHomeFeed(forceRefresh = forceRefresh)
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
                text = stringResource(R.string.home_title),
                color = colors.onBackground,
                fontSize = 26.sp,
                fontWeight = FontWeight.Bold,
            )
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
        }

        PullToRefreshBox(
            isRefreshing = refreshing,
            onRefresh = { scope.launch { load(forceRefresh = true) } },
            modifier = Modifier.weight(1f),
        ) {
            val loadedFeed = feed
            when {
                loading && loadedFeed == null -> LoadingState()
                error != null && loadedFeed == null -> ErrorState(
                    message = error.orEmpty(),
                    onRetry = { scope.launch { load(forceRefresh = true) } },
                )
                loadedFeed == null || loadedFeed.sections.isEmpty() -> EmptyState(
                    message = stringResource(R.string.home_empty),
                )
                else -> {
                    val sections = loadedFeed.sections.filter { it.cards.isNotEmpty() || it.tracks.isNotEmpty() }
                    if (sections.isEmpty()) {
                        EmptyState(message = stringResource(R.string.home_empty))
                    } else {
                        LazyColumn(
                            modifier = Modifier.fillMaxSize(),
                            contentPadding = PaddingValues(top = 6.dp, bottom = bottomContentPadding + 16.dp),
                            verticalArrangement = Arrangement.spacedBy(20.dp),
                        ) {
                            itemsIndexed(
                                items = sections,
                                key = { index, sec -> "${index}_${sec.id}" },
                            ) { _, section ->
                                Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                                    if (section.title.isNotBlank()) {
                                        SectionHeader(title = section.title)
                                    }
                                    if (section.cards.isNotEmpty()) {
                                        CardShelf(
                                            cards = section.cards,
                                            onCardClick = { card ->
                                                if (card.target.isNotBlank()) {
                                                    onOpenTarget(card.target)
                                                }
                                            },
                                        )
                                    }
                                    if (section.tracks.isNotEmpty()) {
                                        val trackIds = remember(section.tracks) {
                                            section.tracks.map { it.id }
                                        }
                                        Column {
                                            section.tracks.forEachIndexed { idx, track ->
                                                TrackRow(
                                                    track = track,
                                                    isCurrent = track.id == currentTrackId,
                                                    isPlaying = isPlaying,
                                                    onClick = {
                                                        CatalogRepository.playList(
                                                            kind = "tracks",
                                                            id = section.id,
                                                            title = section.title,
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
                            item(key = "home_end_spacer") {
                                Spacer(modifier = Modifier.height(4.dp))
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
