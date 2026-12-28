package io.github.adequateee.yamusicrusted.media

import android.net.Uri
import android.util.Log
import androidx.annotation.OptIn
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.util.UnstableApi
import io.github.adequateee.yamusicrusted.core.CatalogRepository
import io.github.adequateee.yamusicrusted.core.OfflineRepository
import io.github.adequateee.yamusicrusted.core.PlayerRepository
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import uniffi.yamusic.CardDto
import uniffi.yamusic.OfflineCollectionDto
import uniffi.yamusic.OfflineTrackDto
import uniffi.yamusic.TrackDto
import uniffi.yamusic.offlineListCollections
import uniffi.yamusic.offlineListTracks
import java.io.File
import java.util.Locale

data class AutoTrack(
    val id: String,
    val title: String,
    val artists: String,
    val albumTitle: String = "",
    val version: String = "",
    val coverUrl: String? = null,
    val isVk: Boolean = false,
)

data class AutoPlaylistCard(
    val mediaId: String,
    val title: String,
    val subtitle: String = "",
    val coverUrl: String? = null,
)

data class AutoPlaylistContent(
    val id: String,
    val title: String,
    val subtitle: String = "",
    val coverUrl: String? = null,
    val tracks: List<AutoTrack>,
)

data class AutoWaveSeed(
    val name: String,
    val description: String = "",
    val coverUrl: String? = null,
    val seeds: List<String>,
)

data class AutoCollectionSummary(
    val likesCount: Int = 0,
    val likesCover: String? = null,
    val hasVkAudios: Boolean = false,
    val vkAudiosCount: Int = 0,
    val yandexPlaylistsCount: Int = 0,
    val vkPlaylistsCount: Int = 0,
)

data class AutoOfflineCollection(
    val key: String,
    val title: String,
    val subtitle: String = "",
    val coverUrl: String? = null,
    val trackIds: List<String> = emptyList(),
)

data class AutoSearchResults(
    val yandexTracks: List<AutoTrack> = emptyList(),
    val vkTracks: List<AutoTrack> = emptyList(),
)

interface AutoDataSource {
    suspend fun getWaveWheel(): List<AutoWaveSeed>
    suspend fun getCollectionSummary(): AutoCollectionSummary
    suspend fun getLikesTracks(): List<AutoTrack>
    suspend fun getHistoryTracks(): List<AutoTrack>
    suspend fun getVkAudiosTracks(): List<AutoTrack>
    suspend fun getYandexPlaylists(): List<AutoPlaylistCard>
    suspend fun getVkPlaylists(): List<AutoPlaylistCard>
    suspend fun getYandexPlaylist(uid: String, kind: String): AutoPlaylistContent?
    suspend fun getVkPlaylist(
        ownerId: String,
        playlistId: String,
        accessKey: String,
    ): AutoPlaylistContent?
    suspend fun getOfflineTracks(): List<AutoTrack>
    suspend fun getOfflineCollections(): List<AutoOfflineCollection>
    suspend fun search(query: String): AutoSearchResults
}

interface AutoPlayerActions {
    fun startWave()
    fun startVkMix()
    fun startMixedWave()
    fun startSeed(station: String, header: String, title: String)
    fun playList(
        kind: String,
        id: String,
        title: String,
        trackIds: List<String>,
        startIndex: Int,
    )
    fun playOfflineCollection(
        key: String,
        title: String,
        trackIds: List<String>,
        startIndex: Int,
    )
    fun playTrackFromSearch(trackId: String)
}

sealed interface AutoNodeId {
    data object Root : AutoNodeId
    data object TabWave : AutoNodeId
    data object TabCollection : AutoNodeId
    data object TabOffline : AutoNodeId
    data object NodeLikes : AutoNodeId
    data object NodeHistory : AutoNodeId
    data object NodeVkAudios : AutoNodeId
    data object NodePlaylistsYm : AutoNodeId
    data object NodePlaylistsVk : AutoNodeId
    data object PlayWave : AutoNodeId
    data object PlayVkMix : AutoNodeId
    data object PlayMixedWave : AutoNodeId

    data class PlaySeed(
        val seeds: List<String>,
        val header: String = "",
        val title: String = "",
    ) : AutoNodeId

    data class YandexPlaylist(
        val uid: String,
        val kind: String,
    ) : AutoNodeId

    data class VkPlaylist(
        val ownerId: String,
        val playlistId: String,
        val accessKey: String,
    ) : AutoNodeId

    data object OfflineAll : AutoNodeId

    data class OfflineCollection(
        val key: String,
    ) : AutoNodeId

    data class PlayTrack(
        val trackId: String,
        val contextId: String? = null,
    ) : AutoNodeId

    companion object {
        private const val LIST_YM_PREFIX = "list:ym:"
        private const val LIST_VK_PREFIX = "list:vk:"

        fun encodeSegment(value: String): String {
            if (value.isEmpty()) return ""
            val sb = StringBuilder(value.length)
            for (ch in value) {
                when (ch) {
                    '%' -> sb.append("%25")
                    ':' -> sb.append("%3A")
                    '/' -> sb.append("%2F")
                    ',' -> sb.append("%2C")
                    else -> sb.append(ch)
                }
            }
            return sb.toString()
        }

        fun decodeSegment(encoded: String): String {
            if (encoded.isEmpty() || !encoded.contains('%')) return encoded
            val sb = StringBuilder(encoded.length)
            var i = 0
            while (i < encoded.length) {
                val ch = encoded[i]
                if (ch == '%' && i + 2 < encoded.length) {
                    val code = encoded.substring(i + 1, i + 3).toIntOrNull(16)
                    if (code != null) {
                        sb.append(code.toChar())
                        i += 3
                        continue
                    }
                }
                sb.append(ch)
                i++
            }
            return sb.toString()
        }

        fun encode(node: AutoNodeId): String = when (node) {
            Root -> AutoBrowseTree.ROOT_ID
            TabWave -> AutoBrowseTree.TAB_WAVE
            TabCollection -> AutoBrowseTree.TAB_COLLECTION
            TabOffline -> AutoBrowseTree.TAB_OFFLINE
            NodeLikes -> AutoBrowseTree.NODE_LIKES
            NodeHistory -> AutoBrowseTree.NODE_HISTORY
            NodeVkAudios -> AutoBrowseTree.NODE_VK_AUDIOS
            NodePlaylistsYm -> AutoBrowseTree.NODE_PLAYLISTS_YM
            NodePlaylistsVk -> AutoBrowseTree.NODE_PLAYLISTS_VK
            PlayWave -> AutoBrowseTree.PLAY_WAVE
            PlayVkMix -> AutoBrowseTree.PLAY_VK_MIX
            PlayMixedWave -> AutoBrowseTree.PLAY_MIXED_WAVE
            is PlaySeed -> {
                val encSeeds = node.seeds.joinToString(",") { encodeSegment(it) }
                "${AutoBrowseTree.PLAY_SEED_PREFIX}$encSeeds:${encodeSegment(node.header)}:${encodeSegment(node.title)}"
            }
            is YandexPlaylist -> {
                "$LIST_YM_PREFIX${encodeSegment(node.uid)}:${encodeSegment(node.kind)}"
            }
            is VkPlaylist -> {
                "$LIST_VK_PREFIX${encodeSegment(node.ownerId)}:${encodeSegment(node.playlistId)}:${encodeSegment(node.accessKey)}"
            }
            OfflineAll -> AutoBrowseTree.OFFLINE_ALL
            is OfflineCollection -> {
                "${AutoBrowseTree.OFFLINE_COL_PREFIX}${encodeSegment(node.key)}"
            }
            is PlayTrack -> {
                val encTrack = encodeSegment(node.trackId)
                val ctx = node.contextId?.takeIf { it.isNotBlank() }
                if (ctx == null) {
                    "${AutoBrowseTree.LIST_PLAY_PREFIX}$encTrack"
                } else {
                    "${AutoBrowseTree.LIST_PLAY_PREFIX}$encTrack:${encodeSegment(ctx)}"
                }
            }
        }

        fun parse(mediaId: String): AutoNodeId? {
            return when {
            mediaId == AutoBrowseTree.ROOT_ID -> Root
            mediaId == AutoBrowseTree.TAB_WAVE -> TabWave
            mediaId == AutoBrowseTree.TAB_COLLECTION -> TabCollection
            mediaId == AutoBrowseTree.TAB_OFFLINE -> TabOffline
            mediaId == AutoBrowseTree.NODE_LIKES -> NodeLikes
            mediaId == AutoBrowseTree.NODE_HISTORY -> NodeHistory
            mediaId == AutoBrowseTree.NODE_VK_AUDIOS -> NodeVkAudios
            mediaId == AutoBrowseTree.NODE_PLAYLISTS_YM -> NodePlaylistsYm
            mediaId == AutoBrowseTree.NODE_PLAYLISTS_VK -> NodePlaylistsVk
            mediaId == AutoBrowseTree.PLAY_WAVE -> PlayWave
            mediaId == AutoBrowseTree.PLAY_VK_MIX -> PlayVkMix
            mediaId == AutoBrowseTree.PLAY_MIXED_WAVE -> PlayMixedWave
            mediaId == AutoBrowseTree.OFFLINE_ALL -> OfflineAll
            mediaId.startsWith(AutoBrowseTree.PLAY_SEED_PREFIX) -> {
                val rest = mediaId.removePrefix(AutoBrowseTree.PLAY_SEED_PREFIX)
                if (rest.isEmpty()) return null
                val parts = rest.split(':')
                if (parts.size == 3) {
                    val seeds = if (parts[0].isEmpty()) {
                        emptyList()
                    } else {
                        parts[0].split(',').map(::decodeSegment).filter { it.isNotBlank() }
                    }
                    PlaySeed(
                        seeds = seeds,
                        header = decodeSegment(parts[1]),
                        title = decodeSegment(parts[2]),
                    )
                } else {
                    val raw = decodeSegment(rest).trim()
                    if (raw.isEmpty()) null else PlaySeed(seeds = listOf(raw))
                }
            }
            mediaId.startsWith(LIST_YM_PREFIX) -> {
                val rest = mediaId.removePrefix(LIST_YM_PREFIX)
                val parts = rest.split(':')
                if (parts.size != 2) return null
                val uid = decodeSegment(parts[0])
                val kind = decodeSegment(parts[1])
                if (uid.isBlank() || kind.isBlank()) null else YandexPlaylist(uid, kind)
            }
            mediaId.startsWith(LIST_VK_PREFIX) -> {
                val rest = mediaId.removePrefix(LIST_VK_PREFIX)
                val parts = rest.split(':')
                if (parts.size != 3) return null
                val ownerId = decodeSegment(parts[0])
                val playlistId = decodeSegment(parts[1])
                val accessKey = decodeSegment(parts[2])
                if (ownerId.isBlank() || playlistId.isBlank()) {
                    null
                } else {
                    VkPlaylist(ownerId, playlistId, accessKey)
                }
            }
            mediaId.startsWith(AutoBrowseTree.OFFLINE_COL_PREFIX) -> {
                val key = decodeSegment(mediaId.removePrefix(AutoBrowseTree.OFFLINE_COL_PREFIX))
                if (key.isBlank()) null else OfflineCollection(key)
            }
            mediaId.startsWith(AutoBrowseTree.LIST_PLAY_PREFIX) -> {
                val rest = mediaId.removePrefix(AutoBrowseTree.LIST_PLAY_PREFIX)
                if (rest.isEmpty()) return null
                val parts = rest.split(':')
                when (parts.size) {
                    1 -> {
                        val trackId = decodeSegment(parts[0])
                        if (trackId.isBlank()) null else PlayTrack(trackId = trackId)
                    }
                    2 -> {
                        val trackId = decodeSegment(parts[0])
                        val contextId = decodeSegment(parts[1]).takeIf { it.isNotBlank() }
                        if (trackId.isBlank()) null else PlayTrack(trackId = trackId, contextId = contextId)
                    }
                    else -> null
                }
            }
            else -> null
        }
        }
    }
}

class DefaultAutoDataSource : AutoDataSource {
    override suspend fun getWaveWheel(): List<AutoWaveSeed> = withContext(Dispatchers.IO) {
        if (!PlayerRepository.authState.value.yandexLoggedIn) {
            return@withContext emptyList()
        }
        val activeSeeds = safeCall("getActiveWaveSeeds", emptyList()) {
            CatalogRepository.getActiveWaveSeeds()
        }
        val items = safeCall("getWaveWheel", emptyList()) {
            CatalogRepository.getWaveWheel(seeds = activeSeeds)
        }
        items.map { item ->
            AutoWaveSeed(
                name = item.name,
                description = item.description,
                coverUrl = item.coverUrl,
                seeds = item.seeds.filter { it.isNotBlank() },
            )
        }
    }

    override suspend fun getCollectionSummary(): AutoCollectionSummary = withContext(Dispatchers.IO) {
        val col = safeCallOrNull("getCollection") {
            CatalogRepository.getCollection()
        } ?: return@withContext AutoCollectionSummary()
        AutoCollectionSummary(
            likesCount = col.likesCount.coerceAtMost(Int.MAX_VALUE.toULong()).toInt(),
            likesCover = col.likesCover,
            hasVkAudios = col.vkAudiosCount > 0UL || col.vkAudiosPreview.isNotEmpty(),
            vkAudiosCount = col.vkAudiosCount.coerceAtMost(Int.MAX_VALUE.toULong()).toInt(),
            yandexPlaylistsCount = col.yandexPlaylists.size,
            vkPlaylistsCount = col.vkPlaylists.size,
        )
    }

    override suspend fun getLikesTracks(): List<AutoTrack> = withContext(Dispatchers.IO) {
        safeCallOrNull("getLikesPage") {
            CatalogRepository.getLikesPage()
        }?.tracks?.map { it.toAutoTrack() }.orEmpty()
    }

    override suspend fun getHistoryTracks(): List<AutoTrack> = withContext(Dispatchers.IO) {
        val days = safeCall("getHistoryPage", emptyList()) {
            CatalogRepository.getHistoryPage()
        }
        val seen = HashSet<String>()
        val result = ArrayList<AutoTrack>()
        for (day in days) {
            for (track in day.tracks) {
                if (seen.add(track.id)) {
                    result.add(track.toAutoTrack())
                }
            }
        }
        result
    }

    override suspend fun getVkAudiosTracks(): List<AutoTrack> = withContext(Dispatchers.IO) {
        safeCallOrNull("getVkAudiosPage") {
            CatalogRepository.getVkAudiosPage()
        }?.tracks?.map { it.toAutoTrack() }.orEmpty()
    }

    override suspend fun getYandexPlaylists(): List<AutoPlaylistCard> = withContext(Dispatchers.IO) {
        val col = safeCallOrNull("getCollection(ymPlaylists)") {
            CatalogRepository.getCollection()
        } ?: return@withContext emptyList()
        val seen = HashSet<String>()
        col.yandexPlaylists.mapNotNull { card ->
            val node = parseYandexPlaylistTarget(card.target) ?: return@mapNotNull null
            val mediaId = AutoNodeId.encode(node)
            if (!seen.add(mediaId)) return@mapNotNull null
            card.toPlaylistCard(mediaId)
        }
    }

    override suspend fun getVkPlaylists(): List<AutoPlaylistCard> = withContext(Dispatchers.IO) {
        val col = safeCallOrNull("getCollection(vkPlaylists)") {
            CatalogRepository.getCollection()
        } ?: return@withContext emptyList()
        val seen = HashSet<String>()
        col.vkPlaylists.mapNotNull { card ->
            val node = parseVkPlaylistTarget(card.target) ?: return@mapNotNull null
            val mediaId = AutoNodeId.encode(node)
            if (!seen.add(mediaId)) return@mapNotNull null
            card.toPlaylistCard(mediaId)
        }
    }

    override suspend fun getYandexPlaylist(uid: String, kind: String): AutoPlaylistContent? =
        withContext(Dispatchers.IO) {
            val page = safeCallOrNull("getPlaylistPage($uid:$kind)") {
                CatalogRepository.getPlaylistPage(uid = uid, kind = kind)
            } ?: return@withContext null
            AutoPlaylistContent(
                id = "$uid:$kind",
                title = page.title,
                subtitle = page.subtitle,
                coverUrl = page.coverUrl,
                tracks = page.tracks.map { it.toAutoTrack() },
            )
        }

    override suspend fun getVkPlaylist(
        ownerId: String,
        playlistId: String,
        accessKey: String,
    ): AutoPlaylistContent? = withContext(Dispatchers.IO) {
        val page = safeCallOrNull("getVkPlaylistPage($ownerId:$playlistId)") {
            CatalogRepository.getVkPlaylistPage(
                ownerId = ownerId,
                playlistId = playlistId,
                accessKey = accessKey,
            )
        } ?: return@withContext null
        AutoPlaylistContent(
            id = "vk:$ownerId:$playlistId",
            title = page.title,
            subtitle = page.subtitle,
            coverUrl = page.coverUrl,
            tracks = page.tracks.map { it.toAutoTrack() },
        )
    }

    override suspend fun getOfflineTracks(): List<AutoTrack> = withContext(Dispatchers.IO) {
        val cached = OfflineRepository.tracks.value
        val dtos = cached.ifEmpty {
            safeCall("offlineListTracks", emptyList()) {
                offlineListTracks()
            }
        }
        dtos.map { it.toAutoTrack() }
    }

    override suspend fun getOfflineCollections(): List<AutoOfflineCollection> =
        withContext(Dispatchers.IO) {
            val cached = OfflineRepository.collections.value
            val dtos = cached.ifEmpty {
                safeCall("offlineListCollections", emptyList()) {
                    offlineListCollections()
                }
            }
            dtos.map { it.toAutoOfflineCollection() }
        }

    override suspend fun search(query: String): AutoSearchResults = withContext(Dispatchers.IO) {
        val result = safeCallOrNull("search($query)") {
            CatalogRepository.search(query)
        } ?: return@withContext AutoSearchResults()
        AutoSearchResults(
            yandexTracks = result.tracks.map { it.toAutoTrack() },
            vkTracks = result.vkTracks.map { it.toAutoTrack() },
        )
    }

    private fun TrackDto.toAutoTrack(): AutoTrack = AutoTrack(
        id = id,
        title = title,
        artists = artists,
        albumTitle = albumTitle,
        version = version,
        coverUrl = coverUrl,
        isVk = isVk,
    )

    private fun OfflineTrackDto.toAutoTrack(): AutoTrack = AutoTrack(
        id = id,
        title = title,
        artists = artists,
        albumTitle = albumTitle,
        version = version,
        coverUrl = localPathToUriString(coverPath),
        isVk = isVk,
    )

    private fun OfflineCollectionDto.toAutoOfflineCollection(): AutoOfflineCollection =
        AutoOfflineCollection(
            key = key,
            title = title,
            subtitle = subtitle,
            coverUrl = localPathToUriString(coverPath),
            trackIds = trackIds,
        )

    private fun CardDto.toPlaylistCard(mediaId: String): AutoPlaylistCard = AutoPlaylistCard(
        mediaId = mediaId,
        title = title,
        subtitle = subtitle,
        coverUrl = coverUrl,
    )

    private inline fun <T> safeCall(name: String, fallback: T, block: () -> T): T {
        return try {
            block()
        } catch (e: CancellationException) {
            throw e
        } catch (t: Throwable) {
            Log.w(TAG, "$name failed", t)
            fallback
        }
    }

    private inline fun <T : Any> safeCallOrNull(name: String, block: () -> T): T? {
        return try {
            block()
        } catch (e: CancellationException) {
            throw e
        } catch (t: Throwable) {
            Log.w(TAG, "$name failed", t)
            null
        }
    }

    companion object {
        private const val TAG = "AutoBrowseTree"

        internal fun parseYandexPlaylistTarget(target: String): AutoNodeId.YandexPlaylist? {
            val trimmed = target.trim()
            if (!trimmed.startsWith("playlist:")) return null
            val parts = trimmed.removePrefix("playlist:").split(':', limit = 2)
            val uid = parts.getOrNull(0)?.trim().orEmpty()
            val kind = parts.getOrNull(1)?.trim().orEmpty()
            return if (uid.isEmpty() || kind.isEmpty()) null else AutoNodeId.YandexPlaylist(uid, kind)
        }

        internal fun parseVkPlaylistTarget(target: String): AutoNodeId.VkPlaylist? {
            val trimmed = target.trim()
            if (!trimmed.startsWith("vk:playlist:")) return null
            val parts = trimmed.removePrefix("vk:playlist:").split(':', limit = 3)
            val ownerId = parts.getOrNull(0)?.trim().orEmpty()
            val playlistId = parts.getOrNull(1)?.trim().orEmpty()
            val accessKey = parts.getOrNull(2)?.trim().orEmpty()
            return if (ownerId.isEmpty() || playlistId.isEmpty()) {
                null
            } else {
                AutoNodeId.VkPlaylist(ownerId, playlistId, accessKey)
            }
        }
    }
}

class DefaultAutoPlayerActions : AutoPlayerActions {
    override fun startWave() = PlayerRepository.startWave()

    override fun startVkMix() = PlayerRepository.startVkMix()

    override fun startMixedWave() = PlayerRepository.startMixedWave()

    override fun startSeed(station: String, header: String, title: String) {
        CatalogRepository.startSeed(station = station, header = header, title = title)
    }

    override fun playList(
        kind: String,
        id: String,
        title: String,
        trackIds: List<String>,
        startIndex: Int,
    ) {
        CatalogRepository.playList(
            kind = kind,
            id = id,
            title = title,
            trackIds = trackIds,
            startIndex = startIndex,
        )
    }

    override fun playOfflineCollection(
        key: String,
        title: String,
        trackIds: List<String>,
        startIndex: Int,
    ) {
        OfflineRepository.playCollection(
            key = key,
            title = title,
            trackIds = trackIds,
            startIndex = startIndex,
        )
    }

    override fun playTrackFromSearch(trackId: String) {
        if (OfflineRepository.isSaved(trackId)) {
            OfflineRepository.playCollection(
                key = "search",
                title = "",
                trackIds = listOf(trackId),
                startIndex = 0,
            )
        } else {
            CatalogRepository.playList(
                kind = "tracks",
                id = "search",
                title = "",
                trackIds = listOf(trackId),
                startIndex = 0,
            )
        }
    }
}

@OptIn(UnstableApi::class)
class AutoBrowseTree(
    private val dataSource: AutoDataSource = DefaultAutoDataSource(),
    private val playerActions: AutoPlayerActions = DefaultAutoPlayerActions(),
    private val uriParser: (String) -> Uri? = ::defaultUriParser,
    private val isRuProvider: () -> Boolean = { Locale.getDefault().language == "ru" },
    private val rootTitle: String? = null,
) {
    private val isRu: Boolean
        get() = isRuProvider()

    fun rootItem(): MediaItem {
        val title = rootTitle?.takeIf { it.isNotBlank() }
            ?: if (isRu) "Я.Музыка Rusted" else "YaMusic Rusted"
        return buildFolderItem(
            mediaId = ROOT_ID,
            title = title,
            mediaType = MediaMetadata.MEDIA_TYPE_FOLDER_MIXED,
        )
    }

    suspend fun getChildren(parentId: String): List<MediaItem> {
        val node = AutoNodeId.parse(parentId) ?: return emptyList()
        return when (node) {
            AutoNodeId.Root -> listOf(
                buildFolderItem(
                    mediaId = TAB_WAVE,
                    title = if (isRu) "Волна" else "Wave",
                    mediaType = MediaMetadata.MEDIA_TYPE_FOLDER_MIXED,
                ),
                buildFolderItem(
                    mediaId = TAB_COLLECTION,
                    title = if (isRu) "Коллекция" else "Collection",
                    mediaType = MediaMetadata.MEDIA_TYPE_FOLDER_MIXED,
                ),
                buildFolderItem(
                    mediaId = TAB_OFFLINE,
                    title = if (isRu) "Офлайн" else "Offline",
                    mediaType = MediaMetadata.MEDIA_TYPE_FOLDER_MIXED,
                ),
            )

            AutoNodeId.TabWave -> buildWaveChildren()
            AutoNodeId.TabCollection -> buildCollectionChildren()
            AutoNodeId.TabOffline -> buildOfflineChildren()

            AutoNodeId.NodeLikes -> dataSource.getLikesTracks().map {
                buildTrackItem(it, contextId = NODE_LIKES)
            }

            AutoNodeId.NodeHistory -> dataSource.getHistoryTracks().map {
                buildTrackItem(it, contextId = NODE_HISTORY)
            }

            AutoNodeId.NodeVkAudios -> dataSource.getVkAudiosTracks().map {
                buildTrackItem(it, contextId = NODE_VK_AUDIOS)
            }

            AutoNodeId.NodePlaylistsYm -> dataSource.getYandexPlaylists().map { playlist ->
                buildFolderItem(
                    mediaId = playlist.mediaId,
                    title = playlist.title,
                    subtitle = playlist.subtitle,
                    coverUrl = playlist.coverUrl,
                    mediaType = MediaMetadata.MEDIA_TYPE_PLAYLIST,
                )
            }

            AutoNodeId.NodePlaylistsVk -> dataSource.getVkPlaylists().map { playlist ->
                buildFolderItem(
                    mediaId = playlist.mediaId,
                    title = playlist.title,
                    subtitle = playlist.subtitle,
                    coverUrl = playlist.coverUrl,
                    mediaType = MediaMetadata.MEDIA_TYPE_PLAYLIST,
                )
            }

            is AutoNodeId.YandexPlaylist -> {
                val content = dataSource.getYandexPlaylist(node.uid, node.kind) ?: return emptyList()
                val ctx = AutoNodeId.encode(node)
                content.tracks.map { buildTrackItem(it, contextId = ctx) }
            }

            is AutoNodeId.VkPlaylist -> {
                val content = dataSource.getVkPlaylist(
                    ownerId = node.ownerId,
                    playlistId = node.playlistId,
                    accessKey = node.accessKey,
                ) ?: return emptyList()
                val ctx = AutoNodeId.encode(node)
                content.tracks.map { buildTrackItem(it, contextId = ctx) }
            }

            AutoNodeId.OfflineAll -> dataSource.getOfflineTracks().map {
                buildTrackItem(it, contextId = OFFLINE_ALL)
            }

            is AutoNodeId.OfflineCollection -> {
                val collection = dataSource.getOfflineCollections().firstOrNull { it.key == node.key }
                    ?: return emptyList()
                val byId = dataSource.getOfflineTracks().associateBy { it.id }
                val ctx = AutoNodeId.encode(node)
                collection.trackIds.mapNotNull { id ->
                    byId[id]?.let { buildTrackItem(it, contextId = ctx) }
                }
            }

            AutoNodeId.PlayWave,
            AutoNodeId.PlayVkMix,
            AutoNodeId.PlayMixedWave,
            is AutoNodeId.PlaySeed,
            is AutoNodeId.PlayTrack,
            -> emptyList()
        }
    }

    suspend fun getItem(mediaId: String): MediaItem? {
        val node = AutoNodeId.parse(mediaId) ?: return null
        return when (node) {
            AutoNodeId.Root -> rootItem()
            AutoNodeId.TabWave -> buildFolderItem(
                mediaId = TAB_WAVE,
                title = if (isRu) "Волна" else "Wave",
                mediaType = MediaMetadata.MEDIA_TYPE_FOLDER_MIXED,
            )
            AutoNodeId.TabCollection -> buildFolderItem(
                mediaId = TAB_COLLECTION,
                title = if (isRu) "Коллекция" else "Collection",
                mediaType = MediaMetadata.MEDIA_TYPE_FOLDER_MIXED,
            )
            AutoNodeId.TabOffline -> buildFolderItem(
                mediaId = TAB_OFFLINE,
                title = if (isRu) "Офлайн" else "Offline",
                mediaType = MediaMetadata.MEDIA_TYPE_FOLDER_MIXED,
            )
            AutoNodeId.NodeLikes -> buildFolderItem(
                mediaId = NODE_LIKES,
                title = if (isRu) "Мне нравится" else "Liked",
                mediaType = MediaMetadata.MEDIA_TYPE_PLAYLIST,
            )
            AutoNodeId.NodeHistory -> buildFolderItem(
                mediaId = NODE_HISTORY,
                title = if (isRu) "История" else "History",
                mediaType = MediaMetadata.MEDIA_TYPE_PLAYLIST,
            )
            AutoNodeId.NodeVkAudios -> buildFolderItem(
                mediaId = NODE_VK_AUDIOS,
                title = if (isRu) "Мои аудио VK" else "My VK Audio",
                mediaType = MediaMetadata.MEDIA_TYPE_PLAYLIST,
            )
            AutoNodeId.NodePlaylistsYm -> buildFolderItem(
                mediaId = NODE_PLAYLISTS_YM,
                title = if (isRu) "Плейлисты Яндекс" else "Yandex Playlists",
                mediaType = MediaMetadata.MEDIA_TYPE_FOLDER_PLAYLISTS,
            )
            AutoNodeId.NodePlaylistsVk -> buildFolderItem(
                mediaId = NODE_PLAYLISTS_VK,
                title = if (isRu) "Плейлисты VK" else "VK Playlists",
                mediaType = MediaMetadata.MEDIA_TYPE_FOLDER_PLAYLISTS,
            )
            AutoNodeId.PlayWave -> buildPlayableRadioItem(
                mediaId = PLAY_WAVE,
                title = if (isRu) "Моя волна" else "My Wave",
                subtitle = if (isRu) "Яндекс Музыка" else "Yandex Music",
            )
            AutoNodeId.PlayVkMix -> buildPlayableRadioItem(
                mediaId = PLAY_VK_MIX,
                title = if (isRu) "VK Микс" else "VK Mix",
                subtitle = if (isRu) "VK Музыка" else "VK Music",
            )
            AutoNodeId.PlayMixedWave -> buildPlayableRadioItem(
                mediaId = PLAY_MIXED_WAVE,
                title = if (isRu) "Микс волн" else "Wave Mix",
                subtitle = if (isRu) "Яндекс и VK" else "Yandex and VK",
            )
            is AutoNodeId.PlaySeed -> {
                val title = node.title.ifBlank { node.seeds.firstOrNull().orEmpty() }
                if (title.isBlank()) return null
                buildPlayableRadioItem(
                    mediaId = AutoNodeId.encode(node),
                    title = title,
                    subtitle = node.header,
                )
            }
            AutoNodeId.OfflineAll -> {
                val count = dataSource.getOfflineTracks().size
                buildFolderItem(
                    mediaId = OFFLINE_ALL,
                    title = if (isRu) "Все скачанные треки" else "All downloaded tracks",
                    subtitle = if (count > 0) formatTrackCount(count) else "",
                    mediaType = MediaMetadata.MEDIA_TYPE_PLAYLIST,
                )
            }
            is AutoNodeId.OfflineCollection -> {
                val col = dataSource.getOfflineCollections().firstOrNull { it.key == node.key }
                    ?: return null
                val subtitle = col.subtitle.ifBlank {
                    if (col.trackIds.isNotEmpty()) formatTrackCount(col.trackIds.size) else ""
                }
                buildFolderItem(
                    mediaId = AutoNodeId.encode(node),
                    title = col.title,
                    subtitle = subtitle,
                    coverUrl = col.coverUrl,
                    mediaType = MediaMetadata.MEDIA_TYPE_PLAYLIST,
                )
            }
            is AutoNodeId.YandexPlaylist -> {
                val content = dataSource.getYandexPlaylist(node.uid, node.kind) ?: return null
                buildFolderItem(
                    mediaId = AutoNodeId.encode(node),
                    title = content.title,
                    subtitle = content.subtitle,
                    coverUrl = content.coverUrl,
                    mediaType = MediaMetadata.MEDIA_TYPE_PLAYLIST,
                )
            }
            is AutoNodeId.VkPlaylist -> {
                val content = dataSource.getVkPlaylist(
                    ownerId = node.ownerId,
                    playlistId = node.playlistId,
                    accessKey = node.accessKey,
                ) ?: return null
                buildFolderItem(
                    mediaId = AutoNodeId.encode(node),
                    title = content.title,
                    subtitle = content.subtitle,
                    coverUrl = content.coverUrl,
                    mediaType = MediaMetadata.MEDIA_TYPE_PLAYLIST,
                )
            }
            is AutoNodeId.PlayTrack -> findTrackItem(node.trackId, node.contextId)
        }
    }

    suspend fun search(query: String): List<MediaItem> {
        val trimmed = query.trim()
        if (trimmed.isEmpty()) return emptyList()
        val result = dataSource.search(trimmed)
        val seen = HashSet<String>()
        val items = ArrayList<MediaItem>(result.yandexTracks.size + result.vkTracks.size)
        for (track in result.yandexTracks) {
            if (seen.add(track.id)) {
                items.add(buildTrackItem(track, contextId = null))
            }
        }
        for (track in result.vkTracks) {
            if (seen.add(track.id)) {
                items.add(buildTrackItem(track, contextId = null))
            }
        }
        return items
    }

    suspend fun playMediaId(mediaId: String): Boolean {
        val node = AutoNodeId.parse(mediaId) ?: return false
        return when (node) {
            AutoNodeId.PlayWave -> {
                playerActions.startWave()
                true
            }

            AutoNodeId.PlayVkMix -> {
                playerActions.startVkMix()
                true
            }

            AutoNodeId.PlayMixedWave -> {
                playerActions.startMixedWave()
                true
            }

            is AutoNodeId.PlaySeed -> {
                val station = resolveStation(node.seeds)
                if (station.isNullOrBlank()) {
                    playerActions.startWave()
                } else {
                    playerActions.startSeed(
                        station = station,
                        header = node.header,
                        title = node.title,
                    )
                }
                true
            }

            AutoNodeId.OfflineAll -> {
                val tracks = dataSource.getOfflineTracks()
                if (tracks.isEmpty()) return false
                playerActions.playOfflineCollection(
                    key = "all",
                    title = if (isRu) "Все скачанные треки" else "All downloaded tracks",
                    trackIds = tracks.map { it.id },
                    startIndex = 0,
                )
                true
            }

            is AutoNodeId.OfflineCollection -> {
                val collection = dataSource.getOfflineCollections().firstOrNull { it.key == node.key }
                    ?: return false
                if (collection.trackIds.isEmpty()) return false
                playerActions.playOfflineCollection(
                    key = collection.key,
                    title = collection.title,
                    trackIds = collection.trackIds,
                    startIndex = 0,
                )
                true
            }

            AutoNodeId.NodeLikes -> {
                val tracks = dataSource.getLikesTracks()
                if (tracks.isEmpty()) return false
                playerActions.playList(
                    kind = "likes",
                    id = "likes",
                    title = if (isRu) "Мне нравится" else "Liked",
                    trackIds = tracks.map { it.id },
                    startIndex = 0,
                )
                true
            }

            AutoNodeId.NodeVkAudios -> {
                val tracks = dataSource.getVkAudiosTracks()
                if (tracks.isEmpty()) return false
                playerActions.playList(
                    kind = "tracks",
                    id = "vk_audios",
                    title = if (isRu) "Мои аудио VK" else "My VK Audio",
                    trackIds = tracks.map { it.id },
                    startIndex = 0,
                )
                true
            }

            AutoNodeId.NodeHistory -> {
                val tracks = dataSource.getHistoryTracks()
                if (tracks.isEmpty()) return false
                playerActions.playList(
                    kind = "tracks",
                    id = "history",
                    title = if (isRu) "История" else "History",
                    trackIds = tracks.map { it.id },
                    startIndex = 0,
                )
                true
            }

            is AutoNodeId.YandexPlaylist -> {
                val content = dataSource.getYandexPlaylist(node.uid, node.kind) ?: return false
                if (content.tracks.isEmpty()) return false
                playerActions.playList(
                    kind = "playlist",
                    id = content.id,
                    title = content.title,
                    trackIds = content.tracks.map { it.id },
                    startIndex = 0,
                )
                true
            }

            is AutoNodeId.VkPlaylist -> {
                val content = dataSource.getVkPlaylist(
                    ownerId = node.ownerId,
                    playlistId = node.playlistId,
                    accessKey = node.accessKey,
                ) ?: return false
                if (content.tracks.isEmpty()) return false
                playerActions.playList(
                    kind = "playlist",
                    id = content.id,
                    title = content.title,
                    trackIds = content.tracks.map { it.id },
                    startIndex = 0,
                )
                true
            }

            is AutoNodeId.PlayTrack -> playTrackNode(node.trackId, node.contextId)

            AutoNodeId.Root,
            AutoNodeId.TabWave,
            AutoNodeId.TabCollection,
            AutoNodeId.TabOffline,
            AutoNodeId.NodePlaylistsYm,
            AutoNodeId.NodePlaylistsVk,
            -> false
        }
    }

    private suspend fun buildWaveChildren(): List<MediaItem> {
        val items = ArrayList<MediaItem>()
        items.add(
            buildPlayableRadioItem(
                mediaId = PLAY_WAVE,
                title = if (isRu) "Моя волна" else "My Wave",
                subtitle = if (isRu) "Яндекс Музыка" else "Yandex Music",
            ),
        )
        items.add(
            buildPlayableRadioItem(
                mediaId = PLAY_VK_MIX,
                title = if (isRu) "VK Микс" else "VK Mix",
                subtitle = if (isRu) "VK Музыка" else "VK Music",
            ),
        )
        items.add(
            buildPlayableRadioItem(
                mediaId = PLAY_MIXED_WAVE,
                title = if (isRu) "Микс волн" else "Wave Mix",
                subtitle = if (isRu) "Яндекс и VK" else "Yandex and VK",
            ),
        )
        val wheelItems = dataSource.getWaveWheel()
        for (item in wheelItems) {
            if (item.name.isBlank()) continue
            val seedNode = AutoNodeId.PlaySeed(
                seeds = item.seeds,
                header = item.description,
                title = item.name,
            )
            items.add(
                buildPlayableRadioItem(
                    mediaId = AutoNodeId.encode(seedNode),
                    title = item.name,
                    subtitle = item.description,
                    coverUrl = item.coverUrl,
                ),
            )
        }
        return items
    }

    private suspend fun buildCollectionChildren(): List<MediaItem> {
        val summary = dataSource.getCollectionSummary()
        val items = ArrayList<MediaItem>(5)
        items.add(
            buildFolderItem(
                mediaId = NODE_LIKES,
                title = if (isRu) "Мне нравится" else "Liked",
                subtitle = if (summary.likesCount > 0) formatTrackCount(summary.likesCount) else "",
                coverUrl = summary.likesCover,
                mediaType = MediaMetadata.MEDIA_TYPE_PLAYLIST,
            ),
        )
        if (summary.hasVkAudios) {
            items.add(
                buildFolderItem(
                    mediaId = NODE_VK_AUDIOS,
                    title = if (isRu) "Мои аудио VK" else "My VK Audio",
                    subtitle = if (summary.vkAudiosCount > 0) formatTrackCount(summary.vkAudiosCount) else "",
                    mediaType = MediaMetadata.MEDIA_TYPE_PLAYLIST,
                ),
            )
        }
        items.add(
            buildFolderItem(
                mediaId = NODE_HISTORY,
                title = if (isRu) "История" else "History",
                mediaType = MediaMetadata.MEDIA_TYPE_PLAYLIST,
            ),
        )
        items.add(
            buildFolderItem(
                mediaId = NODE_PLAYLISTS_YM,
                title = if (isRu) "Плейлисты Яндекс" else "Yandex Playlists",
                subtitle = if (summary.yandexPlaylistsCount > 0) summary.yandexPlaylistsCount.toString() else "",
                mediaType = MediaMetadata.MEDIA_TYPE_FOLDER_PLAYLISTS,
            ),
        )
        items.add(
            buildFolderItem(
                mediaId = NODE_PLAYLISTS_VK,
                title = if (isRu) "Плейлисты VK" else "VK Playlists",
                subtitle = if (summary.vkPlaylistsCount > 0) summary.vkPlaylistsCount.toString() else "",
                mediaType = MediaMetadata.MEDIA_TYPE_FOLDER_PLAYLISTS,
            ),
        )
        return items
    }

    private suspend fun buildOfflineChildren(): List<MediaItem> {
        val tracks = dataSource.getOfflineTracks()
        val collections = dataSource.getOfflineCollections()
        val items = ArrayList<MediaItem>(collections.size + 1)
        items.add(
            buildFolderItem(
                mediaId = OFFLINE_ALL,
                title = if (isRu) "Все скачанные треки" else "All downloaded tracks",
                subtitle = if (tracks.isNotEmpty()) formatTrackCount(tracks.size) else "",
                mediaType = MediaMetadata.MEDIA_TYPE_PLAYLIST,
            ),
        )
        for (collection in collections) {
            val subtitle = collection.subtitle.ifBlank {
                if (collection.trackIds.isNotEmpty()) formatTrackCount(collection.trackIds.size) else ""
            }
            items.add(
                buildFolderItem(
                    mediaId = AutoNodeId.encode(AutoNodeId.OfflineCollection(collection.key)),
                    title = collection.title,
                    subtitle = subtitle,
                    coverUrl = collection.coverUrl,
                    mediaType = MediaMetadata.MEDIA_TYPE_PLAYLIST,
                ),
            )
        }
        return items
    }

    private suspend fun playTrackNode(trackId: String, contextId: String?): Boolean {
        val ctxNode = contextId?.let(AutoNodeId::parse)
        when (ctxNode) {
            AutoNodeId.OfflineAll -> {
                val tracks = dataSource.getOfflineTracks()
                if (tracks.isEmpty()) return false
                val startIndex = tracks.indexOfFirst { it.id == trackId }.coerceAtLeast(0)
                playerActions.playOfflineCollection(
                    key = "all",
                    title = if (isRu) "Все скачанные треки" else "All downloaded tracks",
                    trackIds = tracks.map { it.id },
                    startIndex = startIndex,
                )
                return true
            }

            is AutoNodeId.OfflineCollection -> {
                val collection = dataSource.getOfflineCollections().firstOrNull { it.key == ctxNode.key }
                if (collection != null && collection.trackIds.isNotEmpty()) {
                    val startIndex = collection.trackIds.indexOf(trackId).coerceAtLeast(0)
                    playerActions.playOfflineCollection(
                        key = collection.key,
                        title = collection.title,
                        trackIds = collection.trackIds,
                        startIndex = startIndex,
                    )
                    return true
                }
            }

            AutoNodeId.NodeLikes -> {
                val tracks = dataSource.getLikesTracks()
                if (tracks.isNotEmpty()) {
                    val startIndex = tracks.indexOfFirst { it.id == trackId }.coerceAtLeast(0)
                    playerActions.playList(
                        kind = "likes",
                        id = "likes",
                        title = if (isRu) "Мне нравится" else "Liked",
                        trackIds = tracks.map { it.id },
                        startIndex = startIndex,
                    )
                    return true
                }
            }

            AutoNodeId.NodeVkAudios -> {
                val tracks = dataSource.getVkAudiosTracks()
                if (tracks.isNotEmpty()) {
                    val startIndex = tracks.indexOfFirst { it.id == trackId }.coerceAtLeast(0)
                    playerActions.playList(
                        kind = "tracks",
                        id = "vk_audios",
                        title = if (isRu) "Мои аудио VK" else "My VK Audio",
                        trackIds = tracks.map { it.id },
                        startIndex = startIndex,
                    )
                    return true
                }
            }

            AutoNodeId.NodeHistory -> {
                val tracks = dataSource.getHistoryTracks()
                if (tracks.isNotEmpty()) {
                    val startIndex = tracks.indexOfFirst { it.id == trackId }.coerceAtLeast(0)
                    playerActions.playList(
                        kind = "tracks",
                        id = "history",
                        title = if (isRu) "История" else "History",
                        trackIds = tracks.map { it.id },
                        startIndex = startIndex,
                    )
                    return true
                }
            }

            is AutoNodeId.YandexPlaylist -> {
                val content = dataSource.getYandexPlaylist(ctxNode.uid, ctxNode.kind)
                if (content != null && content.tracks.isNotEmpty()) {
                    val startIndex = content.tracks.indexOfFirst { it.id == trackId }.coerceAtLeast(0)
                    playerActions.playList(
                        kind = "playlist",
                        id = content.id,
                        title = content.title,
                        trackIds = content.tracks.map { it.id },
                        startIndex = startIndex,
                    )
                    return true
                }
            }

            is AutoNodeId.VkPlaylist -> {
                val content = dataSource.getVkPlaylist(
                    ownerId = ctxNode.ownerId,
                    playlistId = ctxNode.playlistId,
                    accessKey = ctxNode.accessKey,
                )
                if (content != null && content.tracks.isNotEmpty()) {
                    val startIndex = content.tracks.indexOfFirst { it.id == trackId }.coerceAtLeast(0)
                    playerActions.playList(
                        kind = "playlist",
                        id = content.id,
                        title = content.title,
                        trackIds = content.tracks.map { it.id },
                        startIndex = startIndex,
                    )
                    return true
                }
            }

            else -> Unit
        }
        playerActions.playTrackFromSearch(trackId)
        return true
    }

    private suspend fun findTrackItem(trackId: String, contextId: String?): MediaItem? {
        val ctxNode = contextId?.let(AutoNodeId::parse)
        val track = when (ctxNode) {
            AutoNodeId.OfflineAll, is AutoNodeId.OfflineCollection ->
                dataSource.getOfflineTracks().firstOrNull { it.id == trackId }
            AutoNodeId.NodeLikes ->
                dataSource.getLikesTracks().firstOrNull { it.id == trackId }
            AutoNodeId.NodeVkAudios ->
                dataSource.getVkAudiosTracks().firstOrNull { it.id == trackId }
            AutoNodeId.NodeHistory ->
                dataSource.getHistoryTracks().firstOrNull { it.id == trackId }
            is AutoNodeId.YandexPlaylist ->
                dataSource.getYandexPlaylist(ctxNode.uid, ctxNode.kind)?.tracks?.firstOrNull { it.id == trackId }
            is AutoNodeId.VkPlaylist ->
                dataSource.getVkPlaylist(ctxNode.ownerId, ctxNode.playlistId, ctxNode.accessKey)
                    ?.tracks?.firstOrNull { it.id == trackId }
            null -> dataSource.getOfflineTracks().firstOrNull { it.id == trackId }
            else -> null
        } ?: return null
        return buildTrackItem(track, contextId = contextId)
    }

    private fun buildFolderItem(
        mediaId: String,
        title: String,
        subtitle: String = "",
        coverUrl: String? = null,
        mediaType: Int,
    ): MediaItem {
        val meta = MediaMetadata.Builder()
            .setTitle(title)
            .setSubtitle(subtitle.ifBlank { null })
            .setIsBrowsable(true)
            .setIsPlayable(false)
            .setMediaType(mediaType)
        parseArtworkUri(coverUrl)?.let { meta.setArtworkUri(it) }
        return MediaItem.Builder()
            .setMediaId(mediaId)
            .setMediaMetadata(meta.build())
            .build()
    }

    private fun buildPlayableRadioItem(
        mediaId: String,
        title: String,
        subtitle: String = "",
        coverUrl: String? = null,
    ): MediaItem {
        val meta = MediaMetadata.Builder()
            .setTitle(title)
            .setSubtitle(subtitle.ifBlank { null })
            .setIsBrowsable(false)
            .setIsPlayable(true)
            .setMediaType(MediaMetadata.MEDIA_TYPE_RADIO_STATION)
        parseArtworkUri(coverUrl)?.let { meta.setArtworkUri(it) }
        return MediaItem.Builder()
            .setMediaId(mediaId)
            .setMediaMetadata(meta.build())
            .build()
    }

    private fun buildTrackItem(track: AutoTrack, contextId: String?): MediaItem {
        val mediaId = AutoNodeId.encode(AutoNodeId.PlayTrack(track.id, contextId))
        val displayTitle = if (track.version.isNotBlank()) {
            "${track.title} (${track.version})"
        } else {
            track.title
        }
        val meta = MediaMetadata.Builder()
            .setTitle(displayTitle)
            .setArtist(track.artists.ifBlank { null })
            .setAlbumTitle(track.albumTitle.ifBlank { null })
            .setSubtitle(track.artists.ifBlank { null })
            .setIsBrowsable(false)
            .setIsPlayable(true)
            .setMediaType(MediaMetadata.MEDIA_TYPE_MUSIC)
        parseArtworkUri(track.coverUrl)?.let { meta.setArtworkUri(it) }
        return MediaItem.Builder()
            .setMediaId(mediaId)
            .setMediaMetadata(meta.build())
            .build()
    }

    private fun parseArtworkUri(raw: String?): Uri? {
        val trimmed = raw?.trim().orEmpty()
        if (trimmed.isEmpty()) return null
        return uriParser(trimmed)
    }

    private fun formatTrackCount(count: Int): String {
        if (!isRu) {
            return if (count == 1) "1 track" else "$count tracks"
        }
        val mod100 = count % 100
        val mod10 = count % 10
        val word = when {
            mod100 in 11..14 -> "треков"
            mod10 == 1 -> "трек"
            mod10 in 2..4 -> "трека"
            else -> "треков"
        }
        return "$count $word"
    }

    companion object {
        const val ROOT_ID = "root"
        const val TAB_WAVE = "tab:wave"
        const val TAB_COLLECTION = "tab:collection"
        const val TAB_OFFLINE = "tab:offline"
        const val NODE_LIKES = "col:likes"
        const val NODE_HISTORY = "col:history"
        const val NODE_VK_AUDIOS = "col:vk_audios"
        const val NODE_PLAYLISTS_YM = "col:playlists:ym"
        const val NODE_PLAYLISTS_VK = "col:playlists:vk"
        const val PLAY_WAVE = "play:wave"
        const val PLAY_VK_MIX = "play:vk_mix"
        const val PLAY_MIXED_WAVE = "play:mixed_wave"
        const val PLAY_SEED_PREFIX = "play:seed:"
        const val OFFLINE_ALL = "offline:all"
        const val OFFLINE_COL_PREFIX = "offline:col:"
        const val LIST_PLAY_PREFIX = "play:track:"

        private const val YANDEX_WAVE_STATION = "user:onyourwave"

        private fun resolveStation(seeds: List<String>): String? {
            val cleaned = seeds.filter { it.isNotBlank() }
            if (cleaned.isEmpty()) return null
            val candidate = cleaned.firstOrNull { it != YANDEX_WAVE_STATION } ?: cleaned.first()
            return if (candidate.startsWith("artist-tracks:")) {
                "artist:${candidate.removePrefix("artist-tracks:")}"
            } else {
                candidate
            }
        }
    }
}

private fun defaultUriParser(value: String): Uri? = runCatching { Uri.parse(value) }.getOrNull()

private fun localPathToUriString(path: String?): String? {
    val trimmed = path?.trim().orEmpty()
    if (trimmed.isEmpty()) return null
    if (trimmed.startsWith("file://") ||
        trimmed.startsWith("http://") ||
        trimmed.startsWith("https://") ||
        trimmed.startsWith("content://")
    ) {
        return trimmed
    }
    return runCatching { File(trimmed).toURI().toString() }.getOrNull()
}
