package io.github.adequateee.yamusicrusted.core

import android.os.SystemClock
import android.util.Log
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.yamusic.ArtistPageDto
import uniffi.yamusic.CollectionDto
import uniffi.yamusic.HistoryDayDto
import uniffi.yamusic.HomeFeedDto
import uniffi.yamusic.PlayerTrackExtrasDto
import uniffi.yamusic.SearchExploreDto
import uniffi.yamusic.SearchResultDto
import uniffi.yamusic.TrackListPageDto
import uniffi.yamusic.WaveSettingGroupDto
import uniffi.yamusic.WheelItemDto
import uniffi.yamusic.addTrackToYandexPlaylist
import uniffi.yamusic.fetchActiveWaveSeeds
import uniffi.yamusic.fetchAlbumPage
import uniffi.yamusic.fetchArtistPage
import uniffi.yamusic.fetchCollection
import uniffi.yamusic.fetchHistoryPage
import uniffi.yamusic.fetchHomeFeed
import uniffi.yamusic.fetchLikesPage
import uniffi.yamusic.fetchPlayerTrackExtras
import uniffi.yamusic.fetchPlaylistPage
import uniffi.yamusic.fetchSearchExplore
import uniffi.yamusic.fetchVkAudiosPage
import uniffi.yamusic.fetchVkPlaylistPage
import uniffi.yamusic.fetchWaveSettings
import uniffi.yamusic.fetchWaveWheel
import uniffi.yamusic.findArtistInOtherService as bridgeFindArtistInOtherService
import uniffi.yamusic.playerDislikeTrackId
import uniffi.yamusic.playerEnqueueTrack
import uniffi.yamusic.playerIsLiked
import uniffi.yamusic.playerLikeTrackId
import uniffi.yamusic.playerPlayList
import uniffi.yamusic.playerShareUrl
import uniffi.yamusic.playerStartSeed
import uniffi.yamusic.playerTuneWave
import uniffi.yamusic.searchCatalog
import uniffi.yamusic.toggleVkArtistFollow as bridgeToggleVkArtistFollow

object CatalogRepository {
    private const val TAG = "CatalogRepository"
    private const val MAX_CACHE_ENTRIES = 64
    private const val FEED_TTL_MS = 5L * 60L * 1000L
    private const val WAVE_TTL_MS = 2L * 60L * 1000L

    private const val KEY_HOME = "home"
    private const val KEY_SEARCH_EXPLORE = "search_explore"
    private const val KEY_COLLECTION = "collection"
    private const val KEY_WAVE_SETTINGS = "wave_settings"
    private const val KEY_LIKES_PAGE = "page:likes"
    private const val KEY_VK_AUDIOS_PAGE = "page:vk_audios"
    private const val KEY_HISTORY_PAGE = "page:history"

    private data class CacheEntry(
        val value: Any,
        val expiresAtMs: Long,
    )

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val cacheLock = Any()
    private val cache = object : LinkedHashMap<String, CacheEntry>(32, 0.75f, true) {
        override fun removeEldestEntry(eldest: MutableMap.MutableEntry<String, CacheEntry>?): Boolean {
            return size > MAX_CACHE_ENTRIES
        }
    }

    suspend fun getWaveWheel(
        seeds: List<String> = emptyList(),
        forceRefresh: Boolean = false,
    ): List<WheelItemDto> {
        val key = "wave_wheel:${seeds.joinToString(",")}"
        return cached(key, WAVE_TTL_MS, forceRefresh) {
            fetchWaveWheel(seeds)
        }
    }

    suspend fun getWaveSettings(
        forceRefresh: Boolean = false,
    ): List<WaveSettingGroupDto> {
        return cached(KEY_WAVE_SETTINGS, WAVE_TTL_MS, forceRefresh) {
            fetchWaveSettings()
        }
    }

    suspend fun getActiveWaveSeeds(): List<String> = withContext(Dispatchers.IO) {
        fetchActiveWaveSeeds()
    }

    suspend fun getHomeFeed(forceRefresh: Boolean = false): HomeFeedDto {
        return cached(KEY_HOME, FEED_TTL_MS, forceRefresh) {
            fetchHomeFeed()
        }
    }

    suspend fun getSearchExplore(forceRefresh: Boolean = false): SearchExploreDto {
        return cached(KEY_SEARCH_EXPLORE, FEED_TTL_MS, forceRefresh) {
            fetchSearchExplore()
        }
    }

    suspend fun search(query: String): SearchResultDto = withContext(Dispatchers.IO) {
        searchCatalog(query)
    }

    suspend fun getCollection(forceRefresh: Boolean = false): CollectionDto {
        return cached(KEY_COLLECTION, FEED_TTL_MS, forceRefresh) {
            fetchCollection()
        }
    }

    suspend fun getLikesPage(forceRefresh: Boolean = false): TrackListPageDto {
        return cached(KEY_LIKES_PAGE, FEED_TTL_MS, forceRefresh) {
            fetchLikesPage()
        }
    }

    suspend fun getVkAudiosPage(forceRefresh: Boolean = false): TrackListPageDto {
        return cached(KEY_VK_AUDIOS_PAGE, FEED_TTL_MS, forceRefresh) {
            fetchVkAudiosPage()
        }
    }

    suspend fun getAlbumPage(albumId: String, forceRefresh: Boolean = false): TrackListPageDto {
        return cached("page:album:$albumId", FEED_TTL_MS, forceRefresh) {
            fetchAlbumPage(albumId)
        }
    }

    suspend fun getPlaylistPage(
        uid: String,
        kind: String,
        forceRefresh: Boolean = false,
    ): TrackListPageDto {
        return cached("page:playlist:$uid:$kind", FEED_TTL_MS, forceRefresh) {
            fetchPlaylistPage(uid, kind)
        }
    }

    suspend fun getVkPlaylistPage(
        ownerId: String,
        playlistId: String,
        accessKey: String,
        forceRefresh: Boolean = false,
    ): TrackListPageDto {
        return cached("page:vk_playlist:$ownerId:$playlistId:$accessKey", FEED_TTL_MS, forceRefresh) {
            fetchVkPlaylistPage(ownerId, playlistId, accessKey)
        }
    }

    suspend fun getArtistPage(artistId: String, forceRefresh: Boolean = false): ArtistPageDto {
        return cached("page:artist:$artistId", FEED_TTL_MS, forceRefresh) {
            fetchArtistPage(artistId)
        }
    }

    suspend fun getHistoryPage(forceRefresh: Boolean = false): List<HistoryDayDto> {
        return cached(KEY_HISTORY_PAGE, WAVE_TTL_MS, forceRefresh) {
            fetchHistoryPage()
        }
    }

    suspend fun getPlayerTrackExtras(
        trackId: String,
        artistId: String? = null,
        forceRefresh: Boolean = false,
    ): PlayerTrackExtrasDto {
        return cached("player_extras:$trackId", FEED_TTL_MS, forceRefresh) {
            fetchPlayerTrackExtras(trackId, artistId)
        }
    }

    suspend fun addTrackToPlaylist(
        uid: String,
        kind: String,
        trackId: String,
    ) = withContext(Dispatchers.IO) {
        addTrackToYandexPlaylist(uid, kind, trackId)
        invalidate("page:playlist:$uid:$kind")
    }

    suspend fun toggleVkArtistFollow(
        artistId: String,
        follow: Boolean,
    ): Unit = withContext(Dispatchers.IO) {
        bridgeToggleVkArtistFollow(artistId, follow)
        invalidate("page:artist:$artistId")
    }

    suspend fun findArtistInOtherService(
        name: String,
        targetVk: Boolean,
    ): String? = withContext(Dispatchers.IO) {
        bridgeFindArtistInOtherService(name, targetVk)
    }

    fun clearCache() {
        synchronized(cacheLock) {
            cache.clear()
        }
    }

    fun playList(
        kind: String,
        id: String,
        title: String,
        trackIds: List<String>,
        startIndex: Int,
    ) {
        val safeIndex = startIndex.coerceAtLeast(0).toUInt()
        dispatch("playList") {
            playerPlayList(kind, id, title, trackIds, safeIndex)
        }
    }

    fun enqueueTrack(trackId: String, playNext: Boolean) {
        dispatch("enqueueTrack") {
            playerEnqueueTrack(trackId, playNext)
        }
    }

    fun startSeed(station: String, header: String, title: String) {
        dispatch("startSeed") {
            playerStartSeed(station, header, title)
        }
    }

    fun tuneWave(seeds: List<String>) {
        invalidatePrefix("wave_wheel:")
        dispatch("tuneWave") {
            playerTuneWave(seeds)
        }
    }

    fun toggleLikeTrack(trackId: String) {
        invalidate(KEY_LIKES_PAGE)
        invalidate(KEY_COLLECTION)
        dispatch("toggleLikeTrack") {
            playerLikeTrackId(trackId)
        }
    }

    fun toggleDislikeTrack(trackId: String) {
        dispatch("toggleDislikeTrack") {
            playerDislikeTrackId(trackId)
        }
    }

    fun isTrackLiked(trackId: String): Boolean {
        if (trackId.isBlank()) return false
        return try {
            playerIsLiked(trackId)
        } catch (t: Throwable) {
            Log.w(TAG, "isTrackLiked failed for '$trackId'", t)
            false
        }
    }

    fun shareUrl(targetType: String, id: String, extra: String = ""): String {
        if (id.isBlank()) return ""
        return try {
            playerShareUrl(targetType, id, extra)
        } catch (t: Throwable) {
            Log.w(TAG, "shareUrl failed for '$targetType:$id'", t)
            ""
        }
    }

    private suspend inline fun <reified T : Any> cached(
        key: String,
        ttlMs: Long,
        forceRefresh: Boolean,
        crossinline loader: () -> T,
    ): T {
        val now = SystemClock.elapsedRealtime()
        if (!forceRefresh) {
            synchronized(cacheLock) {
                val entry = cache[key]
                if (entry != null && entry.expiresAtMs > now && entry.value is T) {
                    return entry.value
                }
            }
        }
        val fresh = withContext(Dispatchers.IO) {
            loader()
        }
        val expiresAt = SystemClock.elapsedRealtime() + ttlMs
        synchronized(cacheLock) {
            cache[key] = CacheEntry(value = fresh, expiresAtMs = expiresAt)
        }
        return fresh
    }

    private fun invalidate(key: String) {
        synchronized(cacheLock) {
            cache.remove(key)
        }
    }

    private fun invalidatePrefix(prefix: String) {
        synchronized(cacheLock) {
            val iter = cache.keys.iterator()
            while (iter.hasNext()) {
                if (iter.next().startsWith(prefix)) {
                    iter.remove()
                }
            }
        }
    }

    private fun dispatch(action: String, block: () -> Unit) {
        scope.launch {
            try {
                block()
            } catch (t: Throwable) {
                Log.w(TAG, "Catalog command '$action' failed", t)
            }
        }
    }
}
