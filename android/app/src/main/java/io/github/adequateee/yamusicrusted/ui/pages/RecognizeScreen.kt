package io.github.adequateee.yamusicrusted.ui.pages

import android.Manifest
import android.content.pm.PackageManager
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material.icons.rounded.ErrorOutline
import androidx.compose.material.icons.rounded.GraphicEq
import androidx.compose.material.icons.rounded.Mic
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material.icons.rounded.Stop
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.content.ContextCompat
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import io.github.adequateee.yamusicrusted.audio.MicRecorder
import io.github.adequateee.yamusicrusted.core.OfflineRepository
import io.github.adequateee.yamusicrusted.core.PlayerRepository
import io.github.adequateee.yamusicrusted.ui.components.CoverArt
import io.github.adequateee.yamusicrusted.ui.theme.YaMusicColors
import java.util.Locale
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import uniffi.yamusic.RecognizedTrackDto

private sealed interface RecognizeUiState {
    data class PermissionRequired(val denied: Boolean) : RecognizeUiState
    data object Listening : RecognizeUiState
    data object Recognizing : RecognizeUiState
    data class Found(val track: RecognizedTrackDto) : RecognizeUiState
    data object NotFound : RecognizeUiState
    data class Error(val message: String) : RecognizeUiState
}

@Composable
fun RecognizeScreen(
    bottomContentPadding: Dp,
    onBack: () -> Unit,
    onOpenSearchWithQuery: (String) -> Unit,
    modifier: Modifier = Modifier,
) {
    val context = LocalContext.current
    val colors = MaterialTheme.colorScheme
    val scope = rememberCoroutineScope()
    val isRu = remember { Locale.getDefault().language == "ru" }

    val recorder = remember { MicRecorder() }
    val rawAmplitude by recorder.amplitude.collectAsStateWithLifecycle()
    val smoothAmplitude by animateFloatAsState(
        targetValue = rawAmplitude.coerceIn(0f, 1f),
        animationSpec = tween(durationMillis = 90),
        label = "micAmplitude",
    )

    var uiState by remember {
        val granted = ContextCompat.checkSelfPermission(
            context,
            Manifest.permission.RECORD_AUDIO,
        ) == PackageManager.PERMISSION_GRANTED
        mutableStateOf<RecognizeUiState>(
            if (granted) RecognizeUiState.Listening else RecognizeUiState.PermissionRequired(denied = false),
        )
    }
    var activeJob by remember { mutableStateOf<Job?>(null) }

    fun startRecognition() {
        activeJob?.cancel()
        uiState = RecognizeUiState.Listening
        activeJob = scope.launch {
            try {
                PlayerRepository.pause()
                val samples = recorder.recordSamples(MicRecorder.DEFAULT_DURATION_MS)
                if (samples.isEmpty()) {
                    uiState = RecognizeUiState.Error(
                        if (isRu) "Не удалось записать аудио с микрофона" else "Failed to record audio from microphone",
                    )
                    return@launch
                }
                uiState = RecognizeUiState.Recognizing
                val found = OfflineRepository.recognize(samples, MicRecorder.SAMPLE_RATE)
                uiState = if (found != null) {
                    RecognizeUiState.Found(found)
                } else {
                    RecognizeUiState.NotFound
                }
            } catch (ce: CancellationException) {
                throw ce
            } catch (t: Throwable) {
                uiState = RecognizeUiState.Error(
                    t.message?.takeIf { it.isNotBlank() }
                        ?: if (isRu) "Ошибка распознавания" else "Recognition error",
                )
            }
        }
    }

    fun stopListening() {
        activeJob?.cancel()
        activeJob = null
        uiState = RecognizeUiState.NotFound
    }

    val permissionLauncher = rememberLauncherForActivityResult(
        contract = ActivityResultContracts.RequestPermission(),
    ) { granted ->
        if (granted) {
            startRecognition()
        } else {
            uiState = RecognizeUiState.PermissionRequired(denied = true)
        }
    }

    LaunchedEffect(Unit) {
        val granted = ContextCompat.checkSelfPermission(
            context,
            Manifest.permission.RECORD_AUDIO,
        ) == PackageManager.PERMISSION_GRANTED
        if (granted) {
            startRecognition()
        } else {
            permissionLauncher.launch(Manifest.permission.RECORD_AUDIO)
        }
    }

    DisposableEffect(Unit) {
        onDispose {
            activeJob?.cancel()
        }
    }

    val bgBrush = Brush.verticalGradient(
        listOf(
            YaMusicColors.YandexYellow.copy(alpha = 0.14f),
            colors.background,
            colors.background,
        ),
    )

    Column(
        modifier = modifier
            .fillMaxSize()
            .background(bgBrush)
            .statusBarsPadding(),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 4.dp, vertical = 6.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            IconButton(onClick = onBack) {
                Icon(
                    imageVector = Icons.AutoMirrored.Rounded.ArrowBack,
                    contentDescription = if (isRu) "Назад" else "Back",
                    tint = colors.onBackground,
                )
            }
            Text(
                text = if (isRu) "Распознавание" else "Recognize music",
                color = colors.onBackground,
                fontSize = 22.sp,
                fontWeight = FontWeight.Bold,
                modifier = Modifier.padding(start = 4.dp),
            )
        }

        Column(
            modifier = Modifier
                .weight(1f)
                .fillMaxWidth()
                .verticalScroll(rememberScrollState())
                .padding(start = 24.dp, end = 24.dp, top = 16.dp, bottom = bottomContentPadding + 28.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.Center,
        ) {
            when (val state = uiState) {
                is RecognizeUiState.PermissionRequired -> {
                    RadarOrb(
                        listening = false,
                        recognizing = false,
                        amplitude = 0f,
                        onClick = { permissionLauncher.launch(Manifest.permission.RECORD_AUDIO) },
                    )
                    Spacer(modifier = Modifier.height(28.dp))
                    Text(
                        text = if (isRu) "Нужен доступ к микрофону" else "Microphone permission required",
                        color = colors.onBackground,
                        fontSize = 20.sp,
                        fontWeight = FontWeight.Bold,
                        textAlign = TextAlign.Center,
                    )
                    Spacer(modifier = Modifier.height(8.dp))
                    Text(
                        text = if (isRu) {
                            if (state.denied) {
                                "Разрешите доступ к микрофону, чтобы определить играющий рядом трек. Если окно не появляется, включите разрешение в настройках Android."
                            } else {
                                "Аудио записывается только на 7 секунд для распознавания и не сохраняется."
                            }
                        } else {
                            if (state.denied) {
                                "Allow microphone access to identify music playing nearby. If the prompt does not appear, enable it in Android settings."
                            } else {
                                "Audio is recorded for 7 seconds for recognition only and is not saved."
                            }
                        },
                        color = colors.onSurfaceVariant,
                        fontSize = 14.sp,
                        textAlign = TextAlign.Center,
                    )
                    Spacer(modifier = Modifier.height(24.dp))
                    Button(
                        onClick = { permissionLauncher.launch(Manifest.permission.RECORD_AUDIO) },
                        shape = RoundedCornerShape(999.dp),
                        colors = ButtonDefaults.buttonColors(
                            containerColor = YaMusicColors.YandexYellow,
                            contentColor = Color(0xFF141414),
                        ),
                        modifier = Modifier.height(48.dp),
                    ) {
                        Icon(
                            imageVector = Icons.Rounded.Mic,
                            contentDescription = null,
                            modifier = Modifier.size(18.dp),
                        )
                        Spacer(modifier = Modifier.width(8.dp))
                        Text(
                            text = if (isRu) "Разрешить микрофон" else "Allow microphone",
                            fontWeight = FontWeight.SemiBold,
                        )
                    }
                }

                is RecognizeUiState.Listening -> {
                    RadarOrb(
                        listening = true,
                        recognizing = false,
                        amplitude = smoothAmplitude,
                        onClick = { stopListening() },
                    )
                    Spacer(modifier = Modifier.height(28.dp))
                    Text(
                        text = if (isRu) "Слушаю…" else "Listening…",
                        color = colors.onBackground,
                        fontSize = 22.sp,
                        fontWeight = FontWeight.Bold,
                    )
                    Spacer(modifier = Modifier.height(8.dp))
                    Text(
                        text = if (isRu) {
                            "Поднесите телефон ближе к источнику звука"
                        } else {
                            "Hold your phone closer to the music source"
                        },
                        color = colors.onSurfaceVariant,
                        fontSize = 14.sp,
                        textAlign = TextAlign.Center,
                    )
                    Spacer(modifier = Modifier.height(24.dp))
                    OutlinedButton(
                        onClick = { stopListening() },
                        shape = RoundedCornerShape(999.dp),
                        border = BorderStroke(1.dp, colors.outline),
                        modifier = Modifier.height(46.dp),
                    ) {
                        Icon(
                            imageVector = Icons.Rounded.Stop,
                            contentDescription = null,
                            tint = colors.onSurface,
                            modifier = Modifier.size(18.dp),
                        )
                        Spacer(modifier = Modifier.width(8.dp))
                        Text(
                            text = if (isRu) "Остановить" else "Stop",
                            color = colors.onSurface,
                            fontWeight = FontWeight.SemiBold,
                        )
                    }
                }

                is RecognizeUiState.Recognizing -> {
                    RadarOrb(
                        listening = false,
                        recognizing = true,
                        amplitude = 0.2f,
                        onClick = {},
                    )
                    Spacer(modifier = Modifier.height(28.dp))
                    Text(
                        text = if (isRu) "Распознаю трек…" else "Identifying track…",
                        color = colors.onBackground,
                        fontSize = 20.sp,
                        fontWeight = FontWeight.Bold,
                    )
                    Spacer(modifier = Modifier.height(8.dp))
                    Text(
                        text = if (isRu) "Подождите пару секунд" else "Just a couple seconds",
                        color = colors.onSurfaceVariant,
                        fontSize = 14.sp,
                    )
                }

                is RecognizeUiState.Found -> {
                    FoundTrackCard(
                        track = state.track,
                        isRu = isRu,
                        onSearchAndPlay = {
                            val query = state.track.searchQuery
                                .ifBlank { "${state.track.artist} ${state.track.title}".trim() }
                            if (query.isNotBlank()) {
                                onOpenSearchWithQuery(query)
                            }
                        },
                        onRetry = { startRecognition() },
                    )
                }

                is RecognizeUiState.NotFound -> {
                    RadarOrb(
                        listening = false,
                        recognizing = false,
                        amplitude = 0f,
                        onClick = { startRecognition() },
                    )
                    Spacer(modifier = Modifier.height(28.dp))
                    Text(
                        text = if (isRu) "Трек не распознан" else "Track not recognized",
                        color = colors.onBackground,
                        fontSize = 20.sp,
                        fontWeight = FontWeight.Bold,
                    )
                    Spacer(modifier = Modifier.height(8.dp))
                    Text(
                        text = if (isRu) {
                            "Попробуйте ещё раз в более тихом месте или ближе к динамику"
                        } else {
                            "Try again somewhere quieter or closer to the speaker"
                        },
                        color = colors.onSurfaceVariant,
                        fontSize = 14.sp,
                        textAlign = TextAlign.Center,
                    )
                    Spacer(modifier = Modifier.height(24.dp))
                    Button(
                        onClick = { startRecognition() },
                        shape = RoundedCornerShape(999.dp),
                        colors = ButtonDefaults.buttonColors(
                            containerColor = YaMusicColors.YandexYellow,
                            contentColor = Color(0xFF141414),
                        ),
                        modifier = Modifier.height(48.dp),
                    ) {
                        Icon(
                            imageVector = Icons.Rounded.Refresh,
                            contentDescription = null,
                            modifier = Modifier.size(18.dp),
                        )
                        Spacer(modifier = Modifier.width(8.dp))
                        Text(
                            text = if (isRu) "Попробовать снова" else "Try again",
                            fontWeight = FontWeight.SemiBold,
                        )
                    }
                }

                is RecognizeUiState.Error -> {
                    Box(
                        modifier = Modifier
                            .size(96.dp)
                            .clip(CircleShape)
                            .background(YaMusicColors.ErrorRed.copy(alpha = 0.14f)),
                        contentAlignment = Alignment.Center,
                    ) {
                        Icon(
                            imageVector = Icons.Rounded.ErrorOutline,
                            contentDescription = null,
                            tint = YaMusicColors.ErrorRed,
                            modifier = Modifier.size(44.dp),
                        )
                    }
                    Spacer(modifier = Modifier.height(24.dp))
                    Text(
                        text = if (isRu) "Не удалось распознать" else "Recognition failed",
                        color = colors.onBackground,
                        fontSize = 20.sp,
                        fontWeight = FontWeight.Bold,
                    )
                    Spacer(modifier = Modifier.height(8.dp))
                    Text(
                        text = state.message,
                        color = colors.onSurfaceVariant,
                        fontSize = 14.sp,
                        textAlign = TextAlign.Center,
                    )
                    Spacer(modifier = Modifier.height(24.dp))
                    Button(
                        onClick = { startRecognition() },
                        shape = RoundedCornerShape(999.dp),
                        colors = ButtonDefaults.buttonColors(
                            containerColor = YaMusicColors.YandexYellow,
                            contentColor = Color(0xFF141414),
                        ),
                        modifier = Modifier.height(48.dp),
                    ) {
                        Icon(
                            imageVector = Icons.Rounded.Refresh,
                            contentDescription = null,
                            modifier = Modifier.size(18.dp),
                        )
                        Spacer(modifier = Modifier.width(8.dp))
                        Text(
                            text = if (isRu) "Попробовать снова" else "Try again",
                            fontWeight = FontWeight.SemiBold,
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun RadarOrb(
    listening: Boolean,
    recognizing: Boolean,
    amplitude: Float,
    onClick: () -> Unit,
) {
    val transition = rememberInfiniteTransition(label = "radarPulse")
    val phase by transition.animateFloat(
        initialValue = 0f,
        targetValue = 1f,
        animationSpec = infiniteRepeatable(
            animation = tween(durationMillis = 1900, easing = LinearEasing),
            repeatMode = RepeatMode.Restart,
        ),
        label = "radarPhase",
    )

    val accent = YaMusicColors.YandexYellow
    Box(
        modifier = Modifier.size(250.dp),
        contentAlignment = Alignment.Center,
    ) {
        Canvas(modifier = Modifier.fillMaxSize()) {
            val baseRadius = size.minDimension * 0.22f
            val maxRadius = size.minDimension * 0.49f

            if (listening) {
                for (i in 0 until 3) {
                    val p = (phase + i / 3f) % 1f
                    val boost = amplitude * size.minDimension * 0.08f
                    val radius = baseRadius + (maxRadius - baseRadius) * p + boost * (1f - p * 0.5f)
                    val alpha = (1f - p) * (0.28f + amplitude * 0.48f)
                    drawCircle(
                        color = accent.copy(alpha = alpha.coerceIn(0f, 0.85f)),
                        radius = radius.coerceAtMost(maxRadius),
                        style = Stroke(width = 2.5.dp.toPx()),
                    )
                }
                drawCircle(
                    color = accent.copy(alpha = 0.08f + amplitude * 0.16f),
                    radius = baseRadius + amplitude * size.minDimension * 0.12f,
                )
            } else {
                drawCircle(
                    color = accent.copy(alpha = 0.12f),
                    radius = baseRadius + 24.dp.toPx(),
                    style = Stroke(width = 1.5.dp.toPx()),
                )
                drawCircle(
                    color = accent.copy(alpha = 0.06f),
                    radius = baseRadius + 46.dp.toPx(),
                    style = Stroke(width = 1.dp.toPx()),
                )
            }
        }

        val orbScaleSize = if (listening) (112f + amplitude * 14f).dp else 112.dp
        Box(
            modifier = Modifier
                .size(orbScaleSize)
                .clip(CircleShape)
                .background(
                    Brush.radialGradient(
                        listOf(
                            Color(0xFFFFE57F),
                            accent,
                            Color(0xFFE6B800),
                        ),
                    ),
                )
                .clickable(enabled = !recognizing, onClick = onClick),
            contentAlignment = Alignment.Center,
        ) {
            when {
                recognizing -> CircularProgressIndicator(
                    color = Color(0xFF141414),
                    strokeWidth = 3.5.dp,
                    modifier = Modifier.size(40.dp),
                )
                listening -> Icon(
                    imageVector = Icons.Rounded.GraphicEq,
                    contentDescription = null,
                    tint = Color(0xFF141414),
                    modifier = Modifier.size(46.dp),
                )
                else -> Icon(
                    imageVector = Icons.Rounded.Mic,
                    contentDescription = null,
                    tint = Color(0xFF141414),
                    modifier = Modifier.size(46.dp),
                )
            }
        }
    }
}

@Composable
private fun FoundTrackCard(
    track: RecognizedTrackDto,
    isRu: Boolean,
    onSearchAndPlay: () -> Unit,
    onRetry: () -> Unit,
) {
    val colors = MaterialTheme.colorScheme
    Column(
        modifier = Modifier.fillMaxWidth(),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Text(
            text = if (isRu) "Найдено!" else "Match found!",
            color = YaMusicColors.YandexYellow,
            fontSize = 14.sp,
            fontWeight = FontWeight.Bold,
        )
        Spacer(modifier = Modifier.height(16.dp))
        Surface(
            modifier = Modifier.fillMaxWidth(),
            shape = RoundedCornerShape(22.dp),
            color = colors.surface,
            border = BorderStroke(1.dp, colors.outlineVariant),
        ) {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(20.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                CoverArt(
                    coverUrl = track.coverUrl,
                    contentDescription = track.title,
                    placeholderIconSize = 54.dp,
                    modifier = Modifier
                        .size(196.dp)
                        .clip(RoundedCornerShape(16.dp)),
                )
                Spacer(modifier = Modifier.height(18.dp))
                Text(
                    text = track.title,
                    color = colors.onSurface,
                    fontSize = 22.sp,
                    fontWeight = FontWeight.Bold,
                    textAlign = TextAlign.Center,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
                if (track.artist.isNotBlank()) {
                    Spacer(modifier = Modifier.height(4.dp))
                    Text(
                        text = track.artist,
                        color = colors.onSurfaceVariant,
                        fontSize = 16.sp,
                        fontWeight = FontWeight.Medium,
                        textAlign = TextAlign.Center,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                if (track.album.isNotBlank()) {
                    Spacer(modifier = Modifier.height(4.dp))
                    Text(
                        text = track.album,
                        color = colors.onSurfaceVariant.copy(alpha = 0.78f),
                        fontSize = 13.sp,
                        textAlign = TextAlign.Center,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        }
        Spacer(modifier = Modifier.height(22.dp))
        Button(
            onClick = onSearchAndPlay,
            shape = RoundedCornerShape(999.dp),
            colors = ButtonDefaults.buttonColors(
                containerColor = YaMusicColors.YandexYellow,
                contentColor = Color(0xFF141414),
            ),
            modifier = Modifier
                .fillMaxWidth()
                .height(50.dp),
        ) {
            Icon(
                imageVector = Icons.Rounded.Search,
                contentDescription = null,
                modifier = Modifier.size(20.dp),
            )
            Spacer(modifier = Modifier.width(8.dp))
            Text(
                text = if (isRu) "Найти и послушать" else "Find & play",
                fontSize = 15.sp,
                fontWeight = FontWeight.SemiBold,
            )
        }
        Spacer(modifier = Modifier.height(10.dp))
        OutlinedButton(
            onClick = onRetry,
            shape = RoundedCornerShape(999.dp),
            border = BorderStroke(1.dp, colors.outline),
            modifier = Modifier
                .fillMaxWidth()
                .height(46.dp),
        ) {
            Icon(
                imageVector = Icons.Rounded.Refresh,
                contentDescription = null,
                tint = colors.onSurface,
                modifier = Modifier.size(18.dp),
            )
            Spacer(modifier = Modifier.width(8.dp))
            Text(
                text = if (isRu) "Распознать ещё" else "Recognize another",
                color = colors.onSurface,
                fontWeight = FontWeight.Medium,
            )
        }
    }
}
