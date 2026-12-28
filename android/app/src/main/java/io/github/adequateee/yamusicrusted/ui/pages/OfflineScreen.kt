package io.github.adequateee.yamusicrusted.ui.pages

import androidx.compose.foundation.BorderStroke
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
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.DeleteOutline
import androidx.compose.material.icons.rounded.DeleteSweep
import androidx.compose.material.icons.rounded.DownloadForOffline
import androidx.compose.material.icons.rounded.GraphicEq
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Storage
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.adequateee.yamusicrusted.core.OfflineRepository
import io.github.adequateee.yamusicrusted.ui.components.CompactBadge
import io.github.adequateee.yamusicrusted.ui.components.CoverArt
import io.github.adequateee.yamusicrusted.ui.components.formatDurationMs
import io.github.adequateee.yamusicrusted.ui.theme.YaMusicColors
import java.util.Locale
import kotlin.math.roundToInt
import uniffi.yamusic.OfflineCollectionDto
import uniffi.yamusic.OfflineTrackDto

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun OfflineScreen(
    currentTrackId: String?,
    isPlaying: Boolean,
    bottomContentPadding: Dp,
    onBack: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val context = LocalContext.current
    val colors = MaterialTheme.colorScheme
    val isRu = remember { Locale.getDefault().language == "ru" }

    val tracks by OfflineRepository.tracks.collectAsStateWithLifecycle()
    val collections by OfflineRepository.collections.collectAsStateWithLifecycle()
    val storageBytes by OfflineRepository.storageBytes.collectAsStateWithLifecycle()
    val activeStatus by OfflineRepository.activeStatus.collectAsStateWithLifecycle()
    val activeProgress by OfflineRepository.activeProgress.collectAsStateWithLifecycle()

    var showClearDialog by remember { mutableStateOf(false) }
    var collectionToDelete by remember { mutableStateOf<OfflineCollectionDto?>(null) }

    LaunchedEffect(Unit) {
        OfflineRepository.refresh()
    }

    val allTrackIds = remember(tracks) { tracks.map { it.id } }
    val allQueueTitle = if (isRu) "Офлайн-треки" else "Offline tracks"
    val hasContent = tracks.isNotEmpty() || collections.isNotEmpty() || storageBytes > 0L

    Column(
        modifier = modifier
            .fillMaxSize()
            .background(colors.background)
            .statusBarsPadding(),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(start = 4.dp, end = 4.dp, top = 6.dp, bottom = 6.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            IconButton(onClick = onBack) {
                Icon(
                    imageVector = Icons.AutoMirrored.Rounded.ArrowBack,
                    contentDescription = if (isRu) "Назад" else "Back",
                    tint = colors.onBackground,
                )
            }
            Text(
                text = if (isRu) "Офлайн" else "Offline",
                color = colors.onBackground,
                fontSize = 22.sp,
                fontWeight = FontWeight.Bold,
                modifier = Modifier
                    .weight(1f)
                    .padding(start = 4.dp),
            )
            IconButton(
                onClick = { showClearDialog = true },
                enabled = hasContent,
            ) {
                Icon(
                    imageVector = Icons.Rounded.DeleteSweep,
                    contentDescription = if (isRu) "Очистить всё" else "Clear all",
                    tint = if (hasContent) colors.onSurfaceVariant else colors.onSurfaceVariant.copy(alpha = 0.35f),
                )
            }
        }

        PullToRefreshBox(
            isRefreshing = false,
            onRefresh = { OfflineRepository.refresh() },
            modifier = Modifier.weight(1f),
        ) {
            LazyColumn(
                modifier = Modifier.fillMaxSize(),
                contentPadding = PaddingValues(top = 6.dp, bottom = bottomContentPadding + 24.dp),
                verticalArrangement = Arrangement.spacedBy(16.dp),
            ) {
                item(key = "storage_summary") {
                    StorageSummaryCard(
                        storageBytes = storageBytes,
                        tracksCount = tracks.size,
                        collectionsCount = collections.size,
                        isRu = isRu,
                        onPlayAll = {
                            if (allTrackIds.isNotEmpty()) {
                                OfflineRepository.playCollection("all", allQueueTitle, allTrackIds, 0)
                            }
                        },
                        modifier = Modifier.padding(horizontal = 16.dp),
                    )
                }

                val statusText = activeStatus
                if (!statusText.isNullOrBlank()) {
                    item(key = "active_download") {
                        ActiveDownloadBanner(
                            status = statusText,
                            progress = activeProgress,
                            isRu = isRu,
                            onCancel = { OfflineRepository.cancelDownloads(context) },
                            modifier = Modifier.padding(horizontal = 16.dp),
                        )
                    }
                }

                if (tracks.isEmpty() && collections.isEmpty() && statusText.isNullOrBlank()) {
                    item(key = "empty") {
                        EmptyState(
                            message = if (isRu) {
                                "Офлайн-библиотека пуста.\nСкачайте треки, альбомы или плейлисты, чтобы слушать без интернета."
                            } else {
                                "Offline library is empty.\nDownload tracks, albums, or playlists to listen without internet."
                            },
                            icon = Icons.Rounded.DownloadForOffline,
                        )
                    }
                }

                if (collections.isNotEmpty()) {
                    item(key = "collections_header") {
                        SectionHeader(
                            title = if (isRu) "Сохранённые коллекции" else "Saved collections",
                            count = collections.size,
                        )
                    }
                    itemsIndexed(
                        items = collections,
                        key = { _, item -> "col_${item.key}" },
                    ) { _, collection ->
                        OfflineCollectionRow(
                            collection = collection,
                            isRu = isRu,
                            onClick = {
                                if (collection.trackIds.isNotEmpty()) {
                                    OfflineRepository.playCollection(
                                        key = collection.key,
                                        title = collection.title,
                                        trackIds = collection.trackIds,
                                        startIndex = 0,
                                    )
                                }
                            },
                            onDelete = { collectionToDelete = collection },
                        )
                    }
                }

                if (tracks.isNotEmpty()) {
                    item(key = "tracks_header") {
                        SectionHeader(
                            title = if (isRu) "Скачанные треки" else "Downloaded tracks",
                            count = tracks.size,
                        )
                    }
                    itemsIndexed(
                        items = tracks,
                        key = { idx, tr -> "tr_${idx}_${tr.id}" },
                    ) { index, track ->
                        OfflineTrackRow(
                            track = track,
                            isCurrent = track.id == currentTrackId,
                            isPlaying = isPlaying,
                            isRu = isRu,
                            onClick = {
                                OfflineRepository.playCollection(
                                    key = "all",
                                    title = allQueueTitle,
                                    trackIds = allTrackIds,
                                    startIndex = index,
                                )
                            },
                            onDelete = { OfflineRepository.deleteTrack(track.id) },
                        )
                    }
                }
            }
        }
    }

    if (showClearDialog) {
        AlertDialog(
            onDismissRequest = { showClearDialog = false },
            containerColor = colors.surface,
            titleContentColor = colors.onSurface,
            textContentColor = colors.onSurfaceVariant,
            title = {
                Text(
                    text = if (isRu) "Очистить офлайн-хранилище?" else "Clear offline storage?",
                    fontWeight = FontWeight.Bold,
                )
            },
            text = {
                Text(
                    text = if (isRu) {
                        "Все скачанные треки (${tracks.size}) и коллекции будут удалены. Освободится ${formatStorageSize(storageBytes, isRu = true)}."
                    } else {
                        "All downloaded tracks (${tracks.size}) and collections will be removed, freeing ${formatStorageSize(storageBytes, isRu = false)}."
                    },
                )
            },
            confirmButton = {
                TextButton(
                    onClick = {
                        showClearDialog = false
                        OfflineRepository.clearAll()
                    },
                    colors = ButtonDefaults.textButtonColors(contentColor = YaMusicColors.ErrorRed),
                ) {
                    Text(
                        text = if (isRu) "Очистить всё" else "Clear all",
                        fontWeight = FontWeight.SemiBold,
                    )
                }
            },
            dismissButton = {
                TextButton(onClick = { showClearDialog = false }) {
                    Text(text = if (isRu) "Отмена" else "Cancel")
                }
            },
        )
    }

    collectionToDelete?.let { col ->
        AlertDialog(
            onDismissRequest = { collectionToDelete = null },
            containerColor = colors.surface,
            titleContentColor = colors.onSurface,
            textContentColor = colors.onSurfaceVariant,
            title = {
                Text(
                    text = if (isRu) "Удалить коллекцию?" else "Remove collection?",
                    fontWeight = FontWeight.Bold,
                )
            },
            text = {
                Text(
                    text = if (isRu) {
                        "Удалить «${col.title}» и её уникальные треки из офлайна?"
                    } else {
                        "Remove \"${col.title}\" and its exclusive tracks from offline storage?"
                    },
                )
            },
            confirmButton = {
                TextButton(
                    onClick = {
                        collectionToDelete = null
                        OfflineRepository.deleteCollection(col.key, removeExclusive = true)
                    },
                    colors = ButtonDefaults.textButtonColors(contentColor = YaMusicColors.ErrorRed),
                ) {
                    Text(
                        text = if (isRu) "Удалить" else "Remove",
                        fontWeight = FontWeight.SemiBold,
                    )
                }
            },
            dismissButton = {
                TextButton(onClick = { collectionToDelete = null }) {
                    Text(text = if (isRu) "Отмена" else "Cancel")
                }
            },
        )
    }
}

@Composable
private fun StorageSummaryCard(
    storageBytes: Long,
    tracksCount: Int,
    collectionsCount: Int,
    isRu: Boolean,
    onPlayAll: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = MaterialTheme.colorScheme
    Surface(
        modifier = modifier.fillMaxWidth(),
        shape = RoundedCornerShape(16.dp),
        color = colors.surface,
        border = BorderStroke(1.dp, colors.outlineVariant),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 16.dp, vertical = 14.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(
                modifier = Modifier
                    .size(44.dp)
                    .clip(RoundedCornerShape(12.dp))
                    .background(YaMusicColors.GoodGreen.copy(alpha = 0.16f)),
                contentAlignment = Alignment.Center,
            ) {
                Icon(
                    imageVector = Icons.Rounded.Storage,
                    contentDescription = null,
                    tint = YaMusicColors.GoodGreen,
                    modifier = Modifier.size(22.dp),
                )
            }
            Spacer(modifier = Modifier.width(12.dp))
            Column(
                modifier = Modifier.weight(1f),
                verticalArrangement = Arrangement.spacedBy(2.dp),
            ) {
                Text(
                    text = formatStorageSize(storageBytes, isRu),
                    color = colors.onSurface,
                    fontSize = 18.sp,
                    fontWeight = FontWeight.Bold,
                )
                Text(
                    text = if (isRu) {
                        "Треков: $tracksCount · Коллекций: $collectionsCount"
                    } else {
                        "Tracks: $tracksCount · Collections: $collectionsCount"
                    },
                    color = colors.onSurfaceVariant,
                    fontSize = 12.sp,
                )
            }
            if (tracksCount > 0) {
                Surface(
                    shape = RoundedCornerShape(999.dp),
                    color = YaMusicColors.YandexYellow,
                    modifier = Modifier
                        .clip(RoundedCornerShape(999.dp))
                        .clickable(onClick = onPlayAll),
                ) {
                    Row(
                        modifier = Modifier.padding(horizontal = 12.dp, vertical = 8.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(4.dp),
                    ) {
                        Icon(
                            imageVector = Icons.Rounded.PlayArrow,
                            contentDescription = null,
                            tint = Color(0xFF141414),
                            modifier = Modifier.size(18.dp),
                        )
                        Text(
                            text = if (isRu) "Играть" else "Play",
                            color = Color(0xFF141414),
                            fontSize = 13.sp,
                            fontWeight = FontWeight.SemiBold,
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun ActiveDownloadBanner(
    status: String,
    progress: Float,
    isRu: Boolean,
    onCancel: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = MaterialTheme.colorScheme
    val clamped = if (progress.isFinite()) progress.coerceIn(0f, 1f) else 0f
    Surface(
        modifier = modifier.fillMaxWidth(),
        shape = RoundedCornerShape(14.dp),
        color = YaMusicColors.YandexYellow.copy(alpha = 0.12f),
        border = BorderStroke(1.dp, YaMusicColors.YandexYellow.copy(alpha = 0.4f)),
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(start = 14.dp, end = 6.dp, top = 10.dp, bottom = 12.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Column(modifier = Modifier.weight(1f)) {
                    Text(
                        text = status,
                        color = colors.onSurface,
                        fontSize = 13.sp,
                        fontWeight = FontWeight.SemiBold,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    if (clamped > 0f) {
                        Text(
                            text = "${(clamped * 100f).roundToInt()}%",
                            color = colors.onSurfaceVariant,
                            fontSize = 11.sp,
                        )
                    }
                }
                TextButton(
                    onClick = onCancel,
                    colors = ButtonDefaults.textButtonColors(contentColor = colors.onSurface),
                ) {
                    Icon(
                        imageVector = Icons.Rounded.Close,
                        contentDescription = null,
                        modifier = Modifier.size(16.dp),
                    )
                    Spacer(modifier = Modifier.width(4.dp))
                    Text(
                        text = if (isRu) "Отмена" else "Cancel",
                        fontSize = 12.sp,
                        fontWeight = FontWeight.SemiBold,
                    )
                }
            }
            if (clamped > 0f) {
                LinearProgressIndicator(
                    progress = { clamped },
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(end = 8.dp)
                        .height(4.dp)
                        .clip(RoundedCornerShape(999.dp)),
                    color = YaMusicColors.YandexYellow,
                    trackColor = colors.surfaceVariant,
                )
            } else {
                LinearProgressIndicator(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(end = 8.dp)
                        .height(4.dp)
                        .clip(RoundedCornerShape(999.dp)),
                    color = YaMusicColors.YandexYellow,
                    trackColor = colors.surfaceVariant,
                )
            }
        }
    }
}

@Composable
private fun OfflineCollectionRow(
    collection: OfflineCollectionDto,
    isRu: Boolean,
    onClick: () -> Unit,
    onDelete: () -> Unit,
) {
    val colors = MaterialTheme.colorScheme
    val count = collection.trackCount.toInt().takeIf { it > 0 } ?: collection.trackIds.size
    val meta = buildList {
        if (collection.subtitle.isNotBlank()) add(collection.subtitle)
        add(if (isRu) "$count трек." else "$count tracks")
    }.joinToString(" · ")

    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clickable(onClick = onClick)
            .padding(start = 16.dp, end = 4.dp, top = 6.dp, bottom = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        CoverArt(
            coverUrl = collection.coverPath.toLocalCoverUri(),
            contentDescription = collection.title,
            placeholderIconSize = 24.dp,
            modifier = Modifier
                .size(54.dp)
                .clip(RoundedCornerShape(10.dp)),
        )
        Spacer(modifier = Modifier.width(12.dp))
        Column(
            modifier = Modifier.weight(1f),
            verticalArrangement = Arrangement.spacedBy(2.dp),
        ) {
            Text(
                text = collection.title,
                color = colors.onBackground,
                fontSize = 15.sp,
                fontWeight = FontWeight.SemiBold,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                text = meta,
                color = colors.onSurfaceVariant,
                fontSize = 12.sp,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        IconButton(onClick = onDelete) {
            Icon(
                imageVector = Icons.Rounded.DeleteOutline,
                contentDescription = if (isRu) "Удалить коллекцию" else "Delete collection",
                tint = colors.onSurfaceVariant,
            )
        }
    }
}

@Composable
private fun OfflineTrackRow(
    track: OfflineTrackDto,
    isCurrent: Boolean,
    isPlaying: Boolean,
    isRu: Boolean,
    onClick: () -> Unit,
    onDelete: () -> Unit,
) {
    val colors = MaterialTheme.colorScheme
    val displayTitle = if (track.version.isNotBlank()) "${track.title} (${track.version})" else track.title
    val titleColor = if (isCurrent) YaMusicColors.YandexYellow else colors.onBackground

    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clickable(onClick = onClick)
            .padding(start = 16.dp, end = 4.dp, top = 6.dp, bottom = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(
            modifier = Modifier
                .size(48.dp)
                .clip(RoundedCornerShape(8.dp)),
        ) {
            CoverArt(
                coverUrl = track.coverPath.toLocalCoverUri(),
                contentDescription = displayTitle,
                isVk = track.isVk,
                placeholderIconSize = 20.dp,
                modifier = Modifier.fillMaxSize(),
            )
            if (isCurrent) {
                Box(
                    modifier = Modifier
                        .fillMaxSize()
                        .background(Color.Black.copy(alpha = 0.52f)),
                    contentAlignment = Alignment.Center,
                ) {
                    Icon(
                        imageVector = Icons.Rounded.GraphicEq,
                        contentDescription = null,
                        tint = YaMusicColors.YandexYellow,
                        modifier = Modifier.size(if (isPlaying) 22.dp else 18.dp),
                    )
                }
            }
        }

        Spacer(modifier = Modifier.width(12.dp))

        Column(
            modifier = Modifier.weight(1f),
            verticalArrangement = Arrangement.spacedBy(2.dp),
        ) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(5.dp),
            ) {
                Text(
                    text = displayTitle,
                    color = titleColor,
                    fontSize = 15.sp,
                    fontWeight = if (isCurrent) FontWeight.SemiBold else FontWeight.Medium,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f, fill = false),
                )
                if (track.explicit) {
                    CompactBadge(
                        text = "E",
                        backgroundColor = colors.surfaceVariant,
                        contentColor = colors.onSurfaceVariant,
                    )
                }
                if (track.isVk) {
                    CompactBadge(
                        text = "VK",
                        backgroundColor = YaMusicColors.VkBlue,
                        contentColor = Color.White,
                    )
                }
            }
            Text(
                text = track.artists,
                color = colors.onSurfaceVariant,
                fontSize = 13.sp,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                if (track.formatLabel.isNotBlank()) {
                    CompactBadge(
                        text = track.formatLabel.uppercase(Locale.ROOT),
                        backgroundColor = YaMusicColors.GoodGreen.copy(alpha = 0.18f),
                        contentColor = YaMusicColors.GoodGreen,
                    )
                }
                Text(
                    text = formatStorageSize(track.sizeBytes.toLong().coerceAtLeast(0L), isRu),
                    color = colors.onSurfaceVariant,
                    fontSize = 11.sp,
                )
            }
        }

        if (track.durationMs > 0UL) {
            Spacer(modifier = Modifier.width(6.dp))
            Text(
                text = formatDurationMs(track.durationMs),
                color = colors.onSurfaceVariant,
                fontSize = 11.sp,
                fontFamily = FontFamily.Monospace,
            )
        }

        IconButton(
            onClick = onDelete,
            modifier = Modifier.size(40.dp),
        ) {
            Icon(
                imageVector = Icons.Rounded.DeleteOutline,
                contentDescription = if (isRu) "Удалить из офлайна" else "Remove from offline",
                tint = colors.onSurfaceVariant,
                modifier = Modifier.size(20.dp),
            )
        }
    }
}

private fun String?.toLocalCoverUri(): String? {
    val clean = this?.trim().orEmpty()
    if (clean.isEmpty()) return null
    return if (clean.startsWith("file://")) clean else "file://$clean"
}

fun formatStorageSize(bytes: Long, isRu: Boolean = Locale.getDefault().language == "ru"): String {
    val safe = bytes.coerceAtLeast(0L).toDouble()
    val kb = 1024.0
    val mb = kb * 1024.0
    val gb = mb * 1024.0
    return when {
        safe >= gb -> String.format(Locale.US, if (isRu) "%.2f ГБ" else "%.2f GB", safe / gb)
        safe >= mb -> String.format(Locale.US, if (isRu) "%.1f МБ" else "%.1f MB", safe / mb)
        safe >= kb -> String.format(Locale.US, if (isRu) "%.0f КБ" else "%.0f KB", safe / kb)
        else -> if (isRu) "${bytes.coerceAtLeast(0L)} Б" else "${bytes.coerceAtLeast(0L)} B"
    }
}
