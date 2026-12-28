package io.github.adequateee.yamusicrusted.core

import android.content.Context

object NativeBridge {
    init {
        System.loadLibrary("c++_shared")
        System.loadLibrary("yamusic")
    }

    external fun initAndroidContext(context: Context)
}
