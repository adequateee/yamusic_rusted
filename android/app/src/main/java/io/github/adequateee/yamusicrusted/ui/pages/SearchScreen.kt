package io.github.adequateee.yamusicrusted.ui.pages

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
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
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.History
import androidx.compose.material.icons.rounded.Mic
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material3.FilterChip
import androidx.compose.material3.FilterChipDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.adequateee.yamusicrusted.R
import io.github.adequateee.yamusicrusted.core.CatalogRepository
import io.github.adequateee.yamusicrusted.ui.components.CoverArt
import io.github.adequateee.yamusicrusted.ui.components.TrackContextSheet
import io.github.adequateee.yamusicrusted.ui.components.TrackRow
import io.github.adequateee.yamusicrusted.ui.theme.YaMusicColors
import java.util.Locale
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.delay
import uniffi.yamusic.CardDto
import uniffi.yamusic.SearchExploreDto
import uniffi.yamusic.SearchResultDto
import uniffi.yamusic.TrackDto

private enum class SearchFilter {
    ALL,
    YANDEX,
    VK,
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun SearchScreen(
    currentTrackId: String?,
    isPlaying: Boolean,
    bottomContentPadding: Dp,
    onOpenTarget: (String) -> Unit,
    modifier: Modifier = Modifier,
    initialQuery: String = "",
    initialQueryToken: Int = 0,
    onConsumeInitialQuery: () -> Unit = {},
    onOpenRecognize: () -> Unit = {},
) {
    val colors = MaterialTheme.colorScheme
    val focusManager = LocalFocusManager.current
    val searchErrorTemplate = stringResource(R.string.search_error)
    val isRu = remember { Locale.getDefault().language == "ru" }

    var query by rememberSaveable { mutableStateOf(initialQuery) }
    var filter by rememberSaveable { mutableStateOf(SearchFilter.ALL) }
    var explore by remember { mutableStateOf<SearchExploreDto?>(null) }
    var exploreLoading by remember { mutableStateOf(true) }
    var exploreError by remember { mutableStateOf<String?>(null) }
    var exploreReloadKey by remember { mutableIntStateOf(0) }

    var result by remember { mutableStateOf<SearchResultDto?>(null) }
    var searchLoading by remember { mutableStateOf(false) }
    var searchError by remember { mutableStateOf<String?>(null) }
    var searchReloadKey by remember { mutableIntStateOf(0) }
    var menuTrack by remember { mutableStateOf<TrackDto?>(null) }

    LaunchedEffect(initialQuery, initialQueryToken) {
        if (initialQuery.isNotBlank()) {
            query = initialQuery
            searchReloadKey++
            onConsumeInitialQuery()
        }
    }

    LaunchedEffect(exploreReloadKey) {
        exploreLoading = true
        exploreError = null
        try {
            explore = CatalogRepository.getSearchExplore(forceRefresh = exploreReloadKey > 0)
        } catch (e: CancellationException) {
            throw e
        } catch (t: Throwable) {
            exploreError = String.format(searchErrorTemplate, t.message ?: t::class.java.simpleName)
        } finally {
            exploreLoading = false
        }
    }

    LaunchedEffect(query, searchReloadKey) {
        val trimmed = query.trim()
        if (trimmed.isEmpty()) {
            result = null
            searchLoading = false
            searchError = null
            return@LaunchedEffect
        }
        searchLoading = true
        searchError = null
        delay(350L)
        try {
            result = CatalogRepository.search(trimmed)
        } catch (e: CancellationException) {
            throw e
        } catch (t: Throwable) {
            searchError = String.format(searchErrorTemplate, t.message ?: t::class.java.simpleName)
        } finally {
            searchLoading = false
        }
    }

    val trimmedQuery = query.trim()

    Column(
        modifier = modifier
            .fillMaxSize()
            .background(colors.background)
            .statusBarsPadding(),
    ) {
        Text(
            text = stringResource(R.string.search_title),
            color = colors.onBackground,
            fontSize = 26.sp,
            fontWeight = FontWeight.Bold,
            modifier = Modifier.padding(start = 16.dp, end = 16.dp, top = 10.dp, bottom = 8.dp),
        )

        OutlinedTextField(
            value = query,
            onValueChange = { query = it },
            placeholder = {
                Text(
                    text = stringResource(R.string.search_placeholder),
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            },
            leadingIcon = {
                Icon(
                    imageVector = Icons.Rounded.Search,
                    contentDescription = null,
                    tint = colors.onSurfaceVariant,
                )
            },
            trailingIcon = {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    if (query.isNotEmpty()) {
                        IconButton(onClick = { query = "" }) {
                            Icon(
                                imageVector = Icons.Rounded.Close,
                                contentDescription = stringResource(R.string.search_clear),
                                tint = colors.onSurfaceVariant,
                            )
                        }
                    }
                    IconButton(onClick = onOpenRecognize) {
                        Icon(
                            imageVector = Icons.Rounded.Mic,
                            contentDescription = if (isRu) "Распознать музыку" else "Recognize music",
                            tint = YaMusicColors.YandexYellow,
                        )
                    }
                }
            },
            singleLine = true,
            shape = RoundedCornerShape(14.dp),
            colors = OutlinedTextFieldDefaults.colors(
                focusedContainerColor = colors.surfaceContainerHigh,
                unfocusedContainerColor = colors.surfaceContainerHigh,
                focusedBorderColor = YaMusicColors.YandexYellow.copy(alpha = 0.7f),
                unfocusedBorderColor = Color.Transparent,
                cursorColor = YaMusicColors.YandexYellow,
            ),
            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
            keyboardActions = KeyboardActions(
                onSearch = {
                    focusManager.clearFocus()
                    searchReloadKey++
                },
            ),
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 16.dp),
        )

        if (trimmedQuery.isNotEmpty()) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .horizontalScroll(rememberScrollState())
                    .padding(horizontal = 16.dp, vertical = 8.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                SearchFilterChip(
                    label = stringResource(R.string.search_filter_all),
                    selected = filter == SearchFilter.ALL,
                    accent = YaMusicColors.YandexYellow,
                    onAccent = Color(0xFF141414),
                    onClick = { filter = SearchFilter.ALL },
                )
                SearchFilterChip(
                    label = stringResource(R.string.search_filter_yandex),
                    selected = filter == SearchFilter.YANDEX,
                    accent = YaMusicColors.YandexYellow,
                    onAccent = Color(0xFF141414),
                    onClick = { filter = SearchFilter.YANDEX },
                )
                SearchFilterChip(
                    label = stringResource(R.string.search_filter_vk),
                    selected = filter == SearchFilter.VK,
                    accent = YaMusicColors.VkBlue,
                    onAccent = Color.White,
                    onClick = { filter = SearchFilter.VK },
                )
            }
        } else {
            Spacer(modifier = Modifier.height(10.dp))
        }

        if (trimmedQuery.isEmpty()) {
            val loadedExplore = explore
            when {
                exploreLoading && loadedExplore == null -> LoadingState(modifier = Modifier.weight(1f))
                exploreError != null && loadedExplore == null -> ErrorState(
                    message = exploreError.orEmpty(),
                    onRetry = { exploreReloadKey++ },
                    modifier = Modifier.weight(1f),
                )
                loadedExplore == null || (
                    loadedExplore.history.isEmpty() &&
                        loadedExplore.yandexSections.isEmpty() &&
                        loadedExplore.vkSections.isEmpty()
                    ) -> EmptyState(
                    message = stringResource(R.string.search_empty_explore),
                    icon = Icons.Rounded.Search,
                    modifier = Modifier.weight(1f),
                )
                else -> {
                    LazyColumn(
                        modifier = Modifier.weight(1f),
                        contentPadding = PaddingValues(top = 4.dp, bottom = bottomContentPadding + 16.dp),
                        verticalArrangement = Arrangement.spacedBy(18.dp),
                    ) {
                        if (loadedExplore.history.isNotEmpty()) {
                            item(key = "history_chips") {
                                Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                                    SectionHeader(title = stringResource(R.string.search_history_title))
                                    FlowRow(
                                        modifier = Modifier
                                            .fillMaxWidth()
                                            .padding(horizontal = 16.dp),
                                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                                        verticalArrangement = Arrangement.spacedBy(8.dp),
                                    ) {
                                        loadedExplore.history.forEach { term ->
                                            Surface(
                                                shape = RoundedCornerShape(999.dp),
                                                color = colors.surface,
                                                modifier = Modifier
                                                    .clip(RoundedCornerShape(999.dp))
                                                    .clickable { query = term },
                                            ) {
                                                Row(
                                                    modifier = Modifier.padding(horizontal = 12.dp, vertical = 7.dp),
                                                    verticalAlignment = Alignment.CenterVertically,
                                                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                                                ) {
                                                    Icon(
                                                        imageVector = Icons.Rounded.History,
                                                        contentDescription = null,
                                                        tint = colors.onSurfaceVariant,
                                                        modifier = Modifier.size(15.dp),
                                                    )
                                                    Text(
                                                        text = term,
                                                        color = colors.onSurface,
                                                        fontSize = 13.sp,
                                                        maxLines = 1,
                                                        overflow = TextOverflow.Ellipsis,
                                                    )
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }

                        if (loadedExplore.yandexSections.isNotEmpty()) {
                            item(key = "explore_ya_title") {
                                SectionHeader(title = stringResource(R.string.search_explore_yandex))
                            }
                            itemsIndexed(
                                items = loadedExplore.yandexSections,
                                key = { idx, sec -> "ya_${idx}_${sec.id}" },
                            ) { _, section ->
                                if (section.cards.isNotEmpty() || section.tracks.isNotEmpty()) {
                                    ExploreSectionBlock(
                                        title = section.title,
                                        cards = section.cards,
                                        tracks = section.tracks,
                                        sectionId = section.id,
                                        currentTrackId = currentTrackId,
                                        isPlaying = isPlaying,
                                        onOpenTarget = onOpenTarget,
                                        onMenuClick = { menuTrack = it },
                                    )
                                }
                            }
                        }

                        if (loadedExplore.vkSections.isNotEmpty()) {
                            item(key = "explore_vk_title") {
                                SectionHeader(title = stringResource(R.string.search_explore_vk))
                            }
                            itemsIndexed(
                                items = loadedExplore.vkSections,
                                key = { idx, sec -> "vk_${idx}_${sec.id}" },
                            ) { _, section ->
                                if (section.cards.isNotEmpty() || section.tracks.isNotEmpty()) {
                                    ExploreSectionBlock(
                                        title = section.title,
                                        cards = section.cards,
                                        tracks = section.tracks,
                                        sectionId = section.id,
                                        currentTrackId = currentTrackId,
                                        isPlaying = isPlaying,
                                        onOpenTarget = onOpenTarget,
                                        onMenuClick = { menuTrack = it },
                                    )
                                }
                            }
                        }
                    }
                }
            }
        } else {
            val loaded = result
            val showYandex = filter == SearchFilter.ALL || filter == SearchFilter.YANDEX
            val showVk = filter == SearchFilter.ALL || filter == SearchFilter.VK

            val visibleBest = loaded?.bestCard?.takeIf { card ->
                val isVkCard = card.target.startsWith("vk:")
                (isVkCard && showVk) || (!isVkCard && showYandex)
            }
            val visibleYaTracks = if (showYandex) loaded?.tracks.orEmpty() else emptyList()
            val visibleAlbums = if (showYandex) loaded?.albums.orEmpty() else emptyList()
            val visibleArtists = if (showYandex) loaded?.artists.orEmpty() else emptyList()
            val visiblePlaylists = if (showYandex) loaded?.playlists.orEmpty() else emptyList()
            val visibleVkTracks = if (showVk) loaded?.vkTracks.orEmpty() else emptyList()
            val visibleVkArtists = if (showVk) loaded?.vkArtists.orEmpty() else emptyList()
            val visibleVkPlaylists = if (showVk) loaded?.vkPlaylists.orEmpty() else emptyList()

            val hasAnyResults = visibleBest != null ||
                visibleYaTracks.isNotEmpty() ||
                visibleAlbums.isNotEmpty() ||
                visibleArtists.isNotEmpty() ||
                visiblePlaylists.isNotEmpty() ||
                visibleVkTracks.isNotEmpty() ||
                visibleVkArtists.isNotEmpty() ||
                visibleVkPlaylists.isNotEmpty()

            when {
                searchLoading -> LoadingState(modifier = Modifier.weight(1f))
                searchError != null -> ErrorState(
                    message = searchError.orEmpty(),
                    onRetry = { searchReloadKey++ },
                    modifier = Modifier.weight(1f),
                )
                !hasAnyResults -> EmptyState(
                    message = stringResource(R.string.search_empty_results, trimmedQuery),
                    icon = Icons.Rounded.Search,
                    modifier = Modifier.weight(1f),
                )
                else -> {
                    LazyColumn(
                        modifier = Modifier.weight(1f),
                        contentPadding = PaddingValues(top = 4.dp, bottom = bottomContentPadding + 16.dp),
                        verticalArrangement = Arrangement.spacedBy(18.dp),
                    ) {
                        if (visibleBest != null) {
                            item(key = "best") {
                                Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                                    SectionHeader(title = stringResource(R.string.search_section_best))
                                    BestMatchCard(
                                        card = visibleBest,
                                        onClick = {
                                            if (visibleBest.target.isNotBlank()) {
                                                onOpenTarget(visibleBest.target)
                                            }
                                        },
                                        modifier = Modifier.padding(horizontal = 16.dp),
                                    )
                                }
                            }
                        }

                        if (visibleYaTracks.isNotEmpty()) {
                            item(key = "ya_tracks_header") {
                                SectionHeader(
                                    title = stringResource(R.string.search_section_tracks),
                                    count = visibleYaTracks.size,
                                )
                            }
                            val ids = visibleYaTracks.map { it.id }
                            itemsIndexed(
                                items = visibleYaTracks,
                                key = { idx, tr -> "yat_${idx}_${tr.id}" },
                            ) { idx, track ->
                                TrackRow(
                                    track = track,
                                    isCurrent = track.id == currentTrackId,
                                    isPlaying = isPlaying,
                                    onClick = {
                                        CatalogRepository.playList(
                                            kind = "tracks",
                                            id = "search:$trimmedQuery",
                                            title = trimmedQuery,
                                            trackIds = ids,
                                            startIndex = idx,
                                        )
                                    },
                                    onMenuClick = { menuTrack = track },
                                )
                            }
                        }

                        if (visibleArtists.isNotEmpty()) {
                            item(key = "artists") {
                                Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                                    SectionHeader(title = stringResource(R.string.search_section_artists))
                                    CardShelf(
                                        cards = visibleArtists,
                                        onCardClick = { if (it.target.isNotBlank()) onOpenTarget(it.target) },
                                        cardSize = 132.dp,
                                    )
                                }
                            }
                        }

                        if (visibleAlbums.isNotEmpty()) {
                            item(key = "albums") {
                                Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                                    SectionHeader(title = stringResource(R.string.search_section_albums))
                                    CardShelf(
                                        cards = visibleAlbums,
                                        onCardClick = { if (it.target.isNotBlank()) onOpenTarget(it.target) },
                                    )
                                }
                            }
                        }

                        if (visiblePlaylists.isNotEmpty()) {
                            item(key = "playlists") {
                                Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                                    SectionHeader(title = stringResource(R.string.search_section_playlists))
                                    CardShelf(
                                        cards = visiblePlaylists,
                                        onCardClick = { if (it.target.isNotBlank()) onOpenTarget(it.target) },
                                    )
                                }
                            }
                        }

                        if (visibleVkArtists.isNotEmpty()) {
                            item(key = "vk_artists") {
                                Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                                    SectionHeader(title = stringResource(R.string.search_section_vk_artists))
                                    CardShelf(
                                        cards = visibleVkArtists,
                                        onCardClick = { if (it.target.isNotBlank()) onOpenTarget(it.target) },
                                        cardSize = 132.dp,
                                    )
                                }
                            }
                        }

                        if (visibleVkTracks.isNotEmpty()) {
                            item(key = "vk_tracks_header") {
                                SectionHeader(
                                    title = stringResource(R.string.search_section_vk_tracks),
                                    count = visibleVkTracks.size,
                                )
                            }
                            val ids = visibleVkTracks.map { it.id }
                            itemsIndexed(
                                items = visibleVkTracks,
                                key = { idx, tr -> "vkt_${idx}_${tr.id}" },
                            ) { idx, track ->
                                TrackRow(
                                    track = track,
                                    isCurrent = track.id == currentTrackId,
                                    isPlaying = isPlaying,
                                    onClick = {
                                        CatalogRepository.playList(
                                            kind = "tracks",
                                            id = "search:vk:$trimmedQuery",
                                            title = trimmedQuery,
                                            trackIds = ids,
                                            startIndex = idx,
                                        )
                                    },
                                    onMenuClick = { menuTrack = track },
                                )
                            }
                        }

                        if (visibleVkPlaylists.isNotEmpty()) {
                            item(key = "vk_playlists") {
                                Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                                    SectionHeader(title = stringResource(R.string.search_section_vk_playlists))
                                    CardShelf(
                                        cards = visibleVkPlaylists,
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

    menuTrack?.let { selected ->
        TrackContextSheet(
            track = selected,
            onDismiss = { menuTrack = null },
            onOpenTarget = onOpenTarget,
        )
    }
}

@Composable
private fun SearchFilterChip(
    label: String,
    selected: Boolean,
    accent: Color,
    onAccent: Color,
    onClick: () -> Unit,
) {
    FilterChip(
        selected = selected,
        onClick = onClick,
        label = {
            Text(
                text = label,
                fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Medium,
            )
        },
        shape = RoundedCornerShape(999.dp),
        colors = FilterChipDefaults.filterChipColors(
            selectedContainerColor = accent,
            selectedLabelColor = onAccent,
        ),
    )
}

@Composable
private fun ExploreSectionBlock(
    title: String,
    cards: List<CardDto>,
    tracks: List<TrackDto>,
    sectionId: String,
    currentTrackId: String?,
    isPlaying: Boolean,
    onOpenTarget: (String) -> Unit,
    onMenuClick: (TrackDto) -> Unit,
) {
    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
        if (title.isNotBlank()) {
            SectionHeader(title = title)
        }
        if (cards.isNotEmpty()) {
            CardShelf(
                cards = cards,
                onCardClick = { card ->
                    if (card.target.isNotBlank()) {
                        onOpenTarget(card.target)
                    }
                },
            )
        }
        if (tracks.isNotEmpty()) {
            val ids = remember(tracks) { tracks.map { it.id } }
            Column {
                tracks.forEachIndexed { idx, track ->
                    TrackRow(
                        track = track,
                        isCurrent = track.id == currentTrackId,
                        isPlaying = isPlaying,
                        onClick = {
                            CatalogRepository.playList(
                                kind = "tracks",
                                id = sectionId,
                                title = title,
                                trackIds = ids,
                                startIndex = idx,
                            )
                        },
                        onMenuClick = { onMenuClick(track) },
                    )
                }
            }
        }
    }
}

@Composable
private fun BestMatchCard(
    card: CardDto,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = MaterialTheme.colorScheme
    Surface(
        modifier = modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(16.dp))
            .clickable(onClick = onClick),
        shape = RoundedCornerShape(16.dp),
        color = colors.surface,
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            CoverArt(
                coverUrl = card.coverUrl,
                contentDescription = card.title,
                isVk = card.target.startsWith("vk:"),
                isArtist = card.round,
                placeholderIconSize = 30.dp,
                modifier = Modifier
                    .size(72.dp)
                    .clip(if (card.round) androidx.compose.foundation.shape.CircleShape else RoundedCornerShape(12.dp)),
            )
            Spacer(modifier = Modifier.width(14.dp))
            Column(
                modifier = Modifier.weight(1f),
                verticalArrangement = Arrangement.spacedBy(3.dp),
            ) {
                Text(
                    text = card.title,
                    color = colors.onSurface,
                    fontSize = 18.sp,
                    fontWeight = FontWeight.Bold,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
                if (card.subtitle.isNotBlank()) {
                    Text(
                        text = card.subtitle,
                        color = colors.onSurfaceVariant,
                        fontSize = 13.sp,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        }
    }
}
