package io.github.adequateee.yamusicrusted.media

import androidx.media3.common.Player
import org.junit.Assert.assertEquals
import org.junit.Test

class RustPlayerAdapterTest {

    @Test
    fun idleWithoutTrackNeverReportsIsLoading() {
        val (playbackState, isLoading) = resolveMedia3PlaybackState(
            hasTrack = false,
            loading = true,
        )
        assertEquals(Player.STATE_IDLE, playbackState)
        assertEquals(false, isLoading)
    }

    @Test
    fun idleWithoutTrackWhenNotLoading() {
        val (playbackState, isLoading) = resolveMedia3PlaybackState(
            hasTrack = false,
            loading = false,
        )
        assertEquals(Player.STATE_IDLE, playbackState)
        assertEquals(false, isLoading)
    }

    @Test
    fun trackLoadingMapsToBufferingWithIsLoading() {
        val (playbackState, isLoading) = resolveMedia3PlaybackState(
            hasTrack = true,
            loading = true,
        )
        assertEquals(Player.STATE_BUFFERING, playbackState)
        assertEquals(true, isLoading)
    }

    @Test
    fun trackLoadedMapsToReadyWithoutIsLoading() {
        val (playbackState, isLoading) = resolveMedia3PlaybackState(
            hasTrack = true,
            loading = false,
        )
        assertEquals(Player.STATE_READY, playbackState)
        assertEquals(false, isLoading)
    }
}
