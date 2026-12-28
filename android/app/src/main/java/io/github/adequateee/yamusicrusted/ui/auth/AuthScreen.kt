package io.github.adequateee.yamusicrusted.ui.auth

import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.SystemClock
import android.widget.Toast
import androidx.browser.customtabs.CustomTabsIntent
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material.icons.automirrored.rounded.Logout
import androidx.compose.material.icons.automirrored.rounded.OpenInNew
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.CheckCircle
import androidx.compose.material.icons.rounded.ContentCopy
import androidx.compose.material.icons.rounded.ErrorOutline
import androidx.compose.material.icons.rounded.QrCode2
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.adequateee.yamusicrusted.R
import io.github.adequateee.yamusicrusted.core.PlayerRepository
import kotlin.math.ceil
import kotlin.math.floor
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import uniffi.yamusic.AuthState
import uniffi.yamusic.VkPollResult
import uniffi.yamusic.VkQrSessionInfo
import uniffi.yamusic.YandexDeviceCode
import uniffi.yamusic.YandexPollResult

private val YandexAccent = Color(0xFFFFDB4D)
private val YandexOnAccent = Color(0xFF141414)
private val VkAccent = Color(0xFF2756FF)
private val StatusGreen = Color(0xFF2ECC71)
private val QrDark = Color(0xFF111111)

@Composable
fun AuthScreen(
    authState: AuthState,
    canNavigateBack: Boolean,
    onDone: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val colors = MaterialTheme.colorScheme

    Column(
        modifier = modifier
            .fillMaxSize()
            .background(colors.background)
            .systemBarsPadding()
            .imePadding()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 16.dp, vertical = 16.dp),
        verticalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                modifier = Modifier.weight(1f),
            ) {
                if (canNavigateBack) {
                    IconButton(onClick = onDone) {
                        Icon(
                            imageVector = Icons.AutoMirrored.Rounded.ArrowBack,
                            contentDescription = stringResource(R.string.auth_cd_back),
                            tint = colors.onBackground,
                        )
                    }
                    Spacer(modifier = Modifier.width(4.dp))
                }
                Column {
                    Text(
                        text = stringResource(R.string.auth_title),
                        color = colors.onBackground,
                        fontSize = 24.sp,
                        fontWeight = FontWeight.Bold,
                    )
                    Text(
                        text = stringResource(R.string.auth_subtitle),
                        color = colors.onSurfaceVariant,
                        fontSize = 13.sp,
                    )
                }
            }

            if (canNavigateBack) {
                Button(
                    onClick = onDone,
                    shape = RoundedCornerShape(12.dp),
                    colors = ButtonDefaults.buttonColors(
                        containerColor = YandexAccent,
                        contentColor = YandexOnAccent,
                    ),
                ) {
                    Text(
                        text = stringResource(R.string.auth_done),
                        fontWeight = FontWeight.SemiBold,
                    )
                }
            }
        }

        YandexAuthCard(authState = authState)
        VkAuthCard(authState = authState)

        if (canNavigateBack) {
            OutlinedButton(
                onClick = onDone,
                modifier = Modifier
                    .fillMaxWidth()
                    .height(48.dp),
                shape = RoundedCornerShape(14.dp),
                border = BorderStroke(1.dp, colors.outline),
            ) {
                Text(
                    text = stringResource(R.string.auth_back_to_player),
                    color = colors.onBackground,
                    fontWeight = FontWeight.Medium,
                )
            }
        }

        Spacer(modifier = Modifier.height(8.dp))
    }
}

@Composable
private fun YandexAuthCard(authState: AuthState) {
    val colors = MaterialTheme.colorScheme
    val context = LocalContext.current
    val scope = rememberCoroutineScope()

    var code by remember { mutableStateOf<YandexDeviceCode?>(null) }
    var loading by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    var copied by remember { mutableStateOf(false) }
    var reloadKey by remember { mutableIntStateOf(0) }
    var loggingOut by remember { mutableStateOf(false) }

    val expiredText = stringResource(R.string.auth_yandex_expired)
    val startErrorTemplate = stringResource(R.string.auth_yandex_error_start)
    val pollErrorTemplate = stringResource(R.string.auth_yandex_error_poll)
    val openFailedText = stringResource(R.string.auth_yandex_open_failed)

    LaunchedEffect(copied) {
        if (copied) {
            delay(2_500L)
            copied = false
        }
    }

    LaunchedEffect(authState.yandexLoggedIn, reloadKey) {
        if (authState.yandexLoggedIn) {
            code = null
            loading = false
            error = null
            copied = false
            return@LaunchedEffect
        }

        loading = true
        error = null
        code = null
        copied = false

        val deviceName = Build.MODEL?.takeIf { it.isNotBlank() } ?: "Android"
        val deviceCode = try {
            PlayerRepository.yandexStartLogin(deviceName)
        } catch (e: CancellationException) {
            throw e
        } catch (t: Throwable) {
            loading = false
            error = String.format(startErrorTemplate, t.message ?: t::class.java.simpleName)
            return@LaunchedEffect
        }

        code = deviceCode
        loading = false

        val intervalMs = maxOf(deviceCode.intervalSecs.toLong(), 2L) * 1000L
        val expiresAtMs = SystemClock.elapsedRealtime() + maxOf(deviceCode.expiresInSecs.toLong(), 30L) * 1000L

        while (isActive) {
            delay(intervalMs)
            if (SystemClock.elapsedRealtime() >= expiresAtMs) {
                error = expiredText
                break
            }
            val result = try {
                PlayerRepository.yandexPollLogin(deviceCode.deviceCode)
            } catch (e: CancellationException) {
                throw e
            } catch (t: Throwable) {
                error = String.format(pollErrorTemplate, t.message ?: t::class.java.simpleName)
                break
            }

            when (result) {
                is YandexPollResult.Pending -> Unit
                is YandexPollResult.Done -> {
                    PlayerRepository.refreshAuthState()
                    break
                }
                is YandexPollResult.Failed -> {
                    error = result.message.ifBlank { String.format(pollErrorTemplate, "failed") }
                    break
                }
            }
        }
    }

    Surface(
        modifier = Modifier.fillMaxWidth(),
        shape = RoundedCornerShape(20.dp),
        color = colors.surface,
        border = BorderStroke(
            width = 1.dp,
            color = if (authState.yandexLoggedIn) StatusGreen.copy(alpha = 0.45f) else colors.outline,
        ),
    ) {
        Column(
            modifier = Modifier.padding(18.dp),
            verticalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            ServiceHeader(
                title = stringResource(R.string.auth_yandex_title),
                accent = YandexAccent,
                badgeText = if (authState.yandexLoggedIn) {
                    stringResource(
                        if (authState.hasPlus) R.string.player_plus_active else R.string.player_plus_inactive,
                    )
                } else {
                    null
                },
                badgeActive = authState.hasPlus,
            )

            if (authState.yandexLoggedIn) {
                val accountName = authState.yandexLogin.ifBlank {
                    stringResource(R.string.auth_yandex_connected_fallback)
                }
                ConnectedRow(
                    text = stringResource(R.string.auth_yandex_connected_as, accountName),
                    logoutText = stringResource(R.string.auth_yandex_logout),
                    loggingOut = loggingOut,
                    onLogout = {
                        scope.launch {
                            loggingOut = true
                            try {
                                PlayerRepository.yandexLogout()
                            } catch (e: CancellationException) {
                                throw e
                            } catch (t: Throwable) {
                                error = t.message ?: t::class.java.simpleName
                            } finally {
                                loggingOut = false
                            }
                        }
                    },
                )
            } else {
                Text(
                    text = stringResource(R.string.auth_yandex_hint),
                    color = colors.onSurfaceVariant,
                    fontSize = 14.sp,
                )

                val currentCode = code
                when {
                    loading -> {
                        LoadingRow(text = stringResource(R.string.auth_yandex_loading), accent = YandexAccent)
                    }
                    error != null -> {
                        ErrorBanner(message = error.orEmpty())
                        Button(
                            onClick = { reloadKey++ },
                            modifier = Modifier.fillMaxWidth(),
                            shape = RoundedCornerShape(12.dp),
                            colors = ButtonDefaults.buttonColors(
                                containerColor = YandexAccent,
                                contentColor = YandexOnAccent,
                            ),
                        ) {
                            Icon(
                                imageVector = Icons.Rounded.Refresh,
                                contentDescription = null,
                                modifier = Modifier.size(18.dp),
                            )
                            Spacer(modifier = Modifier.width(8.dp))
                            Text(
                                text = stringResource(R.string.auth_yandex_new_code),
                                fontWeight = FontWeight.SemiBold,
                            )
                        }
                    }
                    currentCode != null -> {
                        Surface(
                            modifier = Modifier.fillMaxWidth(),
                            shape = RoundedCornerShape(16.dp),
                            color = YandexAccent.copy(alpha = 0.12f),
                            border = BorderStroke(1.dp, YandexAccent.copy(alpha = 0.45f)),
                        ) {
                            Text(
                                text = currentCode.userCode,
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .padding(vertical = 18.dp, horizontal = 12.dp),
                                textAlign = TextAlign.Center,
                                color = colors.onSurface,
                                fontSize = 30.sp,
                                fontFamily = FontFamily.Monospace,
                                fontWeight = FontWeight.Bold,
                                letterSpacing = 5.sp,
                            )
                        }

                        Button(
                            onClick = {
                                copyToClipboard(context, "Yandex code", currentCode.userCode)
                                copied = true
                                val targetUrl = currentCode.verificationUrl.ifBlank { "https://ya.ru/device" }
                                openWithCustomTabsThenView(context, targetUrl, openFailedText)
                            },
                            modifier = Modifier
                                .fillMaxWidth()
                                .height(48.dp),
                            shape = RoundedCornerShape(12.dp),
                            colors = ButtonDefaults.buttonColors(
                                containerColor = YandexAccent,
                                contentColor = YandexOnAccent,
                            ),
                        ) {
                            Icon(
                                imageVector = Icons.AutoMirrored.Rounded.OpenInNew,
                                contentDescription = null,
                                modifier = Modifier.size(18.dp),
                            )
                            Spacer(modifier = Modifier.width(8.dp))
                            Text(
                                text = stringResource(R.string.auth_yandex_open_url),
                                fontWeight = FontWeight.SemiBold,
                            )
                        }

                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            OutlinedButton(
                                onClick = {
                                    copyToClipboard(context, "Yandex code", currentCode.userCode)
                                    copied = true
                                },
                                modifier = Modifier.weight(1f),
                                shape = RoundedCornerShape(12.dp),
                                border = BorderStroke(1.dp, colors.outline),
                            ) {
                                Icon(
                                    imageVector = if (copied) Icons.Rounded.Check else Icons.Rounded.ContentCopy,
                                    contentDescription = null,
                                    tint = if (copied) StatusGreen else colors.onSurface,
                                    modifier = Modifier.size(16.dp),
                                )
                                Spacer(modifier = Modifier.width(6.dp))
                                Text(
                                    text = stringResource(
                                        if (copied) R.string.auth_yandex_code_copied else R.string.auth_yandex_copy_code,
                                    ),
                                    color = if (copied) StatusGreen else colors.onSurface,
                                    fontSize = 13.sp,
                                )
                            }

                            TextButton(
                                onClick = { reloadKey++ },
                                shape = RoundedCornerShape(12.dp),
                            ) {
                                Icon(
                                    imageVector = Icons.Rounded.Refresh,
                                    contentDescription = null,
                                    tint = colors.onSurfaceVariant,
                                    modifier = Modifier.size(16.dp),
                                )
                                Spacer(modifier = Modifier.width(4.dp))
                                Text(
                                    text = stringResource(R.string.auth_yandex_new_code),
                                    color = colors.onSurfaceVariant,
                                    fontSize = 12.sp,
                                )
                            }
                        }

                        PollingRow(
                            text = stringResource(R.string.auth_yandex_waiting),
                            accent = YandexAccent,
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun VkAuthCard(authState: AuthState) {
    val colors = MaterialTheme.colorScheme
    val context = LocalContext.current
    val scope = rememberCoroutineScope()

    var session by remember { mutableStateOf<VkQrSessionInfo?>(null) }
    var loading by remember { mutableStateOf(false) }
    var scanned by remember { mutableStateOf(false) }
    var needOtp by remember { mutableStateOf(false) }
    var otpCode by remember { mutableStateOf("") }
    var submittingOtp by remember { mutableStateOf(false) }
    var otpError by remember { mutableStateOf<String?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    var reloadKey by remember { mutableIntStateOf(0) }
    var loggingOut by remember { mutableStateOf(false) }

    val expiredText = stringResource(R.string.auth_vk_expired)
    val startErrorTemplate = stringResource(R.string.auth_vk_error_start)
    val pollErrorTemplate = stringResource(R.string.auth_vk_error_poll)
    val otpErrorTemplate = stringResource(R.string.auth_vk_error_otp)
    val openFailedText = stringResource(R.string.auth_vk_open_failed)

    LaunchedEffect(authState.vkLoggedIn, reloadKey) {
        if (authState.vkLoggedIn) {
            session = null
            loading = false
            scanned = false
            needOtp = false
            otpCode = ""
            otpError = null
            error = null
            return@LaunchedEffect
        }

        loading = true
        scanned = false
        needOtp = false
        otpCode = ""
        otpError = null
        error = null
        session = null

        val qrSession = try {
            PlayerRepository.vkStartQrLogin()
        } catch (e: CancellationException) {
            throw e
        } catch (t: Throwable) {
            loading = false
            error = String.format(startErrorTemplate, t.message ?: t::class.java.simpleName)
            return@LaunchedEffect
        }

        session = qrSession
        loading = false

        val expiresAtMs = SystemClock.elapsedRealtime() + maxOf(qrSession.expiresInSecs.toLong(), 30L) * 1000L

        while (isActive) {
            delay(2_000L)
            if (SystemClock.elapsedRealtime() >= expiresAtMs) {
                error = expiredText
                break
            }

            val result = try {
                PlayerRepository.vkPollQrLogin(qrSession.sessionId)
            } catch (e: CancellationException) {
                throw e
            } catch (t: Throwable) {
                error = String.format(pollErrorTemplate, t.message ?: t::class.java.simpleName)
                break
            }

            when (result) {
                is VkPollResult.Pending -> Unit
                is VkPollResult.Scanned -> {
                    scanned = true
                }
                is VkPollResult.NeedOtp -> {
                    scanned = true
                    needOtp = true
                }
                is VkPollResult.Done -> {
                    PlayerRepository.refreshAuthState()
                    break
                }
                is VkPollResult.Expired -> {
                    error = expiredText
                    break
                }
                is VkPollResult.Failed -> {
                    error = result.message.ifBlank { String.format(pollErrorTemplate, "failed") }
                    break
                }
            }
        }
    }

    val submitOtp: () -> Unit = submit@{
        val activeSession = session ?: return@submit
        if (otpCode.length != 6 || submittingOtp) return@submit
        scope.launch {
            submittingOtp = true
            otpError = null
            try {
                PlayerRepository.vkSubmitOtp(activeSession.sessionId, otpCode)
                PlayerRepository.refreshAuthState()
            } catch (e: CancellationException) {
                throw e
            } catch (t: Throwable) {
                otpError = String.format(otpErrorTemplate, t.message ?: t::class.java.simpleName)
            } finally {
                submittingOtp = false
            }
        }
    }

    Surface(
        modifier = Modifier.fillMaxWidth(),
        shape = RoundedCornerShape(20.dp),
        color = colors.surface,
        border = BorderStroke(
            width = 1.dp,
            color = if (authState.vkLoggedIn) StatusGreen.copy(alpha = 0.45f) else colors.outline,
        ),
    ) {
        Column(
            modifier = Modifier.padding(18.dp),
            verticalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            ServiceHeader(
                title = stringResource(R.string.auth_vk_title),
                accent = VkAccent,
                badgeText = null,
                badgeActive = false,
            )

            if (authState.vkLoggedIn) {
                val accountName = authState.vkName.ifBlank {
                    stringResource(R.string.auth_vk_connected_fallback)
                }
                ConnectedRow(
                    text = stringResource(R.string.auth_vk_connected_as, accountName),
                    logoutText = stringResource(R.string.auth_vk_logout),
                    loggingOut = loggingOut,
                    onLogout = {
                        scope.launch {
                            loggingOut = true
                            try {
                                PlayerRepository.vkLogout()
                            } catch (e: CancellationException) {
                                throw e
                            } catch (t: Throwable) {
                                error = t.message ?: t::class.java.simpleName
                            } finally {
                                loggingOut = false
                            }
                        }
                    },
                )
            } else {
                Text(
                    text = stringResource(R.string.auth_vk_hint),
                    color = colors.onSurfaceVariant,
                    fontSize = 14.sp,
                )

                val currentSession = session
                when {
                    loading -> {
                        LoadingRow(text = stringResource(R.string.auth_vk_loading), accent = VkAccent)
                    }
                    error != null -> {
                        ErrorBanner(message = error.orEmpty())
                        Button(
                            onClick = { reloadKey++ },
                            modifier = Modifier.fillMaxWidth(),
                            shape = RoundedCornerShape(12.dp),
                            colors = ButtonDefaults.buttonColors(
                                containerColor = VkAccent,
                                contentColor = Color.White,
                            ),
                        ) {
                            Icon(
                                imageVector = Icons.Rounded.Refresh,
                                contentDescription = null,
                                modifier = Modifier.size(18.dp),
                            )
                            Spacer(modifier = Modifier.width(8.dp))
                            Text(
                                text = stringResource(R.string.auth_vk_refresh_qr),
                                fontWeight = FontWeight.SemiBold,
                            )
                        }
                    }
                    currentSession != null -> {
                        if (!needOtp) {
                            Box(
                                modifier = Modifier.fillMaxWidth(),
                                contentAlignment = Alignment.Center,
                            ) {
                                VkQrCodeBox(
                                    session = currentSession,
                                    modifier = Modifier
                                        .widthIn(max = 236.dp)
                                        .fillMaxWidth(0.72f),
                                )
                            }

                            Button(
                                onClick = {
                                    openWithViewThenCustomTabs(
                                        context = context,
                                        url = currentSession.authUrl,
                                        errorMessage = openFailedText,
                                    )
                                },
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .height(48.dp),
                                shape = RoundedCornerShape(12.dp),
                                colors = ButtonDefaults.buttonColors(
                                    containerColor = VkAccent,
                                    contentColor = Color.White,
                                ),
                            ) {
                                Icon(
                                    imageVector = Icons.AutoMirrored.Rounded.OpenInNew,
                                    contentDescription = null,
                                    modifier = Modifier.size(18.dp),
                                )
                                Spacer(modifier = Modifier.width(8.dp))
                                Text(
                                    text = stringResource(R.string.auth_vk_open_app),
                                    fontWeight = FontWeight.SemiBold,
                                )
                            }
                        }

                        if (scanned && !needOtp) {
                            Surface(
                                modifier = Modifier.fillMaxWidth(),
                                shape = RoundedCornerShape(12.dp),
                                color = VkAccent.copy(alpha = 0.14f),
                                border = BorderStroke(1.dp, VkAccent.copy(alpha = 0.45f)),
                            ) {
                                Row(
                                    modifier = Modifier.padding(horizontal = 12.dp, vertical = 10.dp),
                                    verticalAlignment = Alignment.CenterVertically,
                                ) {
                                    CircularProgressIndicator(
                                        modifier = Modifier.size(16.dp),
                                        strokeWidth = 2.dp,
                                        color = VkAccent,
                                    )
                                    Spacer(modifier = Modifier.width(10.dp))
                                    Text(
                                        text = stringResource(R.string.auth_vk_scanned),
                                        color = colors.onSurface,
                                        fontSize = 13.sp,
                                        fontWeight = FontWeight.Medium,
                                    )
                                }
                            }
                        } else if (!needOtp) {
                            PollingRow(
                                text = stringResource(R.string.auth_vk_waiting),
                                accent = VkAccent,
                            )
                        }

                        if (needOtp) {
                            Text(
                                text = stringResource(R.string.auth_vk_otp_hint),
                                color = colors.onSurface,
                                fontSize = 14.sp,
                                fontWeight = FontWeight.Medium,
                            )
                            OutlinedTextField(
                                value = otpCode,
                                onValueChange = { input ->
                                    otpCode = input.filter(Char::isDigit).take(6)
                                    otpError = null
                                },
                                label = { Text(stringResource(R.string.auth_vk_otp_label)) },
                                singleLine = true,
                                modifier = Modifier.fillMaxWidth(),
                                shape = RoundedCornerShape(12.dp),
                                keyboardOptions = KeyboardOptions(
                                    keyboardType = KeyboardType.Number,
                                    imeAction = ImeAction.Done,
                                ),
                                keyboardActions = KeyboardActions(
                                    onDone = { submitOtp() },
                                ),
                            )
                            if (otpError != null) {
                                ErrorBanner(message = otpError.orEmpty())
                            }
                            Button(
                                onClick = submitOtp,
                                enabled = otpCode.length == 6 && !submittingOtp,
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .height(48.dp),
                                shape = RoundedCornerShape(12.dp),
                                colors = ButtonDefaults.buttonColors(
                                    containerColor = VkAccent,
                                    contentColor = Color.White,
                                ),
                            ) {
                                if (submittingOtp) {
                                    CircularProgressIndicator(
                                        modifier = Modifier.size(18.dp),
                                        strokeWidth = 2.dp,
                                        color = Color.White,
                                    )
                                } else {
                                    Text(
                                        text = stringResource(R.string.auth_vk_otp_submit),
                                        fontWeight = FontWeight.SemiBold,
                                    )
                                }
                            }
                        }

                        TextButton(
                            onClick = { reloadKey++ },
                            modifier = Modifier.align(Alignment.End),
                        ) {
                            Icon(
                                imageVector = Icons.Rounded.Refresh,
                                contentDescription = null,
                                tint = colors.onSurfaceVariant,
                                modifier = Modifier.size(16.dp),
                            )
                            Spacer(modifier = Modifier.width(6.dp))
                            Text(
                                text = stringResource(R.string.auth_vk_refresh_qr),
                                color = colors.onSurfaceVariant,
                                fontSize = 13.sp,
                            )
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun VkQrCodeBox(
    session: VkQrSessionInfo,
    modifier: Modifier = Modifier,
) {
    val sizeInt = session.qrSize.toInt()
    val modules = session.qrModules
    val qrCd = stringResource(R.string.auth_vk_qr_cd)
    val isValid = sizeInt > 0 && modules.size >= sizeInt * sizeInt

    Surface(
        modifier = modifier
            .aspectRatio(1f)
            .semantics { contentDescription = qrCd },
        shape = RoundedCornerShape(16.dp),
        color = Color.White,
        border = BorderStroke(1.dp, Color(0xFFE0E0E6)),
    ) {
        if (isValid) {
            Canvas(modifier = Modifier.fillMaxSize()) {
                val quiet = 3
                val total = sizeInt + quiet * 2
                val side = minOf(size.width, size.height)
                val cell = side / total
                val offsetX = (size.width - cell * total) / 2f
                val offsetY = (size.height - cell * total) / 2f

                drawRect(color = Color.White)
                for (row in 0 until sizeInt) {
                    val y0 = floor(offsetY + (quiet + row) * cell)
                    val y1 = ceil(offsetY + (quiet + row + 1) * cell)
                    val rowOffset = row * sizeInt
                    for (col in 0 until sizeInt) {
                        if ((modules[rowOffset + col].toInt() and 0xFF) != 0) {
                            val x0 = floor(offsetX + (quiet + col) * cell)
                            val x1 = ceil(offsetX + (quiet + col + 1) * cell)
                            drawRect(
                                color = QrDark,
                                topLeft = Offset(x0, y0),
                                size = Size(x1 - x0, y1 - y0),
                            )
                        }
                    }
                }
            }
        } else {
            Box(
                modifier = Modifier.fillMaxSize(),
                contentAlignment = Alignment.Center,
            ) {
                Icon(
                    imageVector = Icons.Rounded.QrCode2,
                    contentDescription = null,
                    tint = QrDark.copy(alpha = 0.5f),
                    modifier = Modifier.size(64.dp),
                )
            }
        }
    }
}

@Composable
private fun ServiceHeader(
    title: String,
    accent: Color,
    badgeText: String?,
    badgeActive: Boolean,
) {
    val colors = MaterialTheme.colorScheme
    Row(
        modifier = Modifier.fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.SpaceBetween,
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Box(
                modifier = Modifier
                    .size(12.dp)
                    .clip(CircleShape)
                    .background(accent),
            )
            Spacer(modifier = Modifier.width(10.dp))
            Text(
                text = title,
                color = colors.onSurface,
                fontSize = 18.sp,
                fontWeight = FontWeight.Bold,
            )
        }
        if (badgeText != null) {
            Surface(
                shape = RoundedCornerShape(999.dp),
                color = if (badgeActive) YandexAccent.copy(alpha = 0.16f) else colors.surfaceVariant,
                border = BorderStroke(
                    width = 1.dp,
                    color = if (badgeActive) YandexAccent.copy(alpha = 0.55f) else colors.outline,
                ),
            ) {
                Text(
                    text = badgeText,
                    modifier = Modifier.padding(horizontal = 10.dp, vertical = 4.dp),
                    color = if (badgeActive) colors.onSurface else colors.onSurfaceVariant,
                    fontSize = 11.sp,
                    fontWeight = FontWeight.SemiBold,
                )
            }
        }
    }
}

@Composable
private fun ConnectedRow(
    text: String,
    logoutText: String,
    loggingOut: Boolean,
    onLogout: () -> Unit,
) {
    val colors = MaterialTheme.colorScheme
    Row(
        modifier = Modifier.fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.SpaceBetween,
    ) {
        Row(
            verticalAlignment = Alignment.CenterVertically,
            modifier = Modifier.weight(1f),
        ) {
            Icon(
                imageVector = Icons.Rounded.CheckCircle,
                contentDescription = null,
                tint = StatusGreen,
                modifier = Modifier.size(20.dp),
            )
            Spacer(modifier = Modifier.width(8.dp))
            Text(
                text = text,
                color = colors.onSurface,
                fontSize = 14.sp,
                fontWeight = FontWeight.Medium,
            )
        }
        Spacer(modifier = Modifier.width(8.dp))
        OutlinedButton(
            onClick = onLogout,
            enabled = !loggingOut,
            shape = RoundedCornerShape(10.dp),
            border = BorderStroke(1.dp, colors.outline),
        ) {
            if (loggingOut) {
                CircularProgressIndicator(
                    modifier = Modifier.size(14.dp),
                    strokeWidth = 2.dp,
                    color = colors.onSurface,
                )
            } else {
                Icon(
                    imageVector = Icons.AutoMirrored.Rounded.Logout,
                    contentDescription = null,
                    tint = colors.error,
                    modifier = Modifier.size(16.dp),
                )
                Spacer(modifier = Modifier.width(6.dp))
                Text(
                    text = logoutText,
                    color = colors.error,
                    fontSize = 13.sp,
                )
            }
        }
    }
}

@Composable
private fun LoadingRow(
    text: String,
    accent: Color,
) {
    val colors = MaterialTheme.colorScheme
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.Center,
    ) {
        CircularProgressIndicator(
            modifier = Modifier.size(20.dp),
            strokeWidth = 2.5.dp,
            color = accent,
        )
        Spacer(modifier = Modifier.width(12.dp))
        Text(
            text = text,
            color = colors.onSurfaceVariant,
            fontSize = 14.sp,
        )
    }
}

@Composable
private fun PollingRow(
    text: String,
    accent: Color,
) {
    val colors = MaterialTheme.colorScheme
    Row(
        modifier = Modifier.fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.Center,
    ) {
        CircularProgressIndicator(
            modifier = Modifier.size(14.dp),
            strokeWidth = 2.dp,
            color = accent,
        )
        Spacer(modifier = Modifier.width(8.dp))
        Text(
            text = text,
            color = colors.onSurfaceVariant,
            fontSize = 12.sp,
        )
    }
}

@Composable
private fun ErrorBanner(message: String) {
    val colors = MaterialTheme.colorScheme
    Surface(
        modifier = Modifier.fillMaxWidth(),
        shape = RoundedCornerShape(12.dp),
        color = colors.error.copy(alpha = 0.12f),
        border = BorderStroke(1.dp, colors.error.copy(alpha = 0.45f)),
    ) {
        Row(
            modifier = Modifier.padding(horizontal = 12.dp, vertical = 10.dp),
            verticalAlignment = Alignment.Top,
        ) {
            Icon(
                imageVector = Icons.Rounded.ErrorOutline,
                contentDescription = null,
                tint = colors.error,
                modifier = Modifier.size(18.dp),
            )
            Spacer(modifier = Modifier.width(8.dp))
            Text(
                text = message,
                color = colors.error,
                fontSize = 13.sp,
            )
        }
    }
}

private fun copyToClipboard(context: Context, label: String, text: String) {
    val manager = context.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager ?: return
    manager.setPrimaryClip(ClipData.newPlainText(label, text))
}

private fun openWithCustomTabsThenView(
    context: Context,
    url: String,
    errorMessage: String,
) {
    val uri = Uri.parse(url)
    try {
        CustomTabsIntent.Builder()
            .setShowTitle(true)
            .build()
            .launchUrl(context, uri)
    } catch (_: ActivityNotFoundException) {
        openWithViewIntent(context, uri, errorMessage)
    } catch (_: Throwable) {
        openWithViewIntent(context, uri, errorMessage)
    }
}

private fun openWithViewIntent(
    context: Context,
    uri: Uri,
    errorMessage: String,
) {
    try {
        val intent = Intent(Intent.ACTION_VIEW, uri).apply {
            addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        }
        context.startActivity(intent)
    } catch (_: Throwable) {
        Toast.makeText(context, errorMessage, Toast.LENGTH_SHORT).show()
    }
}

private fun openWithViewThenCustomTabs(
    context: Context,
    url: String,
    errorMessage: String,
) {
    if (url.isBlank()) {
        Toast.makeText(context, errorMessage, Toast.LENGTH_SHORT).show()
        return
    }
    val uri = Uri.parse(url)
    try {
        val intent = Intent(Intent.ACTION_VIEW, uri).apply {
            addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        }
        context.startActivity(intent)
    } catch (_: Throwable) {
        try {
            CustomTabsIntent.Builder()
                .setShowTitle(true)
                .build()
                .launchUrl(context, uri)
        } catch (_: Throwable) {
            Toast.makeText(context, errorMessage, Toast.LENGTH_SHORT).show()
        }
    }
}
