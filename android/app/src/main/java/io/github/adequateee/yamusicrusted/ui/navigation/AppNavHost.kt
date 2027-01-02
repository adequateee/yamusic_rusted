package io.github.adequateee.yamusicrusted.ui.navigation

import android.net.Uri
import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.NavigationRail
import androidx.compose.material3.NavigationRailItem
import androidx.compose.material3.NavigationRailItemDefaults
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
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.navigation.NavGraph.Companion.findStartDestination
import androidx.navigation.NavHostController
import androidx.navigation.NavType
import androidx.navigation.compose.NavHost
import androidx.navigation.compose.composable
import androidx.navigation.compose.currentBackStackEntryAsState
import androidx.navigation.compose.rememberNavController
import androidx.navigation.navArgument
import io.github.adequateee.yamusicrusted.R
import io.github.adequateee.yamusicrusted.core.CatalogRepository
import io.github.adequateee.yamusicrusted.core.PlayerRepository
import io.github.adequateee.yamusicrusted.ui.components.MiniPlayerBar
import io.github.adequateee.yamusicrusted.ui.pages.ArtistScreen
import io.github.adequateee.yamusicrusted.ui.pages.CollectionScreen
import io.github.adequateee.yamusicrusted.ui.pages.HistoryScreen
import io.github.adequateee.yamusicrusted.ui.pages.HomeFeedScreen
import io.github.adequateee.yamusicrusted.ui.pages.OfflineScreen
import io.github.adequateee.yamusicrusted.ui.pages.RecognizeScreen
import io.github.adequateee.yamusicrusted.ui.pages.SearchScreen
import io.github.adequateee.yamusicrusted.ui.pages.TrackListScreen
import io.github.adequateee.yamusicrusted.ui.pages.TrackListSource
import io.github.adequateee.yamusicrusted.ui.player.FullPlayerScreen
import io.github.adequateee.yamusicrusted.ui.settings.EqScreen
import io.github.adequateee.yamusicrusted.ui.settings.SettingsScreen
import io.github.adequateee.yamusicrusted.ui.theme.AppIcons
import io.github.adequateee.yamusicrusted.ui.theme.YaMusicColors
import io.github.adequateee.yamusicrusted.ui.wave.WaveScreen
import uniffi.yamusic.AuthState

private object Routes {
    const val WAVE = "wave"
    const val HOME = "home"
    const val SEARCH = "search"
    const val COLLECTION = "collection"

    const val HISTORY = "history"
    const val OFFLINE = "offline"
    const val RECOGNIZE = "recognize"
    const val SETTINGS = "settings"
    const val EQ = "settings/eq"
    const val TRACKLIST_LIKES = "tracklist/likes"
    const val TRACKLIST_VK_MY_AUDIOS = "tracklist/vk_my_audios"
    const val TRACKLIST_ALBUM = "tracklist/album/{id}"
    const val TRACKLIST_PLAYLIST = "tracklist/playlist/{uid}/{kind}"
    const val TRACKLIST_VK_PLAYLIST = "tracklist/vk_playlist/{owner}/{playlistId}?ak={ak}"
    const val ARTIST = "artist/{id}"

    fun album(id: String): String = "tracklist/album/${encodeRouteArg(id)}"

    fun artist(id: String): String = "artist/${encodeRouteArg(id)}"

    fun playlist(uid: String, kind: String): String =
        "tracklist/playlist/${encodeRouteArg(uid)}/${encodeRouteArg(kind)}"

    fun vkPlaylist(owner: String, playlistId: String, accessKey: String): String {
        val base = "tracklist/vk_playlist/${encodeRouteArg(owner)}/${encodeRouteArg(playlistId)}"
        return if (accessKey.isEmpty()) base else "$base?ak=${encodeRouteArg(accessKey)}"
    }
}

private data class RootTab(
    val route: String,
    val labelRes: Int,
    val selectedIcon: ImageVector,
    val unselectedIcon: ImageVector,
)

private val RootTabs = listOf(
    RootTab(Routes.WAVE, R.string.nav_wave, AppIcons.WaveStarburst, AppIcons.WaveStarburst),
    RootTab(Routes.HOME, R.string.nav_home, AppIcons.HomeNoteFilled, AppIcons.HomeNoteOutlined),
    RootTab(Routes.SEARCH, R.string.nav_search, AppIcons.SearchLensFilled, AppIcons.SearchLensOutlined),
    RootTab(Routes.COLLECTION, R.string.nav_collection, AppIcons.CollectionHeartTrayFilled, AppIcons.CollectionHeartTrayOutlined),
)

private fun encodeRouteArg(value: String): String = Uri.encode(value)

private fun navigateToRootTab(navController: NavHostController, route: String) {
    navController.navigate(route) {
        popUpTo(navController.graph.findStartDestination().id) {
            saveState = true
        }
        launchSingleTop = true
        restoreState = true
    }
}

internal fun resolveTargetRoute(target: String): TargetAction? {
    val trimmed = target.trim()
    if (trimmed.isEmpty()) return null

    return when {
        trimmed == "likes" -> TargetAction.Navigate(Routes.TRACKLIST_LIKES)
        trimmed == "vk:my_audios" -> TargetAction.Navigate(Routes.TRACKLIST_VK_MY_AUDIOS)
        trimmed == "history" -> TargetAction.Navigate(Routes.HISTORY)
        trimmed == "offline" -> TargetAction.Navigate(Routes.OFFLINE)
        trimmed == "recognize" -> TargetAction.Navigate(Routes.RECOGNIZE)
        trimmed.startsWith("station:") -> {
            val seed = trimmed.removePrefix("station:").trim()
            if (seed.isEmpty()) null else TargetAction.StartStation(seed)
        }
        trimmed.startsWith("vk:artist:") -> {
            val raw = trimmed.removePrefix("vk:artist:").trim()
            if (raw.isEmpty()) null else TargetAction.Navigate(Routes.artist("vk:$raw"))
        }
        trimmed.startsWith("artist:vk:") -> {
            val raw = trimmed.removePrefix("artist:vk:").trim()
            if (raw.isEmpty()) null else TargetAction.Navigate(Routes.artist("vk:$raw"))
        }
        trimmed.startsWith("vk:album:") -> TargetAction.Navigate(Routes.album(trimmed))
        trimmed.startsWith("album:vk:") -> TargetAction.Navigate(Routes.album(trimmed.removePrefix("album:")))
        trimmed.startsWith("album:") -> {
            val id = trimmed.removePrefix("album:").trim()
            if (id.isEmpty()) null else TargetAction.Navigate(Routes.album(id))
        }
        trimmed.startsWith("artist:") -> {
            val id = trimmed.removePrefix("artist:").trim()
            if (id.isEmpty()) null else TargetAction.Navigate(Routes.artist(id))
        }
        trimmed.startsWith("playlist:") -> {
            val parts = trimmed.removePrefix("playlist:").split(':', limit = 2)
            val uid = parts.getOrNull(0)?.trim().orEmpty()
            val kind = parts.getOrNull(1)?.trim().orEmpty()
            if (uid.isEmpty() || kind.isEmpty()) null else TargetAction.Navigate(Routes.playlist(uid, kind))
        }
        trimmed.startsWith("vk:playlist:") -> {
            val parts = trimmed.removePrefix("vk:playlist:").split(':', limit = 3)
            val owner = parts.getOrNull(0)?.trim().orEmpty()
            val playlistId = parts.getOrNull(1)?.trim().orEmpty()
            val accessKey = parts.getOrNull(2)?.trim().orEmpty()
            if (owner.isEmpty() || playlistId.isEmpty()) {
                null
            } else {
                TargetAction.Navigate(Routes.vkPlaylist(owner, playlistId, accessKey))
            }
        }
        else -> null
    }
}

internal sealed interface TargetAction {
    data class Navigate(val route: String) : TargetAction
    data class StartStation(val seed: String) : TargetAction
}

@Composable
fun AppNavHost(
    authState: AuthState,
    onOpenAccounts: () -> Unit,
    modifier: Modifier = Modifier,
    pendingDeepLinkRoute: String? = null,
    onConsumeDeepLink: () -> Unit = {},
) {
    val navController = rememberNavController()
    val backStackEntry by navController.currentBackStackEntryAsState()
    val currentRoute = backStackEntry?.destination?.route ?: Routes.WAVE
    val isWideScreen = LocalConfiguration.current.screenWidthDp >= 600

    val snapshot by PlayerRepository.snapshot.collectAsStateWithLifecycle()
    val remoteState by PlayerRepository.remoteState.collectAsStateWithLifecycle()
    val isControllingRemote = PlayerRepository.isControllingRemote(snapshot, remoteState)
    val effectiveTrack = if (isControllingRemote) remoteState.track else snapshot?.track
    val currentTrackId = effectiveTrack?.id
    val isPlaying = if (isControllingRemote) remoteState.playing else (snapshot?.playing == true)
    val hasActiveTrack = effectiveTrack != null
    val isOnWave = currentRoute == Routes.WAVE
    val showMiniPlayer = hasActiveTrack && !isOnWave

    var showFullPlayer by rememberSaveable { mutableStateOf(false) }
    var pendingSearchQuery by rememberSaveable { mutableStateOf("") }
    var pendingSearchToken by rememberSaveable { mutableIntStateOf(0) }

    LaunchedEffect(hasActiveTrack) {
        if (!hasActiveTrack) {
            showFullPlayer = false
        }
    }

    LaunchedEffect(pendingDeepLinkRoute) {
        if (pendingDeepLinkRoute == Routes.RECOGNIZE) {
            showFullPlayer = false
            navController.navigate(Routes.RECOGNIZE) {
                launchSingleTop = true
            }
            onConsumeDeepLink()
        }
    }

    val activeTabRoute = when {
        currentRoute == Routes.WAVE -> Routes.WAVE
        currentRoute == Routes.HOME -> Routes.HOME
        currentRoute == Routes.SEARCH ||
            currentRoute == Routes.RECOGNIZE -> Routes.SEARCH
        currentRoute == Routes.COLLECTION ||
            currentRoute == Routes.HISTORY ||
            currentRoute == Routes.OFFLINE ||
            currentRoute == Routes.SETTINGS ||
            currentRoute == Routes.EQ ||
            currentRoute == Routes.TRACKLIST_LIKES ||
            currentRoute == Routes.TRACKLIST_VK_MY_AUDIOS -> Routes.COLLECTION
        else -> null
    }

    val openTarget: (String) -> Unit = { target ->
        when (val action = resolveTargetRoute(target)) {
            is TargetAction.Navigate -> navController.navigate(action.route) {
                launchSingleTop = true
            }
            is TargetAction.StartStation -> {
                CatalogRepository.startSeed(station = action.seed, header = "", title = "")
                navigateToRootTab(navController, Routes.WAVE)
            }
            null -> Unit
        }
    }

    val switchToWave: () -> Unit = {
        navigateToRootTab(navController, Routes.WAVE)
    }

    val isDark = MaterialTheme.colorScheme.background.luminance() < 0.5f
    val barContainerColor = if (isOnWave || isDark) {
        Color.Black
    } else {
        MaterialTheme.colorScheme.background
    }
    val barUnselectedColor = if (isOnWave || isDark) {
        Color.White.copy(alpha = 0.42f)
    } else {
        MaterialTheme.colorScheme.onSurfaceVariant
    }

    val bottomContentPadding = when {
        showMiniPlayer && isWideScreen -> 92.dp
        showMiniPlayer -> 74.dp
        isWideScreen -> 20.dp
        else -> 8.dp
    }

    val contentPane: @Composable (Modifier) -> Unit = { paneModifier ->
        Box(modifier = paneModifier) {
            NavHost(
                navController = navController,
                startDestination = Routes.WAVE,
                modifier = Modifier.fillMaxSize(),
            ) {
                composable(Routes.WAVE) {
                    WaveScreen(
                        onOpenAccounts = onOpenAccounts,
                        onOpenSearch = { navigateToRootTab(navController, Routes.SEARCH) },
                        onOpenPlayer = { if (hasActiveTrack) showFullPlayer = true },
                        onOpenTarget = openTarget,
                    )
                }

                composable(Routes.HOME) {
                    HomeFeedScreen(
                        currentTrackId = currentTrackId,
                        isPlaying = isPlaying,
                        bottomContentPadding = bottomContentPadding,
                        onOpenTarget = openTarget,
                    )
                }

                composable(Routes.SEARCH) {
                    SearchScreen(
                        currentTrackId = currentTrackId,
                        isPlaying = isPlaying,
                        bottomContentPadding = bottomContentPadding,
                        onOpenTarget = openTarget,
                        initialQuery = pendingSearchQuery,
                        initialQueryToken = pendingSearchToken,
                        onConsumeInitialQuery = { pendingSearchQuery = "" },
                        onOpenRecognize = {
                            navController.navigate(Routes.RECOGNIZE) {
                                launchSingleTop = true
                            }
                        },
                    )
                }

                composable(Routes.RECOGNIZE) {
                    RecognizeScreen(
                        bottomContentPadding = bottomContentPadding,
                        onBack = { navController.popBackStack() },
                        onOpenSearchWithQuery = { searchQuery ->
                            pendingSearchQuery = searchQuery
                            pendingSearchToken++
                            navController.popBackStack()
                            navigateToRootTab(navController, Routes.SEARCH)
                        },
                    )
                }

                composable(Routes.COLLECTION) {
                    CollectionScreen(
                        authState = authState,
                        bottomContentPadding = bottomContentPadding,
                        onOpenTarget = openTarget,
                        onOpenAccounts = onOpenAccounts,
                        onOpenSettings = {
                            navController.navigate(Routes.SETTINGS) {
                                launchSingleTop = true
                            }
                        },
                    )
                }

                composable(Routes.SETTINGS) {
                    SettingsScreen(
                        authState = authState,
                        bottomContentPadding = bottomContentPadding,
                        onBack = { navController.popBackStack() },
                        onOpenAccounts = onOpenAccounts,
                        onOpenEq = {
                            navController.navigate(Routes.EQ) {
                                launchSingleTop = true
                            }
                        },
                        onOpenOffline = {
                            navController.navigate(Routes.OFFLINE) {
                                launchSingleTop = true
                            }
                        },
                    )
                }

                composable(Routes.OFFLINE) {
                    OfflineScreen(
                        currentTrackId = currentTrackId,
                        isPlaying = isPlaying,
                        bottomContentPadding = bottomContentPadding,
                        onBack = { navController.popBackStack() },
                    )
                }

                composable(Routes.EQ) {
                    EqScreen(
                        bottomContentPadding = bottomContentPadding,
                        onBack = { navController.popBackStack() },
                    )
                }

                composable(Routes.HISTORY) {
                    HistoryScreen(
                        currentTrackId = currentTrackId,
                        isPlaying = isPlaying,
                        bottomContentPadding = bottomContentPadding,
                        onBack = { navController.popBackStack() },
                        onOpenTarget = openTarget,
                    )
                }

                composable(Routes.TRACKLIST_LIKES) {
                    TrackListScreen(
                        source = TrackListSource.Likes,
                        currentTrackId = currentTrackId,
                        isPlaying = isPlaying,
                        bottomContentPadding = bottomContentPadding,
                        onBack = { navController.popBackStack() },
                        onOpenTarget = openTarget,
                    )
                }

                composable(Routes.TRACKLIST_VK_MY_AUDIOS) {
                    TrackListScreen(
                        source = TrackListSource.VkMyAudios,
                        currentTrackId = currentTrackId,
                        isPlaying = isPlaying,
                        bottomContentPadding = bottomContentPadding,
                        onBack = { navController.popBackStack() },
                        onOpenTarget = openTarget,
                    )
                }

                composable(
                    route = Routes.TRACKLIST_ALBUM,
                    arguments = listOf(navArgument("id") { type = NavType.StringType }),
                ) { entry ->
                    val id = entry.arguments?.getString("id").orEmpty()
                    TrackListScreen(
                        source = TrackListSource.Album(id = id),
                        currentTrackId = currentTrackId,
                        isPlaying = isPlaying,
                        bottomContentPadding = bottomContentPadding,
                        onBack = { navController.popBackStack() },
                        onOpenTarget = openTarget,
                    )
                }

                composable(
                    route = Routes.TRACKLIST_PLAYLIST,
                    arguments = listOf(
                        navArgument("uid") { type = NavType.StringType },
                        navArgument("kind") { type = NavType.StringType },
                    ),
                ) { entry ->
                    val uid = entry.arguments?.getString("uid").orEmpty()
                    val kind = entry.arguments?.getString("kind").orEmpty()
                    TrackListScreen(
                        source = TrackListSource.Playlist(uid = uid, kind = kind),
                        currentTrackId = currentTrackId,
                        isPlaying = isPlaying,
                        bottomContentPadding = bottomContentPadding,
                        onBack = { navController.popBackStack() },
                        onOpenTarget = openTarget,
                    )
                }

                composable(
                    route = Routes.TRACKLIST_VK_PLAYLIST,
                    arguments = listOf(
                        navArgument("owner") { type = NavType.StringType },
                        navArgument("playlistId") { type = NavType.StringType },
                        navArgument("ak") {
                            type = NavType.StringType
                            defaultValue = ""
                        },
                    ),
                ) { entry ->
                    val owner = entry.arguments?.getString("owner").orEmpty()
                    val playlistId = entry.arguments?.getString("playlistId").orEmpty()
                    val accessKey = entry.arguments?.getString("ak").orEmpty()
                    TrackListScreen(
                        source = TrackListSource.VkPlaylist(
                            ownerId = owner,
                            playlistId = playlistId,
                            accessKey = accessKey,
                        ),
                        currentTrackId = currentTrackId,
                        isPlaying = isPlaying,
                        bottomContentPadding = bottomContentPadding,
                        onBack = { navController.popBackStack() },
                        onOpenTarget = openTarget,
                    )
                }

                composable(
                    route = Routes.ARTIST,
                    arguments = listOf(navArgument("id") { type = NavType.StringType }),
                ) { entry ->
                    val id = entry.arguments?.getString("id").orEmpty()
                    ArtistScreen(
                        artistId = id,
                        currentTrackId = currentTrackId,
                        isPlaying = isPlaying,
                        bottomContentPadding = bottomContentPadding,
                        yandexLoggedIn = authState.yandexLoggedIn,
                        vkLoggedIn = authState.vkLoggedIn,
                        onBack = { navController.popBackStack() },
                        onOpenTarget = openTarget,
                        onSwitchToWave = switchToWave,
                    )
                }
            }

            AnimatedVisibility(
                visible = showMiniPlayer,
                enter = slideInVertically(initialOffsetY = { it }) + fadeIn(),
                exit = slideOutVertically(targetOffsetY = { it }) + fadeOut(),
                modifier = Modifier
                    .align(Alignment.BottomCenter)
                    .fillMaxWidth()
                    .then(if (isWideScreen) Modifier.navigationBarsPadding() else Modifier)
                    .padding(horizontal = 12.dp, vertical = 8.dp),
            ) {
                val activeTrack = effectiveTrack
                if (activeTrack != null) {
                    val posSec = if (isControllingRemote) {
                        val elapsed = if (remoteState.playing && remoteState.updatedAtMs > 0uL) {
                            ((System.currentTimeMillis().toLong() - remoteState.updatedAtMs.toLong()).coerceAtLeast(0L)) / 1000f
                        } else {
                            0f
                        }
                        remoteState.positionSec + elapsed
                    } else {
                        snapshot?.positionSec ?: 0f
                    }
                    val durSec = if (isControllingRemote) {
                        remoteState.durationSec
                    } else {
                        snapshot?.durationSec ?: 0f
                    }
                    MiniPlayerBar(
                        track = activeTrack,
                        isPlaying = isPlaying,
                        isLoading = !isControllingRemote && (snapshot?.loading == true),
                        liked = !isControllingRemote && (snapshot?.liked == true),
                        positionSec = posSec,
                        durationSec = durSec,
                        remoteDeviceTitle = if (isControllingRemote) remoteState.deviceTitle else null,
                        onOpenPlayer = { showFullPlayer = true },
                        onTogglePlayPause = { PlayerRepository.playPauseSmart() },
                        onToggleLike = { PlayerRepository.toggleLike() },
                        onNext = { PlayerRepository.nextSmart() },
                        onPrev = { PlayerRepository.prevSmart() },
                    )
                }
            }
        }
    }

    Box(modifier = modifier.fillMaxSize()) {
        if (isWideScreen) {
            Row(modifier = Modifier.fillMaxSize()) {
                NavigationRail(
                    containerColor = barContainerColor,
                    modifier = Modifier
                        .fillMaxHeight()
                        .statusBarsPadding()
                        .navigationBarsPadding(),
                ) {
                    Spacer(modifier = Modifier.weight(1f))
                    RootTabs.forEach { tab ->
                        val selected = activeTabRoute == tab.route
                        val tint = when {
                            selected && tab.route == Routes.WAVE -> YaMusicColors.YandexYellow
                            selected -> if (isDark || isOnWave) Color.White else MaterialTheme.colorScheme.onSurface
                            else -> barUnselectedColor
                        }
                        NavigationRailItem(
                            selected = selected,
                            onClick = { navigateToRootTab(navController, tab.route) },
                            icon = {
                                Icon(
                                    imageVector = if (selected) tab.selectedIcon else tab.unselectedIcon,
                                    contentDescription = stringResource(tab.labelRes),
                                    modifier = Modifier.size(26.dp),
                                )
                            },
                            colors = NavigationRailItemDefaults.colors(
                                selectedIconColor = tint,
                                indicatorColor = Color.Transparent,
                                unselectedIconColor = barUnselectedColor,
                            ),
                        )
                    }
                    Spacer(modifier = Modifier.weight(1f))
                }

                contentPane(
                    Modifier
                        .weight(1f)
                        .fillMaxHeight(),
                )
            }
        } else {
            Column(modifier = Modifier.fillMaxSize()) {
                contentPane(
                    Modifier
                        .weight(1f)
                        .fillMaxWidth(),
                )

                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .background(barContainerColor)
                        .navigationBarsPadding(),
                ) {
                    if (!isDark && !isOnWave) {
                        HorizontalDivider(color = MaterialTheme.colorScheme.outline.copy(alpha = 0.4f))
                    }
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .height(52.dp),
                        horizontalArrangement = Arrangement.SpaceEvenly,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        RootTabs.forEach { tab ->
                            val selected = activeTabRoute == tab.route
                            val label = stringResource(tab.labelRes)
                            val tint = when {
                                selected && tab.route == Routes.WAVE -> YaMusicColors.YandexYellow
                                selected -> if (isDark || isOnWave) Color.White else MaterialTheme.colorScheme.onSurface
                                else -> barUnselectedColor
                            }
                            Box(
                                modifier = Modifier
                                    .weight(1f)
                                    .fillMaxHeight()
                                    .semantics { contentDescription = label }
                                    .clickable(
                                        interactionSource = remember { MutableInteractionSource() },
                                        indication = null,
                                        role = Role.Tab,
                                        onClick = { navigateToRootTab(navController, tab.route) },
                                    ),
                                contentAlignment = Alignment.Center,
                            ) {
                                Icon(
                                    imageVector = if (selected) tab.selectedIcon else tab.unselectedIcon,
                                    contentDescription = label,
                                    tint = tint,
                                    modifier = Modifier.size(26.dp),
                                )
                            }
                        }
                    }
                }
            }
        }

        AnimatedVisibility(
            visible = showFullPlayer && hasActiveTrack,
            enter = slideInVertically(
                initialOffsetY = { it },
                animationSpec = tween(durationMillis = 280),
            ) + fadeIn(animationSpec = tween(durationMillis = 200)),
            exit = slideOutVertically(
                targetOffsetY = { it },
                animationSpec = tween(durationMillis = 240),
            ) + fadeOut(animationSpec = tween(durationMillis = 180)),
            modifier = Modifier.fillMaxSize(),
        ) {
            BackHandler(enabled = showFullPlayer) { showFullPlayer = false }
            FullPlayerScreen(
                onDismiss = { showFullPlayer = false },
                onOpenTarget = { target ->
                    showFullPlayer = false
                    openTarget(target)
                },
                modifier = Modifier.fillMaxSize(),
            )
        }
    }
}
