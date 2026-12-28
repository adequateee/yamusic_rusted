import org.jetbrains.kotlin.gradle.dsl.JvmTarget
import java.util.Properties

plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.android)
    alias(libs.plugins.kotlin.compose)
}

val requestedAbis: List<String> = providers.gradleProperty("rustAbis")
    .orNull
    ?.split(',')
    ?.map { it.trim() }
    ?.filter { it.isNotEmpty() }
    ?.takeIf { it.isNotEmpty() }
    ?: listOf("arm64-v8a")

val rustProfile: String = providers.gradleProperty("rustProfile")
    .orNull
    ?.trim()
    ?.takeIf { it.isNotEmpty() }
    ?: if (gradle.startParameter.taskNames.any { it.contains("Release", ignoreCase = true) }) {
        "release"
    } else {
        "fast"
    }

require(rustProfile in setOf("release", "fast", "debug")) {
    "Unsupported -PrustProfile='$rustProfile'. Expected one of: release, fast, debug."
}

val abiToTriple: Map<String, String> = mapOf(
    "arm64-v8a" to "aarch64-linux-android",
    "x86_64" to "x86_64-linux-android",
)

val isWindows: Boolean = System.getProperty("os.name").lowercase().contains("win")
val isMac: Boolean = System.getProperty("os.name").lowercase().contains("mac")

fun resolveAndroidSdkDir(): java.io.File {
    val envHome = System.getenv("ANDROID_HOME")?.takeIf { it.isNotBlank() }
        ?: System.getenv("ANDROID_SDK_ROOT")?.takeIf { it.isNotBlank() }
    if (envHome != null) {
        val dir = file(envHome)
        if (dir.isDirectory) return dir
    }

    val localPropsFile = rootProject.file("local.properties")
    if (localPropsFile.isFile) {
        val props = Properties()
        localPropsFile.inputStream().use { props.load(it) }
        val sdkProp = props.getProperty("sdk.dir")?.takeIf { it.isNotBlank() }
        if (sdkProp != null) {
            val dir = file(sdkProp)
            if (dir.isDirectory) return dir
        }
    }

    throw GradleException("Android SDK directory not found. Set ANDROID_HOME, ANDROID_SDK_ROOT, or sdk.dir in android/local.properties.")
}

fun compareNumericVersion(a: String, b: String): Int {
    val pa = a.split('.').map { it.toIntOrNull() ?: 0 }
    val pb = b.split('.').map { it.toIntOrNull() ?: 0 }
    val len = maxOf(pa.size, pb.size)
    for (i in 0 until len) {
        val diff = pa.getOrElse(i) { 0 }.compareTo(pb.getOrElse(i) { 0 })
        if (diff != 0) return diff
    }
    return 0
}

fun resolveLatestNdkDir(sdkDir: java.io.File): java.io.File {
    val ndkRoot = sdkDir.resolve("ndk")
    if (!ndkRoot.isDirectory) {
        throw GradleException("Android NDK directory not found at ${ndkRoot.absolutePath}")
    }
    val versionRegex = Regex("""^\d+(\.\d+){1,3}$""")
    val latest = ndkRoot.listFiles()
        ?.filter { it.isDirectory && versionRegex.matches(it.name) }
        ?.maxWithOrNull { a, b -> compareNumericVersion(a.name, b.name) }
        ?: throw GradleException("No versioned Android NDK installations found in ${ndkRoot.absolutePath}")
    return latest
}

fun resolveHostPrebuiltDir(ndkDir: java.io.File): java.io.File {
    val prebuiltRoot = ndkDir.resolve("toolchains/llvm/prebuilt")
    val candidates = when {
        isWindows -> listOf("windows-x86_64")
        isMac -> {
            val arch = System.getProperty("os.arch").lowercase()
            if (arch.contains("aarch64") || arch.contains("arm64")) {
                listOf("darwin-arm64", "darwin-x86_64")
            } else {
                listOf("darwin-x86_64", "darwin-arm64")
            }
        }
        else -> listOf("linux-x86_64")
    }
    return candidates
        .map { prebuiltRoot.resolve(it) }
        .firstOrNull { it.isDirectory }
        ?: throw GradleException("NDK host prebuilt toolchain not found under ${prebuiltRoot.absolutePath} (checked: ${candidates.joinToString()})")
}

fun resolveCargoTargetDir(): java.io.File {
    val envTarget = System.getenv("CARGO_TARGET_DIR")?.takeIf { it.isNotBlank() }
    if (envTarget != null) return file(envTarget)
    return if (isWindows) {
        file("""E:\Android\cargo-target\yamusic_rusted""")
    } else {
        rootProject.file("rust/target")
    }
}

val generatedJniLibsDir = layout.buildDirectory.dir("generated/jniLibs")
val generatedUniffiKotlinDir = layout.buildDirectory.dir("generated/uniffi/kotlin")
val rustManifestFile = rootProject.file("rust/Cargo.toml")

val envKeystorePath = System.getenv("ANDROID_KEYSTORE_PATH")?.takeIf { it.isNotBlank() }
val envKeystorePassword = System.getenv("ANDROID_KEYSTORE_PASSWORD")?.takeIf { it.isNotBlank() }
val envKeyAlias = System.getenv("ANDROID_KEY_ALIAS")?.takeIf { it.isNotBlank() }
val envKeyPassword = System.getenv("ANDROID_KEY_PASSWORD")?.takeIf { it.isNotBlank() } ?: envKeystorePassword
val hasReleaseSigning = envKeystorePath != null && envKeystorePassword != null && envKeyAlias != null

android {
    namespace = "io.github.adequateee.yamusicrusted"
    compileSdk = 35

    defaultConfig {
        applicationId = "io.github.adequateee.yamusicrusted"
        minSdk = 29
        targetSdk = 35
        versionCode = 10300
        versionName = "1.3.0"

        ndk {
            abiFilters += requestedAbis
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    buildFeatures {
        compose = true
        buildConfig = true
    }

    packaging {
        jniLibs {
            useLegacyPackaging = false
        }
    }

    sourceSets["main"].apply {
        assets.srcDir("../../assets/fonts")
        jniLibs.srcDir(generatedJniLibsDir)
        java.srcDir(generatedUniffiKotlinDir)
    }

    signingConfigs {
        getByName("debug") {
            enableV1Signing = true
            enableV2Signing = true
        }
        if (hasReleaseSigning) {
            create("release") {
                storeFile = file(envKeystorePath!!)
                storePassword = envKeystorePassword
                keyAlias = envKeyAlias
                keyPassword = envKeyPassword
                enableV1Signing = true
                enableV2Signing = true
            }
        }
    }

    buildTypes {
        getByName("debug") {
            signingConfig = signingConfigs.getByName("debug")
        }
        getByName("release") {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro",
            )
            signingConfig = if (hasReleaseSigning) {
                signingConfigs.getByName("release")
            } else {
                signingConfigs.getByName("debug")
            }
        }
    }
}

kotlin {
    compilerOptions {
        jvmTarget.set(JvmTarget.JVM_17)
    }
}

val buildRustLibs = tasks.register("buildRustLibs") {
    group = "rust"
    description = "Builds libyamusic.so for requested Android ABIs and stages JNI libraries."

    doLast {
        if (!rustManifestFile.isFile) {
            throw GradleException("Rust manifest not found at ${rustManifestFile.absolutePath}")
        }

        val sdkDir = resolveAndroidSdkDir()
        val ndkDir = resolveLatestNdkDir(sdkDir)
        val hostPrebuiltDir = resolveHostPrebuiltDir(ndkDir)
        val llvmBinDir = hostPrebuiltDir.resolve("bin")
        val cargoTargetDir = resolveCargoTargetDir()
        val clangExt = if (isWindows) ".cmd" else ""
        val arName = if (isWindows) "llvm-ar.exe" else "llvm-ar"
        val stripName = if (isWindows) "llvm-strip.exe" else "llvm-strip"
        val outRoot = generatedJniLibsDir.get().asFile
        outRoot.deleteRecursively()
        outRoot.mkdirs()

        for (abi in requestedAbis) {
            val triple = abiToTriple[abi]
                ?: throw GradleException("Unsupported ABI '$abi'. Expected one of: ${abiToTriple.keys.joinToString()}")
            val key = triple.replace('-', '_')
            val keyUpper = key.uppercase()
            val clang = llvmBinDir.resolve("${triple}29-clang$clangExt")
            val clangxx = llvmBinDir.resolve("${triple}29-clang++$clangExt")
            val ar = llvmBinDir.resolve(arName)

            val cargoArgs = mutableListOf(
                "cargo",
                "build",
                "--target",
                triple,
                "--manifest-path",
                rustManifestFile.absolutePath,
            )
            if (rustProfile != "debug") {
                cargoArgs.addAll(listOf("--profile", rustProfile))
            }

            logger.lifecycle("Building Rust library for ABI=$abi ($triple), profile=$rustProfile...")
            val pb = ProcessBuilder(cargoArgs)
                .directory(rustManifestFile.parentFile)
                .redirectErrorStream(true)
            val env = pb.environment()
            env.remove("RUSTFLAGS")
            env.remove("CARGO_ENCODED_RUSTFLAGS")
            env["CC_$key"] = clang.absolutePath
            env["CXX_$key"] = clangxx.absolutePath
            env["AR_$key"] = ar.absolutePath
            env["CARGO_TARGET_${keyUpper}_LINKER"] = clang.absolutePath
            env["CARGO_TARGET_${keyUpper}_RUSTFLAGS"] =
                "-C link-arg=-Wl,-z,max-page-size=16384 -C link-arg=-Wl,--no-as-needed -C link-arg=-lc++_shared -C link-arg=-Wl,--as-needed"
            env["ANDROID_NDK_ROOT"] = ndkDir.absolutePath
            env["ANDROID_NDK"] = ndkDir.absolutePath
            env["ANDROID_NDK_HOME"] = ndkDir.absolutePath
            env["CARGO_TARGET_DIR"] = cargoTargetDir.absolutePath

            val proc = pb.start()
            proc.outputStream.close()
            proc.inputStream.bufferedReader().useLines { lines ->
                lines.forEach { logger.lifecycle(it) }
            }
            val exitCode = proc.waitFor()
            if (exitCode != 0) {
                throw GradleException("cargo build failed for $triple (exit code $exitCode)")
            }

            val builtSo = cargoTargetDir.resolve("$triple/$rustProfile/libyamusic.so")
            if (!builtSo.isFile) {
                throw GradleException("Expected built library not found: ${builtSo.absolutePath}")
            }
            val cppShared = hostPrebuiltDir.resolve("sysroot/usr/lib/$triple/libc++_shared.so")
            if (!cppShared.isFile) {
                throw GradleException("Expected libc++_shared.so not found: ${cppShared.absolutePath}")
            }

            val abiOutDir = outRoot.resolve(abi)
            abiOutDir.mkdirs()
            val stagedSo = abiOutDir.resolve("libyamusic.so")
            val stagedCpp = abiOutDir.resolve("libc++_shared.so")
            builtSo.copyTo(stagedSo, overwrite = true)
            cppShared.copyTo(stagedCpp, overwrite = true)
            if (rustProfile != "debug") {
                val stripTool = llvmBinDir.resolve(stripName)
                if (stripTool.isFile) {
                    for (libFile in listOf(stagedSo, stagedCpp)) {
                        val stripProc = ProcessBuilder(stripTool.absolutePath, "--strip-unneeded", libFile.absolutePath)
                            .redirectErrorStream(true)
                            .start()
                        stripProc.outputStream.close()
                        stripProc.inputStream.bufferedReader().useLines { lines ->
                            lines.forEach { logger.lifecycle(it) }
                        }
                        val stripExit = stripProc.waitFor()
                        if (stripExit != 0) {
                            throw GradleException("llvm-strip failed for ${libFile.name} ($abi, exit code $stripExit)")
                        }
                    }
                }
            }
        }
    }
}

val generateUniffiBindings = tasks.register("generateUniffiBindings") {
    group = "rust"
    description = "Generates Kotlin UniFFI bindings from the compiled libyamusic.so."
    dependsOn(buildRustLibs)

    doLast {
        val firstAbi = requestedAbis.first()
        val firstTriple = abiToTriple[firstAbi]
            ?: throw GradleException("Unsupported ABI '$firstAbi'")
        val cargoTargetDir = resolveCargoTargetDir()
        val soFile = cargoTargetDir.resolve("$firstTriple/$rustProfile/libyamusic.so")
        if (!soFile.isFile) {
            throw GradleException("Compiled library for UniFFI generation not found: ${soFile.absolutePath}")
        }

        val outDir = generatedUniffiKotlinDir.get().asFile
        outDir.deleteRecursively()
        outDir.mkdirs()

        val args = listOf(
            "cargo",
            "run",
            "--manifest-path",
            rustManifestFile.absolutePath,
            "--bin",
            "uniffi-bindgen",
            "--features",
            "bindgen",
            "--",
            "generate",
            "--library",
            soFile.absolutePath,
            "--language",
            "kotlin",
            "--no-format",
            "--out-dir",
            outDir.absolutePath,
        )

        logger.lifecycle("Generating UniFFI Kotlin bindings from ${soFile.absolutePath}...")
        val pb = ProcessBuilder(args)
            .directory(rustManifestFile.parentFile)
            .redirectErrorStream(true)
        val env = pb.environment()
        val keysToRemove = env.keys.filter { k ->
            (k.startsWith("CARGO_TARGET_") && (k.endsWith("_LINKER") || k.endsWith("_RUSTFLAGS"))) ||
                k in setOf(
                    "RUSTFLAGS",
                    "CARGO_ENCODED_RUSTFLAGS",
                    "CARGO_BUILD_TARGET",
                    "ANDROID_NDK_ROOT",
                    "ANDROID_NDK",
                    "ANDROID_NDK_HOME",
                    "CFLAGS",
                    "CXXFLAGS",
                    "LDFLAGS",
                    "CC_aarch64_linux_android",
                    "CXX_aarch64_linux_android",
                    "AR_aarch64_linux_android",
                    "CC_x86_64_linux_android",
                    "CXX_x86_64_linux_android",
                    "AR_x86_64_linux_android",
                )
        }
        keysToRemove.forEach { env.remove(it) }
        env["CARGO_TARGET_DIR"] = cargoTargetDir.absolutePath

        val proc = pb.start()
        proc.outputStream.close()
        proc.inputStream.bufferedReader().useLines { lines ->
            lines.forEach { logger.lifecycle(it) }
        }
        val exitCode = proc.waitFor()
        if (exitCode != 0) {
            throw GradleException("uniffi-bindgen failed (exit code $exitCode)")
        }
    }
}

tasks.matching { it.name == "preBuild" }.configureEach {
    dependsOn(generateUniffiBindings)
}

tasks.configureEach {
    if (name.startsWith("merge") && name.endsWith("JniLibFolders")) {
        dependsOn(buildRustLibs)
    }
    if (name.startsWith("compile") && name.endsWith("Kotlin")) {
        dependsOn(generateUniffiBindings)
    }
}

dependencies {
    implementation(libs.androidx.core.ktx)
    implementation(libs.androidx.activity.compose)
    implementation(platform(libs.androidx.compose.bom))
    implementation(libs.androidx.compose.ui)
    implementation(libs.androidx.compose.ui.tooling.preview)
    implementation(libs.androidx.compose.material3)
    implementation(libs.androidx.compose.material.icons.extended)
    implementation(libs.androidx.lifecycle.runtime.ktx)
    implementation(libs.androidx.lifecycle.runtime.compose)
    implementation(libs.androidx.lifecycle.viewmodel.compose)
    implementation(libs.androidx.navigation.compose)
    implementation(libs.androidx.palette.ktx)
    implementation(libs.androidx.media3.exoplayer)
    implementation(libs.androidx.media3.session)
    implementation(libs.androidx.media3.common)
    implementation(libs.androidx.browser)
    implementation(libs.androidx.work.runtime.ktx)
    implementation(libs.androidx.glance.appwidget)
    implementation(libs.coil.compose)
    implementation(libs.coil.network.okhttp)
    implementation(libs.kotlinx.coroutines.android)
    implementation(libs.guava)
    implementation(libs.jna) {
        artifact {
            type = "aar"
        }
    }

    testImplementation(libs.junit)
    debugImplementation(libs.androidx.compose.ui.tooling)
}
