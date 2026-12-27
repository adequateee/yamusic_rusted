package io.github.adequateee.yamusicrusted.core

import android.content.Context

object NativeBridge {
    init {
        System.loadLibrary("yamusic")
    }

    external fun initAndroidContext(context: Context)
}
