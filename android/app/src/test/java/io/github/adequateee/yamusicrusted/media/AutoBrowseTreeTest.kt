package io.github.adequateee.yamusicrusted.media

import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class AutoBrowseTreeTest {

    private class FakeAutoDataSource(
        var waveWheel: List<AutoWaveSeed> = emptyList(),
        var summary: AutoCollectionSummary = AutoCollectionSummary(),
        var likesTracks: List<AutoTrack> = emptyList(),
        var historyTracks: List<AutoTrack> = emptyList(),
        var vkAudiosTracks: List<AutoTrack> = emptyList(),
        var yandexPlaylists: List<AutoPlaylistCard> = emptyList(),
        var vkPlaylists: List<AutoPlaylistCard> = emptyList(),
        var yandexPlaylistMap: Map<String, AutoPlaylistContent> = emptyMap(),
        var vkPlaylistMap: Map<String, AutoPlaylistContent> = emptyMap(),
        var offlineTracks: List<AutoTrack> = emptyList(),
        var offlineCollections: List<AutoOfflineCollection> = emptyList(),
        var searchResults: Map<String, AutoSearchResults> = emptyMap(),
    ) : AutoDataSource {
        override suspend fun getWaveWheel(): List<AutoWaveSeed> = waveWheel
        override suspend fun getCollectionSummary(): AutoCollectionSummary = summary
        override suspend fun getLikesTracks(): List<AutoTrack> = likesTracks
        override suspend fun getHistoryTracks(): List<AutoTrack> = historyTracks
        override suspend fun getVkAudiosTracks(): List<AutoTrack> = vkAudiosTracks
        override suspend fun getYandexPlaylists(): List<AutoPlaylistCard> = yandexPlaylists
        override suspend fun getVkPlaylists(): List<AutoPlaylistCard> = vkPlaylists
        override suspend fun getYandexPlaylist(uid: String, kind: String): AutoPlaylistContent? =
            yandexPlaylistMap["$uid:$kind"]
        override suspend fun getVkPlaylist(
            ownerId: String,
            playlistId: String,
            accessKey: String,
        ): AutoPlaylistContent? = vkPlaylistMap["$ownerId:$playlistId:$accessKey"]
        override suspend fun getOfflineTracks(): List<AutoTrack> = offlineTracks
        override suspend fun getOfflineCollections(): List<AutoOfflineCollection> = offlineCollections
        override suspend fun search(query: String): AutoSearchResults =
            searchResults[query] ?: AutoSearchResults()
    }

    private sealed interface ActionCall {
        data object StartWave : ActionCall
        data object StartVkMix : ActionCall
        data object StartMixedWave : ActionCall
        data class StartSeed(val station: String, val header: String, val title: String) : ActionCall
        data class PlayList(
            val kind: String,
            val id: String,
            val title: String,
            val trackIds: List<String>,
            val startIndex: Int,
        ) : ActionCall
        data class PlayOfflineCollection(
            val key: String,
            val title: String,
            val trackIds: List<String>,
            val startIndex: Int,
        ) : ActionCall
        data class PlayTrackFromSearch(val trackId: String) : ActionCall
    }

    private class FakeAutoPlayerActions : AutoPlayerActions {
        val calls = mutableListOf<ActionCall>()

        override fun startWave() {
            calls.add(ActionCall.StartWave)
        }

        override fun startVkMix() {
            calls.add(ActionCall.StartVkMix)
        }

        override fun startMixedWave() {
            calls.add(ActionCall.StartMixedWave)
        }

        override fun startSeed(station: String, header: String, title: String) {
            calls.add(ActionCall.StartSeed(station, header, title))
        }

        override fun playList(
            kind: String,
            id: String,
            title: String,
            trackIds: List<String>,
            startIndex: Int,
        ) {
            calls.add(ActionCall.PlayList(kind, id, title, trackIds, startIndex))
        }

        override fun playOfflineCollection(
            key: String,
            title: String,
            trackIds: List<String>,
            startIndex: Int,
        ) {
            calls.add(ActionCall.PlayOfflineCollection(key, title, trackIds, startIndex))
        }

        override fun playTrackFromSearch(trackId: String) {
            calls.add(ActionCall.PlayTrackFromSearch(trackId))
        }
    }

    private fun createTree(
        dataSource: FakeAutoDataSource,
        actions: FakeAutoPlayerActions = FakeAutoPlayerActions(),
        isRu: Boolean = true,
    ): AutoBrowseTree = AutoBrowseTree(
        dataSource = dataSource,
        playerActions = actions,
        uriParser = { null },
        isRuProvider = { isRu },
    )

    @Test
    fun rootReturnsThreeBrowsableSections() = runBlocking {
        val tree = createTree(FakeAutoDataSource(), isRu = true)

        val root = tree.rootItem()
        assertEquals(AutoBrowseTree.ROOT_ID, root.mediaId)
        assertEquals(true, root.mediaMetadata.isBrowsable)
        assertEquals(false, root.mediaMetadata.isPlayable)

        val children = tree.getChildren(AutoBrowseTree.ROOT_ID)
        assertEquals(
            listOf(
                AutoBrowseTree.TAB_WAVE,
                AutoBrowseTree.TAB_COLLECTION,
                AutoBrowseTree.TAB_OFFLINE,
            ),
            children.map { it.mediaId },
        )
        assertEquals(listOf("Волна", "Коллекция", "Офлайн"), children.map { it.mediaMetadata.title?.toString() })
        children.forEach { item ->
            assertEquals(true, item.mediaMetadata.isBrowsable)
            assertEquals(false, item.mediaMetadata.isPlayable)
        }
    }

    @Test
    fun waveTabContainsMainWavesAndWheelSeeds() = runBlocking {
        val dataSource = FakeAutoDataSource(
            waveWheel = listOf(
                AutoWaveSeed(
                    name = "Бодрое",
                    description = "Настроение",
                    coverUrl = "https://example.com/1.jpg",
                    seeds = listOf("mood:energetic"),
                ),
                AutoWaveSeed(
                    name = "КИНО",
                    description = "Артист",
                    coverUrl = null,
                    seeds = listOf("artist-tracks:41114"),
                ),
            ),
        )
        val tree = createTree(dataSource)

        val children = tree.getChildren(AutoBrowseTree.TAB_WAVE)
        assertEquals(5, children.size)
        assertEquals(AutoBrowseTree.PLAY_WAVE, children[0].mediaId)
        assertEquals(AutoBrowseTree.PLAY_VK_MIX, children[1].mediaId)
        assertEquals(AutoBrowseTree.PLAY_MIXED_WAVE, children[2].mediaId)
        assertTrue(children[3].mediaId.startsWith(AutoBrowseTree.PLAY_SEED_PREFIX))
        assertEquals("Бодрое", children[3].mediaMetadata.title?.toString())
        assertEquals("Настроение", children[3].mediaMetadata.subtitle?.toString())
        assertTrue(children[4].mediaId.startsWith(AutoBrowseTree.PLAY_SEED_PREFIX))
        children.forEach { item ->
            assertEquals(false, item.mediaMetadata.isBrowsable)
            assertEquals(true, item.mediaMetadata.isPlayable)
        }
    }

    @Test
    fun collectionTabIncludesVkAudiosOnlyWhenAvailable() = runBlocking {
        val withoutVk = createTree(
            FakeAutoDataSource(
                summary = AutoCollectionSummary(likesCount = 12, hasVkAudios = false),
            ),
        )
        assertEquals(
            listOf(
                AutoBrowseTree.NODE_LIKES,
                AutoBrowseTree.NODE_HISTORY,
                AutoBrowseTree.NODE_PLAYLISTS_YM,
                AutoBrowseTree.NODE_PLAYLISTS_VK,
            ),
            withoutVk.getChildren(AutoBrowseTree.TAB_COLLECTION).map { it.mediaId },
        )

        val withVk = createTree(
            FakeAutoDataSource(
                summary = AutoCollectionSummary(
                    likesCount = 12,
                    hasVkAudios = true,
                    vkAudiosCount = 24,
                    yandexPlaylistsCount = 3,
                    vkPlaylistsCount = 2,
                ),
            ),
        )
        assertEquals(
            listOf(
                AutoBrowseTree.NODE_LIKES,
                AutoBrowseTree.NODE_VK_AUDIOS,
                AutoBrowseTree.NODE_HISTORY,
                AutoBrowseTree.NODE_PLAYLISTS_YM,
                AutoBrowseTree.NODE_PLAYLISTS_VK,
            ),
            withVk.getChildren(AutoBrowseTree.TAB_COLLECTION).map { it.mediaId },
        )
    }

    @Test
    fun offlineTabAndNestedCollectionsReturnSavedTracks() = runBlocking {
        val t1 = AutoTrack(id = "101", title = "Song A", artists = "Artist A", coverUrl = "file:///a.jpg")
        val t2 = AutoTrack(id = "vk:-1_2", title = "Song B", artists = "Artist B", isVk = true)
        val col = AutoOfflineCollection(
            key = "playlist:10:20",
            title = "Roadtrip",
            trackIds = listOf("vk:-1_2", "101"),
        )
        val tree = createTree(
            FakeAutoDataSource(
                offlineTracks = listOf(t1, t2),
                offlineCollections = listOf(col),
            ),
        )

        val tabChildren = tree.getChildren(AutoBrowseTree.TAB_OFFLINE)
        assertEquals(2, tabChildren.size)
        assertEquals(AutoBrowseTree.OFFLINE_ALL, tabChildren[0].mediaId)
        assertEquals("2 трека", tabChildren[0].mediaMetadata.subtitle?.toString())
        assertTrue(tabChildren[1].mediaId.startsWith(AutoBrowseTree.OFFLINE_COL_PREFIX))
        assertEquals("Roadtrip", tabChildren[1].mediaMetadata.title?.toString())

        val allTracks = tree.getChildren(AutoBrowseTree.OFFLINE_ALL)
        assertEquals(2, allTracks.size)
        assertEquals(true, allTracks[0].mediaMetadata.isPlayable)
        assertEquals(false, allTracks[0].mediaMetadata.isBrowsable)

        val colTracks = tree.getChildren(tabChildren[1].mediaId)
        assertEquals(2, colTracks.size)
        assertEquals("Song B", colTracks[0].mediaMetadata.title?.toString())
        assertEquals("Song A", colTracks[1].mediaMetadata.title?.toString())
    }

    @Test
    fun searchCombinesYandexAndVkTracksAndDeduplicates() = runBlocking {
        val dataSource = FakeAutoDataSource(
            searchResults = mapOf(
                "кино" to AutoSearchResults(
                    yandexTracks = listOf(
                        AutoTrack(id = "1001", title = "Группа крови", artists = "Кино"),
                        AutoTrack(id = "shared", title = "Пачка сигарет", artists = "Кино"),
                    ),
                    vkTracks = listOf(
                        AutoTrack(id = "shared", title = "Пачка сигарет", artists = "Кино", isVk = true),
                        AutoTrack(id = "vk:-99_77", title = "Звезда по имени Солнце", artists = "Кино", isVk = true),
                    ),
                ),
            ),
        )
        val tree = createTree(dataSource)

        assertTrue(tree.search("   ").isEmpty())

        val results = tree.search("  кино ")
        assertEquals(
            listOf("Группа крови", "Пачка сигарет", "Звезда по имени Солнце"),
            results.map { it.mediaMetadata.title?.toString() },
        )
        results.forEach { item ->
            assertEquals(true, item.mediaMetadata.isPlayable)
            assertEquals(false, item.mediaMetadata.isBrowsable)
            assertTrue(item.mediaId.startsWith(AutoBrowseTree.LIST_PLAY_PREFIX))
        }
    }

    @Test
    fun playMediaIdDispatchesExpectedPlayerActions() = runBlocking {
        val col = AutoOfflineCollection(
            key = "album:42",
            title = "Night Drive",
            trackIds = listOf("a1", "a2"),
        )
        val dataSource = FakeAutoDataSource(
            offlineTracks = listOf(
                AutoTrack(id = "a1", title = "Track 1", artists = "Artist"),
                AutoTrack(id = "a2", title = "Track 2", artists = "Artist"),
            ),
            offlineCollections = listOf(col),
            vkPlaylistMap = mapOf(
                "-12345:67:" to AutoPlaylistContent(
                    id = "vk:-12345:67",
                    title = "VK Chill",
                    tracks = listOf(AutoTrack(id = "vk:-12345_1", title = "VK Track", artists = "DJ", isVk = true)),
                ),
            ),
        )
        val actions = FakeAutoPlayerActions()
        val tree = createTree(dataSource, actions)

        assertTrue(tree.playMediaId(AutoBrowseTree.PLAY_WAVE))
        assertTrue(tree.playMediaId(AutoBrowseTree.PLAY_VK_MIX))
        assertTrue(tree.playMediaId(AutoBrowseTree.PLAY_MIXED_WAVE))

        val seedId = AutoNodeId.encode(
            AutoNodeId.PlaySeed(
                seeds = listOf("artist-tracks:41114"),
                header = "Артист",
                title = "КИНО",
            ),
        )
        assertTrue(tree.playMediaId(seedId))

        val offlineColId = AutoNodeId.encode(AutoNodeId.OfflineCollection("album:42"))
        assertTrue(tree.playMediaId(offlineColId))

        val trackInColId = AutoNodeId.encode(
            AutoNodeId.PlayTrack(trackId = "a2", contextId = offlineColId),
        )
        assertTrue(tree.playMediaId(trackInColId))

        val searchTrackId = AutoNodeId.encode(AutoNodeId.PlayTrack(trackId = "vk:-99_77"))
        assertTrue(tree.playMediaId(searchTrackId))

        val vkPlaylistId = AutoNodeId.encode(
            AutoNodeId.VkPlaylist(ownerId = "-12345", playlistId = "67", accessKey = ""),
        )
        assertTrue(tree.playMediaId(vkPlaylistId))

        assertFalse(tree.playMediaId(AutoBrowseTree.TAB_WAVE))
        assertFalse(tree.playMediaId("unknown:node"))

        assertEquals(
            listOf(
                ActionCall.StartWave,
                ActionCall.StartVkMix,
                ActionCall.StartMixedWave,
                ActionCall.StartSeed(station = "artist:41114", header = "Артист", title = "КИНО"),
                ActionCall.PlayOfflineCollection("album:42", "Night Drive", listOf("a1", "a2"), 0),
                ActionCall.PlayOfflineCollection("album:42", "Night Drive", listOf("a1", "a2"), 1),
                ActionCall.PlayTrackFromSearch("vk:-99_77"),
                ActionCall.PlayList("playlist", "vk:-12345:67", "VK Chill", listOf("vk:-12345_1"), 0),
            ),
            actions.calls,
        )
    }

    @Test
    fun nodeIdRoundTripsColonsPercentsAndEmptyAccessKey() {
        val vkEmpty = AutoNodeId.VkPlaylist(ownerId = "-100", playlistId = "55", accessKey = "")
        assertEquals(vkEmpty, AutoNodeId.parse(AutoNodeId.encode(vkEmpty)))

        val vkWithColon = AutoNodeId.VkPlaylist(ownerId = "u:1", playlistId = "p%3A2", accessKey = "a:b%25c")
        assertEquals(vkWithColon, AutoNodeId.parse(AutoNodeId.encode(vkWithColon)))

        val ym = AutoNodeId.YandexPlaylist(uid = "123:45", kind = "kind%2F9")
        assertEquals(ym, AutoNodeId.parse(AutoNodeId.encode(ym)))

        val offlineCol = AutoNodeId.OfflineCollection(key = "vk:playlist:-1:2:")
        assertEquals(offlineCol, AutoNodeId.parse(AutoNodeId.encode(offlineCol)))

        val seed = AutoNodeId.PlaySeed(
            seeds = listOf("mood:happy", "setting:energy:high"),
            header = "Настроение: вечер",
            title = "Лайт, 100%",
        )
        assertEquals(seed, AutoNodeId.parse(AutoNodeId.encode(seed)))

        val track = AutoNodeId.PlayTrack(trackId = "vk:-123_456", contextId = "list:vk:-123:67:")
        assertEquals(track, AutoNodeId.parse(AutoNodeId.encode(track)))

        assertNull(AutoNodeId.parse("list:vk:-100:55"))
        assertNull(AutoNodeId.parse("list:ym:onlyuid"))
        assertNull(AutoNodeId.parse("play:track:"))
    }

    @Test
    fun getItemResolvesNodesAndTracks() = runBlocking {
        val dataSource = FakeAutoDataSource(
            offlineTracks = listOf(AutoTrack(id = "t1", title = "Offline Song", artists = "Artist")),
            offlineCollections = listOf(AutoOfflineCollection(key = "k1", title = "Saved", trackIds = listOf("t1"))),
        )
        val tree = createTree(dataSource, isRu = false)

        assertEquals("Wave", tree.getItem(AutoBrowseTree.TAB_WAVE)?.mediaMetadata?.title?.toString())
        assertEquals("My Wave", tree.getItem(AutoBrowseTree.PLAY_WAVE)?.mediaMetadata?.title?.toString())

        val offlineItem = tree.getItem(AutoBrowseTree.OFFLINE_ALL)
        assertNotNull(offlineItem)
        assertEquals("1 track", offlineItem?.mediaMetadata?.subtitle?.toString())

        val trackId = AutoNodeId.encode(AutoNodeId.PlayTrack("t1", AutoBrowseTree.OFFLINE_ALL))
        val trackItem = tree.getItem(trackId)
        assertNotNull(trackItem)
        assertEquals("Offline Song", trackItem?.mediaMetadata?.title?.toString())

        assertNull(tree.getItem("does:not:exist"))
    }
}
