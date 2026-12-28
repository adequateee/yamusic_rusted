package io.github.adequateee.yamusicrusted

import android.Manifest
import android.content.ComponentName
import android.content.Context
import android.content.ContextWrapper
import android.content.Intent
import android.content.pm.PackageManager
import android.content.res.Configuration
import android.content.res.Resources
import android.os.Build
import android.os.Bundle
import android.util.Log
import androidx.activity.ComponentActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBarsPadding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.ErrorOutline
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.content.ContextCompat
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.lifecycleScope
import androidx.media3.session.MediaController
import androidx.media3.session.SessionToken
import com.google.common.util.concurrent.ListenableFuture
import io.github.adequateee.yamusicrusted.core.PlayerRepository
import io.github.adequateee.yamusicrusted.core.SettingsRepository
import io.github.adequateee.yamusicrusted.core.SleepTimerManager
import io.github.adequateee.yamusicrusted.media.MusicLibraryService
import io.github.adequateee.yamusicrusted.ui.auth.AuthScreen
import io.github.adequateee.yamusicrusted.ui.navigation.AppNavHost
import io.github.adequateee.yamusicrusted.ui.theme.YaMusicTheme
import java.util.Locale
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

class MainActivity : ComponentActivity() {
    private var controllerFuture: ListenableFuture<MediaController>? = null
    private var mediaController: MediaController? = null
    private var pendingDeepLink = mutableStateOf<String?>(null)

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        handleDeepLink(intent)

        val info = App.bootstrap
        val bootstrapError = App.bootstrapError

        SleepTimerManager.attach(applicationContext)
        SettingsRepository.attach(applicationContext)
        if (info != null) {
            SettingsRepository.load()
        }

        setContent {
            val settings by SettingsRepository.settings.collectAsStateWithLifecycle()
            val themeMode = if (info != null) settings.theme else "system"
            val langCode = if (info != null) settings.lang else "system"

            val baseConfig = LocalConfiguration.current
            val baseContext = LocalContext.current

            val targetLocale = remember(langCode) { resolveLocale(langCode) }
            LaunchedEffect(targetLocale) {
                if (Locale.getDefault() != targetLocale) {
                    Locale.setDefault(targetLocale)
                }
            }

            val localizedConfig = remember(baseConfig, targetLocale) {
                Configuration(baseConfig).apply {
                    setLocale(targetLocale)
                    setLayoutDirection(targetLocale)
                }
            }
            val localizedContext = remember(baseContext, localizedConfig) {
                val res = baseContext.createConfigurationContext(localizedConfig).resources
                LocalizedContextWrapper(baseContext, res)
            }

            CompositionLocalProvider(
                LocalConfiguration provides localizedConfig,
                LocalContext provides localizedContext,
            ) {
                YaMusicTheme(themeMode = themeMode) {
                    Surface(
                        modifier = Modifier.fillMaxSize(),
                        color = MaterialTheme.colorScheme.background,
                    ) {
                        if (bootstrapError != null && info == null) {
                            BootstrapErrorScreen(error = bootstrapError)
                        } else {
                            val deepLink by pendingDeepLink
                            YaMusicRoot(
                                pendingDeepLinkRoute = deepLink,
                                onConsumeDeepLink = { pendingDeepLink.value = null },
                            )
                        }
                    }
                }
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        handleDeepLink(intent)
    }

    private fun handleDeepLink(intent: Intent?) {
        val data = intent?.data ?: return
        if (data.scheme == "yamusicrusted" && data.host == "recognize") {
            pendingDeepLink.value = "recognize"
        }
    }

    override fun onStart() {
        super.onStart()
        connectMediaController()
        if (App.bootstrap != null) {
            PlayerRepository.setRemoteForeground(true)
            lifecycleScope.launch {
                try {
                    PlayerRepository.refreshAuthState()
                } catch (e: CancellationException) {
                    throw e
                } catch (t: Throwable) {
                    Log.w(TAG, "Failed to refresh auth state on start", t)
                }
            }
        }
    }

    override fun onStop() {
        PlayerRepository.setRemoteForeground(false)
        mediaController = null
        controllerFuture?.let { MediaController.releaseFuture(it) }
        controllerFuture = null
        super.onStop()
    }

    private fun connectMediaController() {
        val token = SessionToken(this, ComponentName(this, MusicLibraryService::class.java))
        val future = MediaController.Builder(this, token).buildAsync()
        controllerFuture = future
        future.addListener(
            {
                if (controllerFuture === future) {
                    try {
                        mediaController = future.get()
                    } catch (t: Throwable) {
                        Log.w(TAG, "MediaController connection failed", t)
                    }
                }
            },
            ContextCompat.getMainExecutor(this),
        )
    }

    companion object {
        private const val TAG = "MainActivity"
    }
}

@Composable
private fun YaMusicRoot(
    pendingDeepLinkRoute: String? = null,
    onConsumeDeepLink: () -> Unit = {},
) {
    val context = LocalContext.current
    val authState by PlayerRepository.authState.collectAsStateWithLifecycle()

    var requestedNotifications by rememberSaveable { mutableStateOf(false) }
    val notifPermissionLauncher = rememberLauncherForActivityResult(
        contract = ActivityResultContracts.RequestPermission(),
    ) { }

    LaunchedEffect(Unit) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU && !requestedNotifications) {
            val granted = ContextCompat.checkSelfPermission(
                context,
                Manifest.permission.POST_NOTIFICATIONS,
            ) == PackageManager.PERMISSION_GRANTED
            if (!granted) {
                requestedNotifications = true
                notifPermissionLauncher.launch(Manifest.permission.POST_NOTIFICATIONS)
            }
        }
    }

    val hasAnyAccount = authState.yandexLoggedIn || authState.vkLoggedIn
    var showAccounts by rememberSaveable { mutableStateOf(false) }

    LaunchedEffect(hasAnyAccount) {
        if (!hasAnyAccount) {
            showAccounts = false
        }
    }

    if (!hasAnyAccount || showAccounts) {
        AuthScreen(
            authState = authState,
            canNavigateBack = hasAnyAccount,
            onDone = { showAccounts = false },
        )
    } else {
        AppNavHost(
            authState = authState,
            onOpenAccounts = { showAccounts = true },
            pendingDeepLinkRoute = pendingDeepLinkRoute,
            onConsumeDeepLink = onConsumeDeepLink,
        )
    }
}

private fun resolveLocale(langCode: String): Locale {
    return when (langCode) {
        "ru" -> Locale.forLanguageTag("ru")
        "en" -> Locale.forLanguageTag("en")
        else -> {
            val sysLocales = Resources.getSystem().configuration.locales
            if (!sysLocales.isEmpty) sysLocales[0] else Locale.getDefault()
        }
    }
}

private class LocalizedContextWrapper(
    base: Context,
    private val localizedResources: Resources,
) : ContextWrapper(base) {
    override fun getResources(): Resources = localizedResources
}

@Composable
private fun BootstrapErrorScreen(error: String) {
    val colors = MaterialTheme.colorScheme
    Column(
        modifier = Modifier
            .fillMaxSize()
            .systemBarsPadding()
            .padding(24.dp),
        verticalArrangement = Arrangement.Center,
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Icon(
            imageVector = Icons.Rounded.ErrorOutline,
            contentDescription = null,
            tint = colors.error,
            modifier = Modifier.size(40.dp),
        )
        Spacer(modifier = Modifier.height(12.dp))
        Text(
            text = stringResource(R.string.diag_status_error),
            color = colors.onBackground,
            fontSize = 20.sp,
            fontWeight = FontWeight.Bold,
        )
        Spacer(modifier = Modifier.height(12.dp))
        Surface(
            modifier = Modifier.fillMaxWidth(),
            shape = RoundedCornerShape(14.dp),
            color = colors.surface,
            border = BorderStroke(1.dp, colors.error.copy(alpha = 0.45f)),
        ) {
            Text(
                text = error,
                modifier = Modifier.padding(14.dp),
                color = colors.error,
                fontSize = 13.sp,
                fontFamily = FontFamily.Monospace,
            )
        }
    }
}
