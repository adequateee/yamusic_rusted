# Keep JNA classes and native bindings used by UniFFI
-keep class com.sun.jna.** { *; }
-keep interface com.sun.jna.** { *; }
-keepclassmembers class * extends com.sun.jna.Structure { *; }
-keepclassmembers class * implements com.sun.jna.Callback { *; }
-dontwarn java.awt.**

# Keep generated UniFFI bindings
-keep class uniffi.** { *; }
-keep interface uniffi.** { *; }

# Keep JNI bridge called from Rust
-keep class io.github.adequateee.yamusicrusted.core.NativeBridge { *; }

# Keep Media3 classes (used in upcoming playback milestones)
-keep class androidx.media3.** { *; }
