package io.github.adequateee.yamusicrusted.ui.components

import android.widget.Toast
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.PlaylistPlay
import androidx.compose.material.icons.automirrored.rounded.QueueMusic
import androidx.compose.material.icons.rounded.Album
import androidx.compose.material.icons.rounded.AudioFile
import androidx.compose.material.icons.rounded.DeleteOutline
import androidx.compose.material.icons.rounded.DownloadForOffline
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material.icons.rounded.FavoriteBorder
import androidx.compose.material.icons.rounded.SaveAlt
import androidx.compose.material.icons.rounded.Share
import androidx.compose.material.icons.rounded.ThumbDownOffAlt
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.adequateee.yamusicrusted.R
import io.github.adequateee.yamusicrusted.core.CatalogRepository
import io.github.adequateee.yamusicrusted.core.OfflineRepository
import io.github.adequateee.yamusicrusted.core.OverridesRepository
import io.github.adequateee.yamusicrusted.ui.theme.AppIcons
import io.github.adequateee.yamusicrusted.ui.theme.YaMusicColors
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import java.util.Locale
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.yamusic.TrackDto

private val exportScope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun TrackContextSheet(
    track: TrackDto,
    onDismiss: () -> Unit,
    onOpenTarget: (String) -> Unit,
) {
    val context = LocalContext.current
    val colors = MaterialTheme.colorScheme
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    val isRu = remember { Locale.getDefault().language == "ru" }
    val scope = rememberCoroutineScope()
    val overridesSettings by OverridesRepository.settings.collectAsStateWithLifecycle()
    var isLiked by remember(track.id) {
        mutableStateOf(
            runCatching { CatalogRepository.isTrackLiked(track.id) }.getOrDefault(false),
        )
    }
    var isSaved by remember(track.id) { mutableStateOf(false) }
    var hasLocalOv by remember(track.id) { mutableStateOf(false) }

    LaunchedEffect(track.id) {
        withContext(Dispatchers.IO) {
            isSaved = OfflineRepository.isSaved(track.id)
            hasLocalOv = OverridesRepository.hasLocalOverride(track.id)
        }
    }

    val pickLocalAudioLauncher = rememberLauncherForActivityResult(
        contract = ActivityResultContracts.OpenDocument(),
    ) { uri ->
        if (uri == null) return@rememberLauncherForActivityResult
        val appContext = context.applicationContext
        scope.launch {
            OverridesRepository.setLocalOverrideFromUri(appContext, track.id, uri)
                .onSuccess {
                    hasLocalOv = true
                    Toast.makeText(
                        appContext,
                        if (isRu) "Локальная подмена установлена" else "Local override saved",
                        Toast.LENGTH_SHORT,
                    ).show()
                }
                .onFailure { err ->
                    Toast.makeText(
                        appContext,
                        if (isRu) {
                            "Ошибка подмены: ${err.message ?: err::class.java.simpleName}"
                        } else {
                            "Override failed: ${err.message ?: err::class.java.simpleName}"
                        },
                        Toast.LENGTH_LONG,
                    ).show()
                }
            onDismiss()
        }
    }

    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = sheetState,
        containerColor = colors.surface,
        contentColor = colors.onSurface,
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .navigationBarsPadding()
                .padding(bottom = 12.dp),
        ) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 20.dp, vertical = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                CoverArt(
                    coverUrl = track.coverUrl,
                    contentDescription = stringResource(R.string.player_cd_cover),
                    isVk = track.isVk,
                    accentColor = rgbToColor(track.colorRgb),
                    placeholderIconSize = 22.dp,
                    modifier = Modifier
                        .size(52.dp)
                        .clip(RoundedCornerShape(10.dp)),
                )
                Spacer(modifier = Modifier.width(12.dp))
                Column(
                    modifier = Modifier.weight(1f),
                    verticalArrangement = Arrangement.spacedBy(2.dp),
                ) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        Text(
                            text = track.displayTitle(),
                            color = colors.onSurface,
                            fontSize = 16.sp,
                            fontWeight = FontWeight.SemiBold,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                            modifier = Modifier.weight(1f, fill = false),
                        )
                        if (track.explicit) {
                            CompactBadge(
                                text = stringResource(R.string.player_explicit_badge),
                                backgroundColor = colors.surfaceVariant,
                                contentColor = colors.onSurfaceVariant,
                            )
                        }
                        if (track.overridden) {
                            Icon(
                                imageVector = AppIcons.Shaka,
                                contentDescription = null,
                                tint = colors.onSurfaceVariant,
                                modifier = Modifier.size(16.dp),
                            )
                        }
                        if (track.isVk) {
                            CompactBadge(
                                text = stringResource(R.string.player_source_badge_vk),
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
                }
            }

            Spacer(modifier = Modifier.height(6.dp))
            HorizontalDivider(color = colors.outline.copy(alpha = 0.5f))
            Spacer(modifier = Modifier.height(6.dp))

            ContextActionRow(
                icon = Icons.AutoMirrored.Rounded.PlaylistPlay,
                label = stringResource(R.string.track_menu_play_next),
                onClick = {
                    CatalogRepository.enqueueTrack(track.id, playNext = true)
                    Toast.makeText(
                        context,
                        context.getString(R.string.track_menu_added_next),
                        Toast.LENGTH_SHORT,
                    ).show()
                    onDismiss()
                },
            )

            ContextActionRow(
                icon = Icons.AutoMirrored.Rounded.QueueMusic,
                label = stringResource(R.string.track_menu_add_queue),
                onClick = {
                    CatalogRepository.enqueueTrack(track.id, playNext = false)
                    Toast.makeText(
                        context,
                        context.getString(R.string.track_menu_added_queue),
                        Toast.LENGTH_SHORT,
                    ).show()
                    onDismiss()
                },
            )

            ContextActionRow(
                icon = if (isLiked) Icons.Rounded.Favorite else Icons.Rounded.FavoriteBorder,
                label = stringResource(
                    if (isLiked) R.string.track_menu_unlike else R.string.track_menu_like,
                ),
                iconTint = if (isLiked) YaMusicColors.YandexYellow else colors.onSurface,
                onClick = {
                    CatalogRepository.toggleLikeTrack(track.id)
                    isLiked = !isLiked
                    onDismiss()
                },
            )

            ContextActionRow(
                icon = Icons.Rounded.ThumbDownOffAlt,
                label = stringResource(R.string.track_menu_dislike),
                onClick = {
                    CatalogRepository.toggleDislikeTrack(track.id)
                    onDismiss()
                },
            )

            ContextActionRow(
                icon = if (isSaved) Icons.Rounded.DeleteOutline else Icons.Rounded.DownloadForOffline,
                label = if (isSaved) {
                    if (isRu) "Удалить из офлайна" else "Remove from offline"
                } else {
                    if (isRu) "Скачать офлайн" else "Download offline"
                },
                iconTint = if (isSaved) YaMusicColors.ErrorRed else YaMusicColors.GoodGreen,
                onClick = {
                    if (isSaved) {
                        OfflineRepository.deleteTrack(track.id)
                        isSaved = false
                        Toast.makeText(
                            context,
                            if (isRu) "Удалено из офлайна" else "Removed from offline",
                            Toast.LENGTH_SHORT,
                        ).show()
                    } else {
                        OfflineRepository.enqueueDownloadTrack(
                            context = context,
                            trackId = track.id,
                            title = track.displayTitle(),
                        )
                        Toast.makeText(
                            context,
                            if (isRu) "Загрузка добавлена в очередь" else "Download queued",
                            Toast.LENGTH_SHORT,
                        ).show()
                    }
                    onDismiss()
                },
            )

            ContextActionRow(
                icon = Icons.Rounded.SaveAlt,
                label = if (isRu) "Сохранить файл в Music/" else "Save file to Music/",
                onClick = {
                    val appContext = context.applicationContext
                    Toast.makeText(
                        appContext,
                        if (isRu) "Сохранение в Music/…" else "Saving to Music/…",
                        Toast.LENGTH_SHORT,
                    ).show()
                    exportScope.launch {
                        val result = OfflineRepository.exportTrackToMusic(
                            context = appContext,
                            trackId = track.id,
                            title = track.title,
                            artist = track.artists,
                            album = track.albumTitle,
                        )
                        result.onSuccess { saved ->
                            val msg = if (isRu) {
                                "Сохранено в Music/: $saved"
                            } else {
                                "Saved to Music/: $saved"
                            }
                            Toast.makeText(appContext, msg, Toast.LENGTH_LONG).show()
                        }.onFailure { err ->
                            val detail = err.message?.takeIf { it.isNotBlank() } ?: err::class.java.simpleName
                            val msg = if (isRu) {
                                "Не удалось сохранить: $detail"
                            } else {
                                "Failed to save: $detail"
                            }
                            Toast.makeText(appContext, msg, Toast.LENGTH_LONG).show()
                        }
                    }
                    onDismiss()
                },
            )

            if (!track.isVk && track.albumId.isNotBlank()) {
                ContextActionRow(
                    icon = Icons.Rounded.Album,
                    label = stringResource(R.string.track_menu_open_album),
                    onClick = {
                        onDismiss()
                        onOpenTarget("album:${track.albumId}")
                    },
                )
            }

            if (overridesSettings.enabled && overridesSettings.local) {
                ContextActionRow(
                    icon = Icons.Rounded.AudioFile,
                    label = if (hasLocalOv) {
                        if (isRu) "Заменить локальный файл…" else "Replace local file…"
                    } else {
                        if (isRu) "Подменить локальным файлом…" else "Override with local file…"
                    },
                    onClick = {
                        // Не вызываем onDismiss() до получения результата, иначе launcher отмонтируется.
                        pickLocalAudioLauncher.launch(arrayOf("audio/*"))
                    },
                )
                if (hasLocalOv) {
                    ContextActionRow(
                        icon = Icons.Rounded.DeleteOutline,
                        label = if (isRu) "Убрать локальную подмену" else "Remove local override",
                        iconTint = YaMusicColors.ErrorRed,
                        onClick = {
                            OverridesRepository.removeLocalOverride(context, track.id)
                            hasLocalOv = false
                            Toast.makeText(
                                context,
                                if (isRu) "Локальная подмена удалена" else "Local override removed",
                                Toast.LENGTH_SHORT,
                            ).show()
                            onDismiss()
                        },
                    )
                }
            }

            ContextActionRow(
                icon = Icons.Rounded.Share,
                label = stringResource(R.string.track_menu_share),
                onClick = {
                    val url = runCatching { CatalogRepository.shareUrl("track", track.id) }.getOrDefault("")
                    shareUrlIntent(context, url, "${track.artists} - ${track.title}")
                    onDismiss()
                },
            )
        }
    }
}

@Composable
private fun ContextActionRow(
    icon: ImageVector,
    label: String,
    onClick: () -> Unit,
    iconTint: Color = MaterialTheme.colorScheme.onSurface,
) {
    val colors = MaterialTheme.colorScheme
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clickable(onClick = onClick)
            .padding(horizontal = 20.dp, vertical = 14.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(
            imageVector = icon,
            contentDescription = null,
            tint = iconTint,
            modifier = Modifier.size(22.dp),
        )
        Spacer(modifier = Modifier.width(16.dp))
        Text(
            text = label,
            color = colors.onSurface,
            fontSize = 15.sp,
            fontWeight = FontWeight.Medium,
        )
    }
}
