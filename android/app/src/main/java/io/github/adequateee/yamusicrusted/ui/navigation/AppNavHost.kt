package io.github.adequateee.yamusicrusted.ui.navigation

import android.net.Uri
import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Home
import androidx.compose.material.icons.rounded.LibraryMusic
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material.icons.rounded.Waves
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.NavigationBarItemDefaults
import androidx.compose.material3.NavigationRail
import androidx.compose.material3.NavigationRailItem
import androidx.compose.material3.NavigationRailItemDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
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
    val icon: ImageVector,
)

private val RootTabs = listOf(
    RootTab(Routes.WAVE, R.string.nav_wave, Icons.Rounded.Waves),
    RootTab(Routes.HOME, R.string.nav_home, Icons.Rounded.Home),
    RootTab(Routes.SEARCH, R.string.nav_search, Icons.Rounded.Search),
    RootTab(Routes.COLLECTION, R.string.nav_collection, Icons.Rounded.LibraryMusic),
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
    val currentTrackId = snapshot?.track?.id
    val isPlaying = snapshot?.playing == true
    val hasActiveTrack = snapshot?.track != null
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

    val barContainerColor = if (isOnWave) {
        Color(0xFF0A0A0D)
    } else {
        MaterialTheme.colorScheme.surface
    }
    val barUnselectedColor = if (isOnWave) {
        Color.White.copy(alpha = 0.6f)
    } else {
        MaterialTheme.colorScheme.onSurfaceVariant
    }
    val barSelectedTextColor = if (isOnWave) {
        YaMusicColors.YandexYellow
    } else {
        MaterialTheme.colorScheme.onSurface
    }

    val bottomContentPadding = when {
        showMiniPlayer && isWideScreen -> 96.dp
        showMiniPlayer -> 78.dp
        isWideScreen -> 20.dp
        else -> 0.dp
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
                val snap = snapshot
                if (snap != null) {
                    MiniPlayerBar(
                        snapshot = snap,
                        onOpenPlayer = { showFullPlayer = true },
                        onTogglePlayPause = { PlayerRepository.playPause() },
                        onToggleLike = { PlayerRepository.toggleLike() },
                        onNext = { PlayerRepository.next() },
                        onPrev = { PlayerRepository.prev() },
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
                        NavigationRailItem(
                            selected = selected,
                            onClick = { navigateToRootTab(navController, tab.route) },
                            icon = {
                                Icon(
                                    imageVector = tab.icon,
                                    contentDescription = stringResource(tab.labelRes),
                                )
                            },
                            label = {
                                Text(
                                    text = stringResource(tab.labelRes),
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                    fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Medium,
                                )
                            },
                            colors = NavigationRailItemDefaults.colors(
                                selectedIconColor = Color(0xFF141414),
                                selectedTextColor = barSelectedTextColor,
                                indicatorColor = YaMusicColors.YandexYellow,
                                unselectedIconColor = barUnselectedColor,
                                unselectedTextColor = barUnselectedColor,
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

                NavigationBar(
                    containerColor = barContainerColor,
                    tonalElevation = 0.dp,
                ) {
                    RootTabs.forEach { tab ->
                        val selected = activeTabRoute == tab.route
                        NavigationBarItem(
                            selected = selected,
                            onClick = { navigateToRootTab(navController, tab.route) },
                            icon = {
                                Icon(
                                    imageVector = tab.icon,
                                    contentDescription = stringResource(tab.labelRes),
                                )
                            },
                            label = {
                                Text(
                                    text = stringResource(tab.labelRes),
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                    fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Medium,
                                )
                            },
                            colors = NavigationBarItemDefaults.colors(
                                selectedIconColor = Color(0xFF141414),
                                selectedTextColor = barSelectedTextColor,
                                indicatorColor = YaMusicColors.YandexYellow,
                                unselectedIconColor = barUnselectedColor,
                                unselectedTextColor = barUnselectedColor,
                            ),
                        )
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
