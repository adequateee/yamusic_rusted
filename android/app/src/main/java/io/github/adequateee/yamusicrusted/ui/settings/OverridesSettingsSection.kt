package io.github.adequateee.yamusicrusted.ui.settings

import android.widget.Toast
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.adequateee.yamusicrusted.core.OverridesRepository
import io.github.adequateee.yamusicrusted.ui.theme.YaMusicColors
import java.io.File
import kotlinx.coroutines.launch

@Composable
fun OverridesSettingsSection(
    isRu: Boolean,
    modifier: Modifier = Modifier,
) {
    val colors = MaterialTheme.colorScheme
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val ovSettings by OverridesRepository.settings.collectAsStateWithLifecycle()
    val ovStatus by OverridesRepository.status.collectAsStateWithLifecycle()
    val localItems by OverridesRepository.localOverrides.collectAsStateWithLifecycle()
    val syncing by OverridesRepository.syncing.collectAsStateWithLifecycle()

    var urlInput by remember { mutableStateOf("") }

    LaunchedEffect(Unit) {
        OverridesRepository.load()
    }

    Column(
        modifier = modifier,
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Text(
            text = if (isRu) "Источники замен" else "Track overrides",
            color = colors.onSurfaceVariant,
            fontSize = 13.sp,
            fontWeight = FontWeight.SemiBold,
            modifier = Modifier.padding(start = 6.dp),
        )
        Surface(
            modifier = Modifier.fillMaxWidth(),
            shape = RoundedCornerShape(16.dp),
            color = colors.surface,
            border = BorderStroke(1.dp, colors.outlineVariant),
        ) {
            Column(modifier = Modifier.fillMaxWidth()) {
                OvSwitchRow(
                    title = if (isRu) "Включить подмены треков" else "Enable track overrides",
                    subtitle = if (isRu) {
                        "Аудио и метаданные из указанных HTTPS-манифестов или локальных файлов"
                    } else {
                        "Load audio and metadata from user HTTPS manifests or local files"
                    },
                    checked = ovSettings.enabled,
                    onCheckedChange = { on ->
                        OverridesRepository.update { it.copy(enabled = on) }
                    },
                )

                if (ovSettings.enabled) {
                    OvDivider()
                    OvSwitchRow(
                        title = if (isRu) "Подменять аудио" else "Override audio",
                        subtitle = if (isRu) {
                            "Использовать потоки из подключённых манифестов"
                        } else {
                            "Use audio streams from configured manifests"
                        },
                        checked = ovSettings.audio,
                        onCheckedChange = { on ->
                            OverridesRepository.update { it.copy(audio = on) }
                        },
                    )
                    OvDivider()
                    OvSwitchRow(
                        title = if (isRu) "Подменять метаданные и обложки" else "Override metadata & covers",
                        subtitle = if (isRu) {
                            "Обновлять названия, артистов и обложки"
                        } else {
                            "Update titles, artists and cover art"
                        },
                        checked = ovSettings.metadata,
                        onCheckedChange = { on ->
                            OverridesRepository.update { it.copy(metadata = on) }
                        },
                    )
                    OvDivider()
                    OvSwitchRow(
                        title = if (isRu) "Скрытые треки и альбомы" else "Restore unavailable releases",
                        subtitle = if (isRu) {
                            "Показывать недоступные релизы, если для них есть замена"
                        } else {
                            "Keep unavailable tracks and albums when an override applies"
                        },
                        checked = ovSettings.albums,
                        onCheckedChange = { on ->
                            OverridesRepository.update { it.copy(albums = on) }
                        },
                    )
                    OvDivider()
                    OvSwitchRow(
                        title = if (isRu) "Локальные замены файлов" else "Local file overrides",
                        subtitle = if (isRu) {
                            "Подмена треков файлами через меню трека"
                        } else {
                            "Replace individual tracks with local audio files"
                        },
                        checked = ovSettings.local,
                        onCheckedChange = { on ->
                            OverridesRepository.update { it.copy(local = on) }
                        },
                    )
                    OvDivider()
                    OvSwitchRow(
                        title = if (isRu) "Фолбэк на VK Музыку" else "VK Music fallback",
                        subtitle = if (isRu) {
                            "Искать недоступный трек Яндекса в подключённом VK"
                        } else {
                            "Search unavailable Yandex tracks in connected VK account"
                        },
                        checked = ovSettings.vkFallback,
                        onCheckedChange = { on ->
                            OverridesRepository.update { it.copy(vkFallback = on) }
                        },
                    )

                    OvDivider()
                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 14.dp, vertical = 12.dp),
                        verticalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        Text(
                            text = if (isRu) "HTTPS-источники манифестов" else "HTTPS manifest sources",
                            color = colors.onSurface,
                            fontSize = 14.sp,
                            fontWeight = FontWeight.SemiBold,
                        )
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            OutlinedTextField(
                                value = urlInput,
                                onValueChange = { urlInput = it },
                                modifier = Modifier.weight(1f),
                                singleLine = true,
                                placeholder = {
                                    Text(
                                        text = "https://.../list_v2.json",
                                        fontSize = 13.sp,
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                },
                                shape = RoundedCornerShape(12.dp),
                            )
                            Button(
                                onClick = {
                                    val candidate = urlInput.trim()
                                    if (candidate.isEmpty()) return@Button
                                    scope.launch {
                                        OverridesRepository.addSource(candidate)
                                            .onSuccess {
                                                urlInput = ""
                                                Toast.makeText(
                                                    context,
                                                    if (isRu) "Источник добавлен" else "Source added",
                                                    Toast.LENGTH_SHORT,
                                                ).show()
                                            }
                                            .onFailure { err ->
                                                val msg = when (err.message) {
                                                    "invalid_https_url" -> if (isRu) {
                                                        "Укажите корректную HTTPS-ссылку"
                                                    } else {
                                                        "Enter a valid HTTPS URL"
                                                    }
                                                    "duplicate_url" -> if (isRu) {
                                                        "Этот источник уже добавлен"
                                                    } else {
                                                        "Source already added"
                                                    }
                                                    else -> err.message ?: "Error"
                                                }
                                                Toast.makeText(context, msg, Toast.LENGTH_SHORT).show()
                                            }
                                    }
                                },
                                shape = RoundedCornerShape(12.dp),
                                colors = ButtonDefaults.buttonColors(
                                    containerColor = YaMusicColors.YandexYellow,
                                    contentColor = Color(0xFF141414),
                                ),
                            ) {
                                Icon(
                                    imageVector = Icons.Rounded.Add,
                                    contentDescription = if (isRu) "Добавить" else "Add",
                                    modifier = Modifier.size(18.dp),
                                )
                            }
                        }

                        ovSettings.sources.forEach { url ->
                            Surface(
                                modifier = Modifier.fillMaxWidth(),
                                shape = RoundedCornerShape(10.dp),
                                color = colors.surfaceVariant.copy(alpha = 0.6f),
                            ) {
                                Row(
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .padding(start = 12.dp, end = 4.dp, top = 4.dp, bottom = 4.dp),
                                    verticalAlignment = Alignment.CenterVertically,
                                ) {
                                    Text(
                                        text = url,
                                        color = colors.onSurface,
                                        fontSize = 12.sp,
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                        modifier = Modifier.weight(1f),
                                    )
                                    IconButton(
                                        onClick = { OverridesRepository.removeSource(url) },
                                        modifier = Modifier.size(32.dp),
                                    ) {
                                        Icon(
                                            imageVector = Icons.Rounded.Close,
                                            contentDescription = if (isRu) "Удалить" else "Remove",
                                            tint = colors.onSurfaceVariant,
                                            modifier = Modifier.size(16.dp),
                                        )
                                    }
                                }
                            }
                        }

                        val statusText = remember(ovStatus, isRu) {
                            buildStatusText(ovStatus, isRu)
                        }
                        Text(
                            text = statusText,
                            color = colors.onSurfaceVariant,
                            fontSize = 12.sp,
                        )
                        if (ovStatus.lastError.isNotBlank()) {
                            Text(
                                text = ovStatus.lastError,
                                color = colors.error,
                                fontSize = 11.sp,
                            )
                        }

                        OutlinedButton(
                            onClick = { OverridesRepository.refreshNow() },
                            enabled = !syncing && ovSettings.sources.isNotEmpty(),
                            modifier = Modifier.fillMaxWidth(),
                            shape = RoundedCornerShape(12.dp),
                        ) {
                            if (syncing) {
                                CircularProgressIndicator(
                                    modifier = Modifier.size(16.dp),
                                    strokeWidth = 2.dp,
                                    color = YaMusicColors.YandexYellow,
                                )
                                Spacer(modifier = Modifier.width(8.dp))
                                Text(
                                    text = if (isRu) "Обновление..." else "Refreshing...",
                                    color = colors.onSurface,
                                )
                            } else {
                                Icon(
                                    imageVector = Icons.Rounded.Refresh,
                                    contentDescription = null,
                                    tint = colors.onSurface,
                                    modifier = Modifier.size(18.dp),
                                )
                                Spacer(modifier = Modifier.width(8.dp))
                                Text(
                                    text = if (isRu) "Обновить сейчас" else "Refresh now",
                                    color = colors.onSurface,
                                    fontWeight = FontWeight.Medium,
                                )
                            }
                        }
                    }

                    if (localItems.isNotEmpty()) {
                        OvDivider()
                        Column(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(horizontal = 14.dp, vertical = 12.dp),
                            verticalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            Text(
                                text = if (isRu) {
                                    "Локальные подмены (${localItems.size})"
                                } else {
                                    "Local overrides (${localItems.size})"
                                },
                                color = colors.onSurface,
                                fontSize = 14.sp,
                                fontWeight = FontWeight.SemiBold,
                            )
                            localItems.forEach { item ->
                                val fileName = remember(item.audioPath) {
                                    File(item.audioPath).name.ifBlank { item.audioPath }
                                }
                                Surface(
                                    modifier = Modifier.fillMaxWidth(),
                                    shape = RoundedCornerShape(10.dp),
                                    color = colors.surfaceVariant.copy(alpha = 0.6f),
                                ) {
                                    Row(
                                        modifier = Modifier
                                            .fillMaxWidth()
                                            .padding(start = 12.dp, end = 4.dp, top = 4.dp, bottom = 4.dp),
                                        verticalAlignment = Alignment.CenterVertically,
                                    ) {
                                        Text(
                                            text = "${item.trackId} · $fileName",
                                            color = colors.onSurface,
                                            fontSize = 12.sp,
                                            maxLines = 1,
                                            overflow = TextOverflow.Ellipsis,
                                            modifier = Modifier.weight(1f),
                                        )
                                        IconButton(
                                            onClick = {
                                                OverridesRepository.removeLocalOverride(context, item.trackId)
                                            },
                                            modifier = Modifier.size(32.dp),
                                        ) {
                                            Icon(
                                                imageVector = Icons.Rounded.Close,
                                                contentDescription = if (isRu) "Удалить" else "Remove",
                                                tint = colors.onSurfaceVariant,
                                                modifier = Modifier.size(16.dp),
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
    }
}

private fun buildStatusText(st: uniffi.yamusic.OverrideStatusDto, isRu: Boolean): String {
    val parts = mutableListOf<String>()
    if (st.sourcesTotal > 0u) {
        parts += if (isRu) {
            "Источники: ${st.sourcesLoaded}/${st.sourcesTotal}"
        } else {
            "Sources: ${st.sourcesLoaded}/${st.sourcesTotal}"
        }
    }
    if (st.audioCount > 0u || st.metadataCount > 0u || st.albumCount > 0u) {
        parts += if (isRu) {
            "аудио: ${st.audioCount}, мета: ${st.metadataCount}, альбомы: ${st.albumCount}"
        } else {
            "audio: ${st.audioCount}, meta: ${st.metadataCount}, albums: ${st.albumCount}"
        }
    }
    if (st.localCount > 0u) {
        parts += if (isRu) "локальных: ${st.localCount}" else "local: ${st.localCount}"
    }
    return if (parts.isEmpty()) {
        if (isRu) "Источники не загружены" else "No sources loaded"
    } else {
        parts.joinToString(" · ")
    }
}

@Composable
private fun OvDivider() {
    HorizontalDivider(
        modifier = Modifier.padding(horizontal = 14.dp),
        color = MaterialTheme.colorScheme.outlineVariant,
    )
}

@Composable
private fun OvSwitchRow(
    title: String,
    subtitle: String,
    checked: Boolean,
    onCheckedChange: (Boolean) -> Unit,
) {
    val colors = MaterialTheme.colorScheme
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clickable { onCheckedChange(!checked) }
            .padding(horizontal = 14.dp, vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = title,
                color = colors.onSurface,
                fontSize = 15.sp,
                fontWeight = FontWeight.Medium,
            )
            Spacer(modifier = Modifier.height(1.dp))
            Text(
                text = subtitle,
                color = colors.onSurfaceVariant,
                fontSize = 12.sp,
            )
        }
        Spacer(modifier = Modifier.width(12.dp))
        Switch(
            checked = checked,
            onCheckedChange = onCheckedChange,
            colors = SwitchDefaults.colors(
                checkedThumbColor = Color(0xFF141414),
                checkedTrackColor = YaMusicColors.YandexYellow,
            ),
        )
    }
}
