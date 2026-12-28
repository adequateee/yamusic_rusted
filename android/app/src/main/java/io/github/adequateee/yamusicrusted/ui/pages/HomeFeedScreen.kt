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
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.PlayArrow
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
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import coil3.compose.AsyncImage
import io.github.adequateee.yamusicrusted.R
import io.github.adequateee.yamusicrusted.core.CatalogRepository
import io.github.adequateee.yamusicrusted.ui.components.CoverArt
import io.github.adequateee.yamusicrusted.ui.components.TrackContextSheet
import io.github.adequateee.yamusicrusted.ui.components.TrackRow
import io.github.adequateee.yamusicrusted.ui.components.rgbToColor
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch
import uniffi.yamusic.CardDto
import uniffi.yamusic.HomeFeedDto
import uniffi.yamusic.SectionDto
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
    val isDark = colors.background.luminance() < 0.5f
    val scope = rememberCoroutineScope()
    val errorTemplate = stringResource(R.string.home_error)

    var feed by remember { mutableStateOf<HomeFeedDto?>(null) }
    var loading by remember { mutableStateOf(true) }
    var refreshing by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    var menuTrack by remember { mutableStateOf<TrackDto?>(null) }
    val selectedTabs = remember { mutableStateMapOf<String, Int>() }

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
                    val sections = loadedFeed.sections.filter {
                        it.cards.isNotEmpty() || it.tabs.isNotEmpty() || it.tracks.isNotEmpty()
                    }
                    if (sections.isEmpty()) {
                        EmptyState(message = stringResource(R.string.home_empty))
                    } else {
                        LazyColumn(
                            modifier = Modifier.fillMaxSize(),
                            contentPadding = PaddingValues(top = 4.dp, bottom = bottomContentPadding + 16.dp),
                            verticalArrangement = Arrangement.spacedBy(22.dp),
                        ) {
                            itemsIndexed(
                                items = sections,
                                key = { index, sec -> "${index}_${sec.id}" },
                            ) { _, section ->
                                HomeSectionBlock(
                                    section = section,
                                    isDark = isDark,
                                    selectedTab = selectedTabs[section.id] ?: 0,
                                    onSelectTab = { selectedTabs[section.id] = it },
                                    currentTrackId = currentTrackId,
                                    isPlaying = isPlaying,
                                    onOpenTarget = onOpenTarget,
                                    onTrackMenu = { menuTrack = it },
                                )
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

@Composable
private fun HomeSectionBlock(
    section: SectionDto,
    isDark: Boolean,
    selectedTab: Int,
    onSelectTab: (Int) -> Unit,
    currentTrackId: String?,
    isPlaying: Boolean,
    onOpenTarget: (String) -> Unit,
    onTrackMenu: (TrackDto) -> Unit,
) {
    val isQuickRow = section.kind == "LIKES_AND_HISTORY"
    val isWaveBanner = section.kind in setOf(
        "SETS_BY_WAVES",
        "WAVES",
        "EDITORIAL_WAVES",
        "META_TAG_WAVE",
        "NEUROMUSIC",
    )

    if (isQuickRow && section.cards.isNotEmpty()) {
        // Компактные горизонтальные плашки сверху — 2 карточки ровно помещаются в ширину экрана
        if (section.cards.size <= 2) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 16.dp),
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                section.cards.forEach { card ->
                    CompactQuickTile(
                        card = card,
                        isDark = isDark,
                        onClick = { if (card.target.isNotBlank()) onOpenTarget(card.target) },
                        modifier = Modifier.weight(1f),
                    )
                }
            }
        } else {
            LazyRow(
                modifier = Modifier.fillMaxWidth(),
                contentPadding = PaddingValues(horizontal = 16.dp),
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                itemsIndexed(
                    items = section.cards,
                    key = { i, c -> "${i}_${c.target}_${c.title}" },
                ) { _, card ->
                    CompactQuickTile(
                        card = card,
                        isDark = isDark,
                        onClick = { if (card.target.isNotBlank()) onOpenTarget(card.target) },
                        modifier = Modifier.width(190.dp),
                    )
                }
            }
        }
        return
    }

    val activeCards = if (section.tabs.isNotEmpty()) {
        val safeIdx = selectedTab.coerceIn(0, section.tabs.lastIndex)
        section.tabs[safeIdx].cards
    } else {
        section.cards
    }

    Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
        if (section.title.isNotBlank() || section.tabs.size > 1) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 16.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                if (section.title.isNotBlank()) {
                    Text(
                        text = section.title,
                        color = MaterialTheme.colorScheme.onBackground,
                        fontSize = 20.sp,
                        fontWeight = FontWeight.Bold,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                if (section.tabs.size > 1) {
                    LazyRow(
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                        modifier = Modifier.weight(1f),
                    ) {
                        itemsIndexed(section.tabs) { idx, tab ->
                            val active = idx == selectedTab.coerceIn(0, section.tabs.lastIndex)
                            Text(
                                text = tab.title,
                                color = if (active) {
                                    if (isDark) Color.White else Color(0xFF141414)
                                } else {
                                    MaterialTheme.colorScheme.onSurfaceVariant
                                },
                                fontSize = 12.sp,
                                fontWeight = if (active) FontWeight.Bold else FontWeight.Medium,
                                modifier = Modifier
                                    .clip(RoundedCornerShape(999.dp))
                                    .background(
                                        if (active) {
                                            if (isDark) Color(0xFF2A2A2F) else Color(0xFFE5E3DD)
                                        } else {
                                            Color.Transparent
                                        },
                                    )
                                    .clickable { onSelectTab(idx) }
                                    .padding(horizontal = 11.dp, vertical = 5.dp),
                            )
                        }
                    }
                }
            }
        }

        if (activeCards.isNotEmpty()) {
            if (isWaveBanner) {
                LazyRow(
                    modifier = Modifier.fillMaxWidth(),
                    contentPadding = PaddingValues(horizontal = 16.dp),
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    itemsIndexed(
                        items = activeCards,
                        key = { i, c -> "${i}_${c.target}_${c.title}" },
                    ) { _, card ->
                        WaveBannerCard(
                            card = card,
                            onClick = { if (card.target.isNotBlank()) onOpenTarget(card.target) },
                        )
                    }
                }
            } else {
                CardShelf(
                    cards = activeCards,
                    onCardClick = { card ->
                        if (card.target.isNotBlank()) {
                            onOpenTarget(card.target)
                        }
                    },
                )
            }
        }

        if (section.tracks.isNotEmpty()) {
            val trackIds = remember(section.tracks) { section.tracks.map { it.id } }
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
                        onMenuClick = { onTrackMenu(track) },
                    )
                }
            }
        }
    }
}

@Composable
private fun CompactQuickTile(
    card: CardDto,
    isDark: Boolean,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val bg = if (isDark) Color(0xFF141418) else Color(0xFFF3F2EE)
    val coverUrl = card.coverUrl?.takeIf { it.isNotBlank() } ?: card.secondaryCoverUrl
    Row(
        modifier = modifier
            .height(58.dp)
            .clip(RoundedCornerShape(14.dp))
            .background(bg)
            .clickable(onClick = onClick)
            .padding(horizontal = 8.dp, vertical = 7.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        CoverArt(
            coverUrl = coverUrl,
            contentDescription = card.title,
            modifier = Modifier
                .size(44.dp)
                .clip(RoundedCornerShape(10.dp)),
        )
        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = card.title,
                color = MaterialTheme.colorScheme.onSurface,
                fontSize = 14.sp,
                fontWeight = FontWeight.Bold,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            if (card.subtitle.isNotBlank()) {
                Text(
                    text = card.subtitle,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    fontSize = 12.sp,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
    }
}

@Composable
private fun WaveBannerCard(
    card: CardDto,
    onClick: () -> Unit,
) {
    val bg1 = rgbToColor(card.bgRgb) ?: Color(0xFF6B5B3E)
    val bg2 = rgbToColor(card.bg2Rgb) ?: bg1.copy(alpha = 0.65f)
    val fg = rgbToColor(card.fgRgb) ?: Color.White
    val imgUrl = card.coverUrl?.takeIf { it.isNotBlank() }

    Box(
        modifier = Modifier
            .width(228.dp)
            .height(66.dp)
            .clip(RoundedCornerShape(16.dp))
            .background(
                Brush.linearGradient(
                    listOf(
                        bg1.copy(alpha = 0.96f),
                        bg2.copy(alpha = 0.72f),
                        bg1.copy(alpha = 0.88f),
                    ),
                ),
            )
            .clickable(onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        if (imgUrl != null) {
            AsyncImage(
                model = imgUrl,
                contentDescription = null,
                contentScale = ContentScale.Crop,
                modifier = Modifier.fillMaxSize(),
            )
            Box(
                modifier = Modifier
                    .fillMaxSize()
                    .background(Color.Black.copy(alpha = 0.24f)),
            )
        } else {
            Box(
                modifier = Modifier
                    .fillMaxSize()
                    .background(
                        Brush.linearGradient(
                            0f to Color.White.copy(alpha = 0.14f),
                            0.5f to Color.Transparent,
                            1f to Color.Black.copy(alpha = 0.18f),
                        ),
                    ),
            )
        }
        Column(
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.Center,
            modifier = Modifier.padding(horizontal = 16.dp),
        ) {
            if (card.extra.isNotBlank()) {
                Text(
                    text = card.extra,
                    color = fg.copy(alpha = 0.88f),
                    fontSize = 11.sp,
                    fontWeight = FontWeight.Medium,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                Icon(
                    imageVector = Icons.Rounded.PlayArrow,
                    contentDescription = null,
                    tint = fg,
                    modifier = Modifier.size(18.dp),
                )
                Text(
                    text = card.title,
                    color = fg,
                    fontSize = 17.sp,
                    fontWeight = FontWeight.ExtraBold,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
    }
}
