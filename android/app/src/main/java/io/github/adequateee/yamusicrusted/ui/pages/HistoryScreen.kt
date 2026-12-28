package io.github.adequateee.yamusicrusted.ui.pages

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material.icons.rounded.History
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
import uniffi.yamusic.HistoryDayDto
import uniffi.yamusic.TrackDto

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun HistoryScreen(
    currentTrackId: String?,
    isPlaying: Boolean,
    bottomContentPadding: Dp,
    onBack: () -> Unit,
    onOpenTarget: (String) -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = MaterialTheme.colorScheme
    val scope = rememberCoroutineScope()
    val errorTemplate = stringResource(R.string.history_error)

    var days by remember { mutableStateOf<List<HistoryDayDto>?>(null) }
    var loading by remember { mutableStateOf(true) }
    var refreshing by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    var menuTrack by remember { mutableStateOf<TrackDto?>(null) }

    suspend fun load(forceRefresh: Boolean) {
        if (forceRefresh) {
            refreshing = true
        } else if (days == null) {
            loading = true
        }
        error = null
        try {
            days = CatalogRepository.getHistoryPage(forceRefresh = forceRefresh)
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
                .padding(horizontal = 4.dp, vertical = 6.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                IconButton(onClick = onBack) {
                    Icon(
                        imageVector = Icons.AutoMirrored.Rounded.ArrowBack,
                        contentDescription = stringResource(R.string.common_back),
                        tint = colors.onBackground,
                    )
                }
                Text(
                    text = stringResource(R.string.history_title),
                    color = colors.onBackground,
                    fontSize = 22.sp,
                    fontWeight = FontWeight.Bold,
                )
            }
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
            val loadedDays = days
            when {
                loading && loadedDays == null -> LoadingState()
                error != null && loadedDays == null -> ErrorState(
                    message = error.orEmpty(),
                    onRetry = { scope.launch { load(forceRefresh = true) } },
                )
                loadedDays.isNullOrEmpty() -> EmptyState(
                    message = stringResource(R.string.history_empty),
                    icon = Icons.Rounded.History,
                )
                else -> {
                    val nonEmptyDays = loadedDays.filter { it.tracks.isNotEmpty() }
                    if (nonEmptyDays.isEmpty()) {
                        EmptyState(
                            message = stringResource(R.string.history_empty),
                            icon = Icons.Rounded.History,
                        )
                    } else {
                        LazyColumn(
                            modifier = Modifier.fillMaxSize(),
                            contentPadding = PaddingValues(top = 6.dp, bottom = bottomContentPadding + 16.dp),
                        ) {
                            nonEmptyDays.forEachIndexed { dayIndex, day ->
                                item(key = "day_header_${dayIndex}_${day.title}") {
                                    Column(
                                        modifier = Modifier
                                            .fillMaxWidth()
                                            .padding(start = 16.dp, end = 16.dp, top = 14.dp, bottom = 6.dp),
                                    ) {
                                        Text(
                                            text = day.title,
                                            color = colors.onBackground,
                                            fontSize = 18.sp,
                                            fontWeight = FontWeight.Bold,
                                        )
                                        if (day.subtitle.isNotBlank()) {
                                            Text(
                                                text = day.subtitle,
                                                color = colors.onSurfaceVariant,
                                                fontSize = 12.sp,
                                            )
                                        }
                                    }
                                }

                                val dayTrackIds = day.tracks.map { it.id }
                                itemsIndexed(
                                    items = day.tracks,
                                    key = { trackIdx, track -> "d${dayIndex}_t${trackIdx}_${track.id}" },
                                ) { trackIdx, track ->
                                    TrackRow(
                                        track = track,
                                        isCurrent = track.id == currentTrackId,
                                        isPlaying = isPlaying,
                                        onClick = {
                                            CatalogRepository.playList(
                                                kind = "tracks",
                                                id = "history_$dayIndex",
                                                title = day.title,
                                                trackIds = dayTrackIds,
                                                startIndex = trackIdx,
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
    }

    menuTrack?.let { selected ->
        TrackContextSheet(
            track = selected,
            onDismiss = { menuTrack = null },
            onOpenTarget = onOpenTarget,
        )
    }
}
