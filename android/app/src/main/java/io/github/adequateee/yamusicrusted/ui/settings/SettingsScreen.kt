package io.github.adequateee.yamusicrusted.ui.settings

import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.widget.Toast
import androidx.browser.customtabs.CustomTabsIntent
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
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
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material.icons.automirrored.rounded.OpenInNew
import androidx.compose.material.icons.rounded.CheckCircle
import androidx.compose.material.icons.rounded.ChevronRight
import androidx.compose.material.icons.rounded.DeleteSweep
import androidx.compose.material.icons.rounded.DownloadForOffline
import androidx.compose.material.icons.rounded.GraphicEq
import androidx.compose.material.icons.rounded.ManageAccounts
import androidx.compose.material.icons.rounded.RadioButtonUnchecked
import androidx.compose.material.icons.rounded.SystemUpdate
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.adequateee.yamusicrusted.BuildConfig
import io.github.adequateee.yamusicrusted.R
import io.github.adequateee.yamusicrusted.core.OfflineRepository
import io.github.adequateee.yamusicrusted.core.SettingsRepository
import io.github.adequateee.yamusicrusted.ui.components.CompactBadge
import io.github.adequateee.yamusicrusted.ui.pages.formatStorageSize
import io.github.adequateee.yamusicrusted.ui.theme.YaMusicColors
import java.util.Locale
import kotlin.math.roundToInt
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch
import uniffi.yamusic.AuthState
import uniffi.yamusic.UpdateInfoDto

@Composable
fun SettingsScreen(
    authState: AuthState,
    bottomContentPadding: Dp,
    onBack: () -> Unit,
    onOpenAccounts: () -> Unit,
    onOpenEq: () -> Unit,
    modifier: Modifier = Modifier,
    onOpenOffline: () -> Unit = {},
) {
    val colors = MaterialTheme.colorScheme
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val isRu = remember { Locale.getDefault().language == "ru" }
    val settings by SettingsRepository.settings.collectAsStateWithLifecycle()
    val microClipsEnabled by SettingsRepository.microClipsEnabled.collectAsStateWithLifecycle()
    val presets = remember { SettingsRepository.getPresets() }
    val offlineBytes by OfflineRepository.storageBytes.collectAsStateWithLifecycle()
    val offlineTracks by OfflineRepository.tracks.collectAsStateWithLifecycle()
    val wifiOnly by OfflineRepository.wifiOnly.collectAsStateWithLifecycle()

    LaunchedEffect(Unit) {
        OfflineRepository.refresh()
    }

    var showClearOfflineDialog by remember { mutableStateOf(false) }

    val customFallback = stringResource(R.string.eq_custom_fallback)
    val eqPresetName = remember(settings.eqPreset, presets, customFallback) {
        presets.getOrNull(settings.eqPreset.toInt())?.name ?: customFallback
    }

    var checkingUpdate by remember { mutableStateOf(false) }
    var updateInfo by remember { mutableStateOf<UpdateInfoDto?>(null) }
    var updateError by remember { mutableStateOf<String?>(null) }
    val updateErrorTemplate = stringResource(R.string.settings_update_error)
    val openFailedMessage = stringResource(R.string.auth_yandex_open_failed)

    val crossfadeEnabled = settings.crossfadeSecs > 0u
    val crossfadeLen = settings.crossfadeLen.toInt()
        .coerceIn(SettingsRepository.CROSSFADE_MIN_SECS, SettingsRepository.CROSSFADE_MAX_SECS)
    val mixRatio = settings.mixWaveRatio.toInt()
        .coerceIn(SettingsRepository.MIX_RATIO_MIN, SettingsRepository.MIX_RATIO_MAX)

    var selectedTab by rememberSaveable { mutableIntStateOf(0) }
    val listState = rememberLazyListState()

    LaunchedEffect(selectedTab) {
        listState.scrollToItem(0)
    }

    Column(
        modifier = modifier
            .fillMaxSize()
            .background(colors.background)
            .statusBarsPadding(),
    ) {
        // Шапка экрана настроек
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 4.dp, vertical = 6.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            IconButton(onClick = onBack) {
                Icon(
                    imageVector = Icons.AutoMirrored.Rounded.ArrowBack,
                    contentDescription = stringResource(R.string.common_back),
                    tint = colors.onBackground,
                )
            }
            Text(
                text = stringResource(R.string.settings_title),
                color = colors.onBackground,
                fontSize = 22.sp,
                fontWeight = FontWeight.Bold,
                modifier = Modifier.padding(start = 4.dp),
            )
        }

        // Две вкладки, как в ПК-версии: «Основные» и «Настройки проекта»
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 16.dp, vertical = 6.dp),
        ) {
            SegmentedSelector(
                options = listOf(
                    0 to (if (isRu) "Основные" else "General"),
                    1 to (if (isRu) "Настройки проекта" else "Project settings"),
                ),
                selected = selectedTab,
                onSelect = { selectedTab = it },
            )
        }

        LazyColumn(
            state = listState,
            modifier = Modifier.weight(1f),
            contentPadding = PaddingValues(
                start = 16.dp,
                end = 16.dp,
                top = 8.dp,
                bottom = bottomContentPadding + 24.dp,
            ),
            verticalArrangement = Arrangement.spacedBy(18.dp),
        ) {
            if (selectedTab == 0) {
                // === Вкладка 0: Основные ===

                // Профиль
                item(key = "profile") {
                    SettingsSection(title = stringResource(R.string.settings_section_profile)) {
                        AccountStatusRow(
                            serviceLabel = stringResource(R.string.diag_label_yandex_token),
                            connected = authState.yandexLoggedIn,
                            accountName = authState.yandexLogin.ifBlank {
                                stringResource(R.string.auth_yandex_connected_fallback)
                            },
                            dotColor = YaMusicColors.YandexYellow,
                            badge = if (authState.yandexLoggedIn) {
                                stringResource(
                                    if (authState.hasPlus) R.string.player_plus_active else R.string.player_plus_inactive,
                                )
                            } else {
                                null
                            },
                            badgeBg = if (authState.hasPlus) {
                                YaMusicColors.YandexYellow.copy(alpha = 0.2f)
                            } else {
                                colors.surfaceVariant
                            },
                            badgeFg = if (authState.hasPlus) {
                                colors.onBackground
                            } else {
                                colors.onSurfaceVariant
                            },
                        )
                        SettingsDivider()
                        AccountStatusRow(
                            serviceLabel = stringResource(R.string.diag_label_vk_token),
                            connected = authState.vkLoggedIn,
                            accountName = authState.vkName.ifBlank {
                                stringResource(R.string.auth_vk_connected_fallback)
                            },
                            dotColor = YaMusicColors.VkBlue,
                        )
                        SettingsDivider()
                        Box(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(horizontal = 14.dp, vertical = 12.dp),
                        ) {
                            Button(
                                onClick = onOpenAccounts,
                                modifier = Modifier.fillMaxWidth(),
                                shape = RoundedCornerShape(12.dp),
                                colors = ButtonDefaults.buttonColors(
                                    containerColor = YaMusicColors.YandexYellow,
                                    contentColor = Color(0xFF141414),
                                ),
                            ) {
                                Icon(
                                    imageVector = Icons.Rounded.ManageAccounts,
                                    contentDescription = null,
                                    modifier = Modifier.size(18.dp),
                                )
                                Spacer(modifier = Modifier.width(8.dp))
                                Text(
                                    text = stringResource(R.string.settings_manage_accounts),
                                    fontWeight = FontWeight.SemiBold,
                                )
                            }
                        }
                    }
                }

                // Звук (качество и эквалайзер)
                item(key = "main_audio") {
                    SettingsSection(title = stringResource(R.string.settings_section_audio)) {
                        Column(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(horizontal = 14.dp, vertical = 12.dp),
                            verticalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            Text(
                                text = stringResource(R.string.settings_quality_title),
                                color = colors.onSurface,
                                fontSize = 15.sp,
                                fontWeight = FontWeight.SemiBold,
                            )
                            QualityOptionRow(
                                title = stringResource(R.string.settings_quality_superb),
                                subtitle = stringResource(R.string.settings_quality_superb_desc),
                                selected = settings.quality == 0.toUByte(),
                                onClick = {
                                    SettingsRepository.update(saveImmediately = true) {
                                        it.copy(quality = 0u)
                                    }
                                },
                            )
                            QualityOptionRow(
                                title = stringResource(R.string.settings_quality_optimal),
                                subtitle = stringResource(R.string.settings_quality_optimal_desc),
                                selected = settings.quality == 1.toUByte(),
                                onClick = {
                                    SettingsRepository.update(saveImmediately = true) {
                                        it.copy(quality = 1u)
                                    }
                                },
                            )
                            QualityOptionRow(
                                title = stringResource(R.string.settings_quality_economy),
                                subtitle = stringResource(R.string.settings_quality_economy_desc),
                                selected = settings.quality == 2.toUByte(),
                                onClick = {
                                    SettingsRepository.update(saveImmediately = true) {
                                        it.copy(quality = 2u)
                                    }
                                },
                            )
                        }

                        SettingsDivider()

                        // Переход в 10-полосный эквалайзер
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .clickable(onClick = onOpenEq)
                                .padding(horizontal = 14.dp, vertical = 14.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Icon(
                                imageVector = Icons.Rounded.GraphicEq,
                                contentDescription = null,
                                tint = if (settings.eqOn) YaMusicColors.YandexYellow else colors.onSurfaceVariant,
                                modifier = Modifier.size(22.dp),
                            )
                            Spacer(modifier = Modifier.width(12.dp))
                            Column(modifier = Modifier.weight(1f)) {
                                Text(
                                    text = stringResource(R.string.settings_eq_title),
                                    color = colors.onSurface,
                                    fontSize = 15.sp,
                                    fontWeight = FontWeight.Medium,
                                )
                                Text(
                                    text = if (settings.eqOn) {
                                        stringResource(R.string.settings_eq_subtitle_on, eqPresetName)
                                    } else {
                                        stringResource(R.string.settings_eq_subtitle_off)
                                    },
                                    color = colors.onSurfaceVariant,
                                    fontSize = 12.sp,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                            }
                            Icon(
                                imageVector = Icons.Rounded.ChevronRight,
                                contentDescription = null,
                                tint = colors.onSurfaceVariant,
                            )
                        }
                    }
                }

                // Основные параметры
                item(key = "main_general") {
                    SettingsSection(title = if (isRu) "Основные параметры" else "General") {
                        Column(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(horizontal = 14.dp, vertical = 12.dp),
                            verticalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            Text(
                                text = stringResource(R.string.settings_lang_title),
                                color = colors.onSurface,
                                fontSize = 15.sp,
                                fontWeight = FontWeight.Medium,
                            )
                            SegmentedSelector(
                                options = listOf(
                                    "system" to stringResource(R.string.settings_lang_system),
                                    "ru" to stringResource(R.string.settings_lang_ru),
                                    "en" to stringResource(R.string.settings_lang_en),
                                ),
                                selected = settings.lang,
                                onSelect = { lang ->
                                    SettingsRepository.update(saveImmediately = true) {
                                        it.copy(lang = lang)
                                    }
                                },
                            )
                        }

                        SettingsDivider()
                        SwitchSettingRow(
                            title = stringResource(R.string.settings_allow_explicit_title),
                            subtitle = stringResource(R.string.settings_allow_explicit_subtitle),
                            checked = settings.allowExplicit,
                            onCheckedChange = { checked ->
                                SettingsRepository.update(saveImmediately = true) {
                                    it.copy(allowExplicit = checked)
                                }
                            },
                        )
                        SettingsDivider()
                        SwitchSettingRow(
                            title = stringResource(R.string.settings_add_to_end_title),
                            subtitle = stringResource(R.string.settings_add_to_end_subtitle),
                            checked = settings.addToEnd,
                            onCheckedChange = { checked ->
                                SettingsRepository.update(saveImmediately = true) {
                                    it.copy(addToEnd = checked)
                                }
                            },
                        )
                    }
                }

                // О приложении
                item(key = "about") {
                    SettingsSection(title = stringResource(R.string.settings_section_about)) {
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(horizontal = 14.dp, vertical = 14.dp),
                            horizontalArrangement = Arrangement.SpaceBetween,
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Text(
                                text = stringResource(R.string.settings_version_title),
                                color = colors.onSurface,
                                fontSize = 15.sp,
                                fontWeight = FontWeight.Medium,
                            )
                            Text(
                                text = "v${BuildConfig.VERSION_NAME}",
                                color = colors.onSurfaceVariant,
                                fontSize = 14.sp,
                                fontWeight = FontWeight.SemiBold,
                            )
                        }
                    }
                }
            } else {
                // === Вкладка 1: Настройки проекта (строго в порядке секций ПК-версии) ===

                // 1. Внешний вид
                item(key = "appearance") {
                    SettingsSection(title = if (isRu) "Внешний вид" else "Appearance") {
                        Column(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(horizontal = 14.dp, vertical = 12.dp),
                            verticalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            Text(
                                text = stringResource(R.string.settings_theme_title),
                                color = colors.onSurface,
                                fontSize = 15.sp,
                                fontWeight = FontWeight.Medium,
                            )
                            SegmentedSelector(
                                options = listOf(
                                    "system" to stringResource(R.string.settings_theme_system),
                                    "light" to stringResource(R.string.settings_theme_light),
                                    "dark" to stringResource(R.string.settings_theme_dark),
                                ),
                                selected = settings.theme,
                                onSelect = { mode ->
                                    SettingsRepository.update(saveImmediately = true) {
                                        it.copy(theme = mode)
                                    }
                                },
                            )
                        }
                        SettingsDivider()
                        SwitchSettingRow(
                            title = stringResource(R.string.settings_wave_motion_title),
                            subtitle = stringResource(R.string.settings_wave_motion_subtitle),
                            checked = settings.waveMotion,
                            onCheckedChange = { checked ->
                                SettingsRepository.update(saveImmediately = true) {
                                    it.copy(waveMotion = checked)
                                }
                            },
                        )
                        SettingsDivider()
                        SwitchSettingRow(
                            title = stringResource(R.string.settings_lyrics_kinetic_title),
                            subtitle = stringResource(R.string.settings_lyrics_kinetic_subtitle),
                            checked = settings.lyricsKinetic,
                            onCheckedChange = { checked ->
                                SettingsRepository.update(saveImmediately = true) {
                                    it.copy(lyricsKinetic = checked)
                                }
                            },
                        )
                        SettingsDivider()
                        SwitchSettingRow(
                            title = if (isRu) "Микро-клипы в плеере" else "Micro-clips in player",
                            subtitle = if (isRu) {
                                "Короткие зацикленные видео на фоне вместо обложки"
                            } else {
                                "Short looping background videos instead of cover art"
                            },
                            checked = microClipsEnabled,
                            onCheckedChange = { SettingsRepository.setMicroClipsEnabled(it) },
                        )
                    }
                }

                // 2. Звук (кроссфейд)
                item(key = "project_audio") {
                    SettingsSection(title = stringResource(R.string.settings_section_audio)) {
                        SwitchSettingRow(
                            title = stringResource(R.string.settings_crossfade_title),
                            subtitle = stringResource(R.string.settings_crossfade_subtitle),
                            checked = crossfadeEnabled,
                            onCheckedChange = { enabled ->
                                SettingsRepository.update(saveImmediately = true) { current ->
                                    val len = current.crossfadeLen.toInt()
                                        .coerceIn(
                                            SettingsRepository.CROSSFADE_MIN_SECS,
                                            SettingsRepository.CROSSFADE_MAX_SECS,
                                        )
                                        .toUInt()
                                    current.copy(
                                        crossfadeLen = len,
                                        crossfadeSecs = if (enabled) len else 0u,
                                    )
                                }
                            },
                        )
                        if (crossfadeEnabled) {
                            Column(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .padding(start = 14.dp, end = 14.dp, bottom = 12.dp),
                            ) {
                                Row(
                                    modifier = Modifier.fillMaxWidth(),
                                    horizontalArrangement = Arrangement.SpaceBetween,
                                ) {
                                    Text(
                                        text = stringResource(R.string.settings_crossfade_title),
                                        color = colors.onSurfaceVariant,
                                        fontSize = 12.sp,
                                    )
                                    Text(
                                        text = stringResource(R.string.settings_crossfade_secs, crossfadeLen),
                                        color = colors.onSurface,
                                        fontSize = 12.sp,
                                        fontWeight = FontWeight.SemiBold,
                                    )
                                }
                                Slider(
                                    value = crossfadeLen.toFloat(),
                                    onValueChange = { raw ->
                                        val secs = raw.roundToInt()
                                            .coerceIn(
                                                SettingsRepository.CROSSFADE_MIN_SECS,
                                                SettingsRepository.CROSSFADE_MAX_SECS,
                                            )
                                            .toUInt()
                                        SettingsRepository.update { current ->
                                            current.copy(
                                                crossfadeLen = secs,
                                                crossfadeSecs = if (current.crossfadeSecs > 0u) secs else 0u,
                                            )
                                        }
                                    },
                                    valueRange = SettingsRepository.CROSSFADE_MIN_SECS.toFloat()..
                                        SettingsRepository.CROSSFADE_MAX_SECS.toFloat(),
                                    steps = SettingsRepository.CROSSFADE_MAX_SECS -
                                        SettingsRepository.CROSSFADE_MIN_SECS - 1,
                                    colors = sliderColors(),
                                )
                            }
                        }
                    }
                }

                // 3. Загрузки и кэш
                item(key = "downloads_cache") {
                    SettingsSection(title = if (isRu) "Загрузки и кэш" else "Downloads & cache") {
                        SwitchSettingRow(
                            title = stringResource(R.string.settings_cover_disk_cache_title),
                            subtitle = stringResource(R.string.settings_cover_disk_cache_subtitle),
                            checked = settings.coverDiskCache,
                            onCheckedChange = { checked ->
                                SettingsRepository.update(saveImmediately = true) {
                                    it.copy(coverDiskCache = checked)
                                }
                            },
                        )
                        SettingsDivider()
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(horizontal = 14.dp, vertical = 14.dp),
                            horizontalArrangement = Arrangement.SpaceBetween,
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Column(modifier = Modifier.weight(1f)) {
                                Text(
                                    text = if (isRu) "Занято места" else "Storage used",
                                    color = colors.onSurface,
                                    fontSize = 15.sp,
                                    fontWeight = FontWeight.Medium,
                                )
                                Text(
                                    text = if (isRu) {
                                        "Скачанных треков: ${offlineTracks.size}"
                                    } else {
                                        "Downloaded tracks: ${offlineTracks.size}"
                                    },
                                    color = colors.onSurfaceVariant,
                                    fontSize = 12.sp,
                                )
                            }
                            Text(
                                text = formatStorageSize(offlineBytes, isRu),
                                color = colors.onSurface,
                                fontSize = 14.sp,
                                fontWeight = FontWeight.SemiBold,
                            )
                        }
                        SettingsDivider()
                        SwitchSettingRow(
                            title = if (isRu) "Скачивать только по Wi-Fi" else "Download on Wi-Fi only",
                            subtitle = if (isRu) {
                                "Экономит мобильный трафик при загрузке треков и коллекций"
                            } else {
                                "Saves mobile data when downloading tracks and collections"
                            },
                            checked = wifiOnly,
                            onCheckedChange = { enabled ->
                                OfflineRepository.setWifiOnly(context, enabled)
                            },
                        )
                        SettingsDivider()
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .clickable(onClick = onOpenOffline)
                                .padding(horizontal = 14.dp, vertical = 14.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Icon(
                                imageVector = Icons.Rounded.DownloadForOffline,
                                contentDescription = null,
                                tint = YaMusicColors.GoodGreen,
                                modifier = Modifier.size(22.dp),
                            )
                            Spacer(modifier = Modifier.width(12.dp))
                            Text(
                                text = if (isRu) "Открыть офлайн" else "Open offline",
                                color = colors.onSurface,
                                fontSize = 15.sp,
                                fontWeight = FontWeight.Medium,
                                modifier = Modifier.weight(1f),
                            )
                            Icon(
                                imageVector = Icons.Rounded.ChevronRight,
                                contentDescription = null,
                                tint = colors.onSurfaceVariant,
                            )
                        }
                        SettingsDivider()
                        Box(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(horizontal = 14.dp, vertical = 12.dp),
                        ) {
                            OutlinedButton(
                                onClick = { showClearOfflineDialog = true },
                                enabled = offlineBytes > 0L || offlineTracks.isNotEmpty(),
                                modifier = Modifier.fillMaxWidth(),
                                shape = RoundedCornerShape(12.dp),
                                border = BorderStroke(
                                    1.dp,
                                    if (offlineBytes > 0L || offlineTracks.isNotEmpty()) {
                                        YaMusicColors.ErrorRed.copy(alpha = 0.55f)
                                    } else {
                                        colors.outline
                                    },
                                ),
                            ) {
                                Icon(
                                    imageVector = Icons.Rounded.DeleteSweep,
                                    contentDescription = null,
                                    tint = if (offlineBytes > 0L || offlineTracks.isNotEmpty()) {
                                        YaMusicColors.ErrorRed
                                    } else {
                                        colors.onSurfaceVariant
                                    },
                                    modifier = Modifier.size(18.dp),
                                )
                                Spacer(modifier = Modifier.width(8.dp))
                                Text(
                                    text = if (isRu) "Очистить всё" else "Clear all",
                                    color = if (offlineBytes > 0L || offlineTracks.isNotEmpty()) {
                                        YaMusicColors.ErrorRed
                                    } else {
                                        colors.onSurfaceVariant
                                    },
                                    fontWeight = FontWeight.Medium,
                                )
                            }
                        }
                    }
                }

                // 4. Интеграции и VK
                item(key = "integrations_vk") {
                    SettingsSection(title = if (isRu) "Интеграции и VK" else "Integrations & VK") {
                        SwitchSettingRow(
                            title = stringResource(R.string.settings_vk_cover_lookup_title),
                            subtitle = stringResource(R.string.settings_vk_cover_lookup_subtitle),
                            checked = settings.vkCoverLookup,
                            onCheckedChange = { checked ->
                                SettingsRepository.update(saveImmediately = true) {
                                    it.copy(vkCoverLookup = checked)
                                }
                            },
                        )
                        SettingsDivider()
                        Column(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(horizontal = 14.dp, vertical = 12.dp),
                            verticalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                horizontalArrangement = Arrangement.SpaceBetween,
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                Text(
                                    text = stringResource(R.string.settings_mix_wave_title),
                                    color = colors.onSurface,
                                    fontSize = 15.sp,
                                    fontWeight = FontWeight.SemiBold,
                                )
                                Text(
                                    text = stringResource(
                                        R.string.settings_mix_wave_ratio,
                                        mixRatio,
                                        100 - mixRatio,
                                    ),
                                    color = colors.onSurfaceVariant,
                                    fontSize = 12.sp,
                                    fontWeight = FontWeight.Medium,
                                )
                            }
                            Slider(
                                value = mixRatio.toFloat(),
                                onValueChange = { raw ->
                                    val stepped = ((raw / 5f).roundToInt() * 5)
                                        .coerceIn(
                                            SettingsRepository.MIX_RATIO_MIN,
                                            SettingsRepository.MIX_RATIO_MAX,
                                        )
                                        .toUByte()
                                    SettingsRepository.update { it.copy(mixWaveRatio = stepped) }
                                },
                                valueRange = SettingsRepository.MIX_RATIO_MIN.toFloat()..
                                    SettingsRepository.MIX_RATIO_MAX.toFloat(),
                                steps = 15,
                                colors = SliderDefaults.colors(
                                    thumbColor = YaMusicColors.YandexYellow,
                                    activeTrackColor = YaMusicColors.YandexYellow,
                                    inactiveTrackColor = YaMusicColors.VkBlue.copy(alpha = 0.65f),
                                ),
                            )

                            Text(
                                text = stringResource(R.string.settings_mix_pattern_title),
                                color = colors.onSurfaceVariant,
                                fontSize = 12.sp,
                            )
                            SegmentedSelector(
                                options = listOf(
                                    0.toUByte() to stringResource(R.string.settings_mix_pattern_balanced),
                                    1.toUByte() to stringResource(R.string.settings_mix_pattern_pairs),
                                    2.toUByte() to stringResource(R.string.settings_mix_pattern_random),
                                ),
                                selected = settings.mixWavePattern,
                                onSelect = { pattern ->
                                    SettingsRepository.update(saveImmediately = true) {
                                        it.copy(mixWavePattern = pattern)
                                    }
                                },
                            )
                        }
                    }
                }

                // 5. Источники замен
                item(key = "overrides") {
                    OverridesSettingsSection(isRu = isRu)
                }

                // 6. Система
                item(key = "system") {
                    SettingsSection(title = if (isRu) "Система" else "System") {
                        SwitchSettingRow(
                            title = stringResource(R.string.settings_check_updates_title),
                            subtitle = stringResource(R.string.settings_check_updates_subtitle),
                            checked = settings.checkUpdates,
                            onCheckedChange = { checked ->
                                SettingsRepository.update(saveImmediately = true) {
                                    it.copy(checkUpdates = checked)
                                }
                            },
                        )
                        SettingsDivider()
                        Column(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(horizontal = 14.dp, vertical = 12.dp),
                            verticalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            OutlinedButton(
                                onClick = {
                                    if (checkingUpdate) return@OutlinedButton
                                    checkingUpdate = true
                                    updateError = null
                                    updateInfo = null
                                    scope.launch {
                                        try {
                                            updateInfo = SettingsRepository.checkUpdate()
                                        } catch (e: CancellationException) {
                                            throw e
                                        } catch (t: Throwable) {
                                            updateError = String.format(
                                                updateErrorTemplate,
                                                t.message ?: t::class.java.simpleName,
                                            )
                                        } finally {
                                            checkingUpdate = false
                                        }
                                    }
                                },
                                enabled = !checkingUpdate,
                                modifier = Modifier.fillMaxWidth(),
                                shape = RoundedCornerShape(12.dp),
                                border = BorderStroke(1.dp, colors.outline),
                            ) {
                                if (checkingUpdate) {
                                    CircularProgressIndicator(
                                        modifier = Modifier.size(16.dp),
                                        strokeWidth = 2.dp,
                                        color = YaMusicColors.YandexYellow,
                                    )
                                    Spacer(modifier = Modifier.width(8.dp))
                                    Text(
                                        text = stringResource(R.string.settings_checking_updates),
                                        color = colors.onSurface,
                                    )
                                } else {
                                    Icon(
                                        imageVector = Icons.Rounded.SystemUpdate,
                                        contentDescription = null,
                                        tint = colors.onSurface,
                                        modifier = Modifier.size(18.dp),
                                    )
                                    Spacer(modifier = Modifier.width(8.dp))
                                    Text(
                                        text = stringResource(R.string.settings_check_now),
                                        color = colors.onSurface,
                                        fontWeight = FontWeight.Medium,
                                    )
                                }
                            }

                            val info = updateInfo
                            when {
                                updateError != null -> {
                                    Text(
                                        text = updateError.orEmpty(),
                                        color = colors.error,
                                        fontSize = 12.sp,
                                    )
                                }
                                info != null && info.hasUpdate -> {
                                    Row(
                                        modifier = Modifier.fillMaxWidth(),
                                        verticalAlignment = Alignment.CenterVertically,
                                        horizontalArrangement = Arrangement.SpaceBetween,
                                    ) {
                                        Text(
                                            text = stringResource(
                                                R.string.settings_update_available,
                                                info.version,
                                            ),
                                            color = YaMusicColors.GoodGreen,
                                            fontSize = 13.sp,
                                            fontWeight = FontWeight.SemiBold,
                                            modifier = Modifier.weight(1f),
                                        )
                                        if (info.pageUrl.isNotBlank()) {
                                            TextButton(
                                                onClick = {
                                                    openExternalUrl(context, info.pageUrl, openFailedMessage)
                                                },
                                            ) {
                                                Text(
                                                    text = stringResource(R.string.settings_update_open),
                                                    color = YaMusicColors.YandexYellow,
                                                    fontSize = 12.sp,
                                                    fontWeight = FontWeight.SemiBold,
                                                )
                                                Spacer(modifier = Modifier.width(4.dp))
                                                Icon(
                                                    imageVector = Icons.AutoMirrored.Rounded.OpenInNew,
                                                    contentDescription = null,
                                                    tint = YaMusicColors.YandexYellow,
                                                    modifier = Modifier.size(14.dp),
                                                )
                                            }
                                        }
                                    }
                                }
                                info != null && !info.hasUpdate -> {
                                    Text(
                                        text = stringResource(R.string.settings_update_up_to_date),
                                        color = colors.onSurfaceVariant,
                                        fontSize = 12.sp,
                                    )
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    if (showClearOfflineDialog) {
        AlertDialog(
            onDismissRequest = { showClearOfflineDialog = false },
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
                        "Все скачанные треки (${offlineTracks.size}) и коллекции будут удалены. Освободится ${formatStorageSize(offlineBytes, isRu = true)}."
                    } else {
                        "All downloaded tracks (${offlineTracks.size}) and collections will be removed, freeing ${formatStorageSize(offlineBytes, isRu = false)}."
                    },
                )
            },
            confirmButton = {
                TextButton(
                    onClick = {
                        showClearOfflineDialog = false
                        OfflineRepository.clearAll()
                        Toast.makeText(
                            context,
                            if (isRu) "Офлайн-хранилище очищено" else "Offline storage cleared",
                            Toast.LENGTH_SHORT,
                        ).show()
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
                TextButton(onClick = { showClearOfflineDialog = false }) {
                    Text(text = if (isRu) "Отмена" else "Cancel")
                }
            },
        )
    }
}

@Composable
private fun SettingsSection(
    title: String,
    content: @Composable ColumnScope.() -> Unit,
) {
    val colors = MaterialTheme.colorScheme
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(
            text = title,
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
            Column(modifier = Modifier.fillMaxWidth(), content = content)
        }
    }
}

@Composable
private fun SettingsDivider() {
    HorizontalDivider(
        modifier = Modifier.padding(horizontal = 14.dp),
        color = MaterialTheme.colorScheme.outlineVariant,
    )
}

@Composable
private fun AccountStatusRow(
    serviceLabel: String,
    connected: Boolean,
    accountName: String,
    dotColor: Color,
    badge: String? = null,
    badgeBg: Color = Color.Transparent,
    badgeFg: Color = Color.Transparent,
) {
    val colors = MaterialTheme.colorScheme
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(horizontal = 14.dp, vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(
            modifier = Modifier
                .size(10.dp)
                .clip(CircleShape)
                .background(if (connected) dotColor else colors.outline),
        )
        Spacer(modifier = Modifier.width(12.dp))
        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = serviceLabel,
                color = colors.onSurface,
                fontSize = 15.sp,
                fontWeight = FontWeight.Medium,
            )
            Text(
                text = if (connected) {
                    stringResource(R.string.settings_status_connected, accountName)
                } else {
                    stringResource(R.string.settings_status_not_connected)
                },
                color = colors.onSurfaceVariant,
                fontSize = 12.sp,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        if (badge != null) {
            CompactBadge(
                text = badge,
                backgroundColor = badgeBg,
                contentColor = badgeFg,
            )
        }
    }
}

@Composable
private fun QualityOptionRow(
    title: String,
    subtitle: String,
    selected: Boolean,
    onClick: () -> Unit,
) {
    val colors = MaterialTheme.colorScheme
    Surface(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(12.dp))
            .clickable(onClick = onClick),
        shape = RoundedCornerShape(12.dp),
        color = if (selected) YaMusicColors.YandexYellow.copy(alpha = 0.14f) else Color.Transparent,
        border = if (selected) {
            BorderStroke(1.dp, YaMusicColors.YandexYellow.copy(alpha = 0.55f))
        } else {
            null
        },
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 12.dp, vertical = 10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(
                imageVector = if (selected) Icons.Rounded.CheckCircle else Icons.Rounded.RadioButtonUnchecked,
                contentDescription = null,
                tint = if (selected) YaMusicColors.YandexYellow else colors.onSurfaceVariant,
                modifier = Modifier.size(20.dp),
            )
            Spacer(modifier = Modifier.width(10.dp))
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    text = title,
                    color = colors.onSurface,
                    fontSize = 14.sp,
                    fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Medium,
                )
                Text(
                    text = subtitle,
                    color = colors.onSurfaceVariant,
                    fontSize = 11.sp,
                )
            }
        }
    }
}

@Composable
private fun SwitchSettingRow(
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

@Composable
private fun <T> SegmentedSelector(
    options: List<Pair<T, String>>,
    selected: T,
    onSelect: (T) -> Unit,
) {
    val colors = MaterialTheme.colorScheme
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(12.dp))
            .background(colors.surfaceVariant)
            .padding(4.dp),
        horizontalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        options.forEach { (value, label) ->
            val isSelected = value == selected
            Surface(
                modifier = Modifier
                    .weight(1f)
                    .clip(RoundedCornerShape(9.dp))
                    .clickable { onSelect(value) },
                shape = RoundedCornerShape(9.dp),
                color = if (isSelected) YaMusicColors.YandexYellow else Color.Transparent,
            ) {
                Box(
                    modifier = Modifier.padding(vertical = 8.dp, horizontal = 6.dp),
                    contentAlignment = Alignment.Center,
                ) {
                    Text(
                        text = label,
                        color = if (isSelected) Color(0xFF141414) else colors.onSurfaceVariant,
                        fontSize = 12.sp,
                        fontWeight = if (isSelected) FontWeight.SemiBold else FontWeight.Medium,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        }
    }
}

@Composable
private fun sliderColors() = SliderDefaults.colors(
    thumbColor = YaMusicColors.YandexYellow,
    activeTrackColor = YaMusicColors.YandexYellow,
    inactiveTrackColor = MaterialTheme.colorScheme.surfaceVariant,
)

private fun openExternalUrl(context: Context, url: String, fallbackError: String) {
    val uri = Uri.parse(url)
    try {
        CustomTabsIntent.Builder().build().launchUrl(context, uri)
    } catch (_: Throwable) {
        try {
            val intent = Intent(Intent.ACTION_VIEW, uri).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            context.startActivity(intent)
        } catch (_: ActivityNotFoundException) {
            Toast.makeText(context, fallbackError, Toast.LENGTH_SHORT).show()
        } catch (_: Throwable) {
            Toast.makeText(context, fallbackError, Toast.LENGTH_SHORT).show()
        }
    }
}
