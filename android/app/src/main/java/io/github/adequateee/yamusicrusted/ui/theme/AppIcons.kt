package io.github.adequateee.yamusicrusted.ui.theme

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PathFillType
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.path
import androidx.compose.ui.unit.dp

/**
 * Собственные минималистичные векторные иконки нижней навигации и плеера.
 */
object AppIcons {
    private val White = SolidColor(Color.White)

    /** Резкая многолучевая звезда-вспышка для вкладки «Волна». */
    val WaveStarburst: ImageVector by lazy {
        ImageVector.Builder(
            name = "WaveStarburst",
            defaultWidth = 24.dp,
            defaultHeight = 24.dp,
            viewportWidth = 24f,
            viewportHeight = 24f,
        ).apply {
            path(
                fill = White,
                pathFillType = PathFillType.NonZero,
            ) {
                moveTo(12.2f, 1.8f)
                lineTo(13.6f, 8.1f)
                lineTo(19.1f, 3.8f)
                lineTo(15.6f, 9.7f)
                lineTo(22.2f, 10.6f)
                lineTo(16.1f, 12.9f)
                lineTo(20.6f, 18.6f)
                lineTo(14.1f, 15.1f)
                lineTo(13.1f, 22.0f)
                lineTo(10.8f, 15.6f)
                lineTo(4.9f, 20.1f)
                lineTo(8.3f, 13.9f)
                lineTo(1.8f, 12.5f)
                lineTo(8.1f, 10.6f)
                lineTo(3.9f, 4.9f)
                lineTo(10.1f, 8.5f)
                close()
            }
        }.build()
    }

    /** Контурная нота с вертикальным баром для вкладки «Главная». */
    val HomeNoteOutlined: ImageVector by lazy {
        ImageVector.Builder(
            name = "HomeNoteOutlined",
            defaultWidth = 24.dp,
            defaultHeight = 24.dp,
            viewportWidth = 24f,
            viewportHeight = 24f,
        ).apply {
            // Головка ноты
            path(
                stroke = White,
                strokeLineWidth = 1.9f,
                strokeLineCap = StrokeCap.Round,
                strokeLineJoin = StrokeJoin.Round,
            ) {
                moveTo(11.6f, 16.9f)
                arcTo(3.1f, 3.1f, 0f, true, true, 5.4f, 16.9f)
                arcTo(3.1f, 3.1f, 0f, true, true, 11.6f, 16.9f)
                close()
            }
            // Стержень ноты
            path(
                stroke = White,
                strokeLineWidth = 1.9f,
                strokeLineCap = StrokeCap.Round,
                strokeLineJoin = StrokeJoin.Round,
            ) {
                moveTo(11.6f, 16.9f)
                verticalLineTo(4.6f)
            }
            // Вертикальный бар справа (стилизованный эквалайзер/нотный блок)
            path(
                stroke = White,
                strokeLineWidth = 1.9f,
                strokeLineCap = StrokeCap.Round,
                strokeLineJoin = StrokeJoin.Round,
            ) {
                moveTo(15.2f, 6.2f)
                horizontalLineTo(18.0f)
                verticalLineTo(19.2f)
                horizontalLineTo(15.2f)
                close()
            }
        }.build()
    }

    /** Залитая нота с вертикальным баром для активной вкладки «Главная». */
    val HomeNoteFilled: ImageVector by lazy {
        ImageVector.Builder(
            name = "HomeNoteFilled",
            defaultWidth = 24.dp,
            defaultHeight = 24.dp,
            viewportWidth = 24f,
            viewportHeight = 24f,
        ).apply {
            // Головка ноты
            path(
                fill = White,
                stroke = White,
                strokeLineWidth = 1.2f,
                strokeLineJoin = StrokeJoin.Round,
            ) {
                moveTo(11.6f, 16.9f)
                arcTo(3.2f, 3.2f, 0f, true, true, 5.2f, 16.9f)
                arcTo(3.2f, 3.2f, 0f, true, true, 11.6f, 16.9f)
                close()
            }
            // Стержень
            path(
                stroke = White,
                strokeLineWidth = 2.2f,
                strokeLineCap = StrokeCap.Round,
            ) {
                moveTo(11.3f, 16.6f)
                verticalLineTo(4.6f)
            }
            // Залитый бар справа
            path(fill = White) {
                moveTo(14.8f, 5.5f)
                lineTo(18.6f, 5.5f)
                lineTo(18.6f, 20.0f)
                lineTo(14.8f, 20.0f)
                close()
            }
        }.build()
    }

    /** Контурная геометрическая лупа для вкладки «Поиск». */
    val SearchLensOutlined: ImageVector by lazy {
        ImageVector.Builder(
            name = "SearchLensOutlined",
            defaultWidth = 24.dp,
            defaultHeight = 24.dp,
            viewportWidth = 24f,
            viewportHeight = 24f,
        ).apply {
            path(
                stroke = White,
                strokeLineWidth = 1.9f,
                strokeLineCap = StrokeCap.Round,
                strokeLineJoin = StrokeJoin.Round,
            ) {
                moveTo(17.5f, 10.6f)
                arcTo(6.9f, 6.9f, 0f, true, true, 3.7f, 10.6f)
                arcTo(6.9f, 6.9f, 0f, true, true, 17.5f, 10.6f)
                close()
            }
            path(
                stroke = White,
                strokeLineWidth = 1.9f,
                strokeLineCap = StrokeCap.Round,
            ) {
                moveTo(15.8f, 15.8f)
                lineTo(20.4f, 20.4f)
            }
        }.build()
    }

    /** Усиленная лупа для активной вкладки «Поиск». */
    val SearchLensFilled: ImageVector by lazy {
        ImageVector.Builder(
            name = "SearchLensFilled",
            defaultWidth = 24.dp,
            defaultHeight = 24.dp,
            viewportWidth = 24f,
            viewportHeight = 24f,
        ).apply {
            path(
                stroke = White,
                strokeLineWidth = 2.6f,
                strokeLineCap = StrokeCap.Round,
                strokeLineJoin = StrokeJoin.Round,
            ) {
                moveTo(17.5f, 10.6f)
                arcTo(6.9f, 6.9f, 0f, true, true, 3.7f, 10.6f)
                arcTo(6.9f, 6.9f, 0f, true, true, 17.5f, 10.6f)
                close()
            }
            path(
                stroke = White,
                strokeLineWidth = 2.6f,
                strokeLineCap = StrokeCap.Round,
            ) {
                moveTo(15.8f, 15.8f)
                lineTo(20.4f, 20.4f)
            }
        }.build()
    }

    /** Контурное сердце в чаше для вкладки «Коллекция». */
    val CollectionHeartTrayOutlined: ImageVector by lazy {
        ImageVector.Builder(
            name = "CollectionHeartTrayOutlined",
            defaultWidth = 24.dp,
            defaultHeight = 24.dp,
            viewportWidth = 24f,
            viewportHeight = 24f,
        ).apply {
            // Сердце
            path(
                stroke = White,
                strokeLineWidth = 1.85f,
                strokeLineCap = StrokeCap.Round,
                strokeLineJoin = StrokeJoin.Round,
            ) {
                moveTo(12.0f, 15.8f)
                curveTo(12.0f, 15.8f, 6.6f, 12.1f, 6.6f, 8.2f)
                curveTo(6.6f, 6.1f, 8.2f, 4.7f, 10.0f, 4.7f)
                curveTo(11.0f, 4.7f, 11.6f, 5.2f, 12.0f, 5.9f)
                curveTo(12.4f, 5.2f, 13.0f, 4.7f, 14.0f, 4.7f)
                curveTo(15.8f, 4.7f, 17.4f, 6.1f, 17.4f, 8.2f)
                curveTo(17.4f, 12.1f, 12.0f, 15.8f, 12.0f, 15.8f)
                close()
            }
            // Чаша снизу
            path(
                stroke = White,
                strokeLineWidth = 1.85f,
                strokeLineCap = StrokeCap.Round,
                strokeLineJoin = StrokeJoin.Round,
            ) {
                moveTo(4.0f, 13.2f)
                curveTo(4.2f, 17.4f, 7.6f, 20.1f, 12.0f, 20.1f)
                curveTo(16.4f, 20.1f, 19.8f, 17.4f, 20.0f, 13.2f)
            }
        }.build()
    }

    /** Залитое сердце в чаше для активной вкладки «Коллекция». */
    val CollectionHeartTrayFilled: ImageVector by lazy {
        ImageVector.Builder(
            name = "CollectionHeartTrayFilled",
            defaultWidth = 24.dp,
            defaultHeight = 24.dp,
            viewportWidth = 24f,
            viewportHeight = 24f,
        ).apply {
            path(fill = White) {
                moveTo(12.0f, 16.0f)
                curveTo(12.0f, 16.0f, 6.3f, 12.1f, 6.3f, 8.1f)
                curveTo(6.3f, 5.9f, 8.0f, 4.4f, 9.9f, 4.4f)
                curveTo(11.0f, 4.4f, 11.6f, 5.0f, 12.0f, 5.8f)
                curveTo(12.4f, 5.0f, 13.0f, 4.4f, 14.1f, 4.4f)
                curveTo(16.0f, 4.4f, 17.7f, 5.9f, 17.7f, 8.1f)
                curveTo(17.7f, 12.1f, 12.0f, 16.0f, 12.0f, 16.0f)
                close()
            }
            path(
                stroke = White,
                strokeLineWidth = 2.2f,
                strokeLineCap = StrokeCap.Round,
                strokeLineJoin = StrokeJoin.Round,
            ) {
                moveTo(4.0f, 13.2f)
                curveTo(4.2f, 17.4f, 7.6f, 20.1f, 12.0f, 20.1f)
                curveTo(16.4f, 20.1f, 19.8f, 17.4f, 20.0f, 13.2f)
            }
        }.build()
    }

    /** Контурное перечёркнутое сердце для дизлайка. */
    val HeartDislikeOutlined: ImageVector by lazy {
        ImageVector.Builder(
            name = "HeartDislikeOutlined",
            defaultWidth = 24.dp,
            defaultHeight = 24.dp,
            viewportWidth = 24f,
            viewportHeight = 24f,
        ).apply {
            path(
                stroke = White,
                strokeLineWidth = 1.9f,
                strokeLineCap = StrokeCap.Round,
                strokeLineJoin = StrokeJoin.Round,
            ) {
                moveTo(12.0f, 19.8f)
                curveTo(12.0f, 19.8f, 4.2f, 14.7f, 4.2f, 9.0f)
                curveTo(4.2f, 6.2f, 6.3f, 4.3f, 8.8f, 4.3f)
                curveTo(10.3f, 4.3f, 11.4f, 5.1f, 12.0f, 6.2f)
                curveTo(12.6f, 5.1f, 13.7f, 4.3f, 15.2f, 4.3f)
                curveTo(17.7f, 4.3f, 19.8f, 6.2f, 19.8f, 9.0f)
                curveTo(19.8f, 14.7f, 12.0f, 19.8f, 12.0f, 19.8f)
                close()
            }
            path(
                stroke = White,
                strokeLineWidth = 2.0f,
                strokeLineCap = StrokeCap.Round,
            ) {
                moveTo(3.8f, 3.8f)
                lineTo(20.2f, 20.2f)
            }
        }.build()
    }

    /** Залитое перечёркнутое сердце для активного дизлайка. */
    val HeartDislikeFilled: ImageVector by lazy {
        ImageVector.Builder(
            name = "HeartDislikeFilled",
            defaultWidth = 24.dp,
            defaultHeight = 24.dp,
            viewportWidth = 24f,
            viewportHeight = 24f,
        ).apply {
            path(fill = White) {
                moveTo(12.0f, 20.0f)
                curveTo(12.0f, 20.0f, 4.0f, 14.8f, 4.0f, 9.0f)
                curveTo(4.0f, 6.1f, 6.2f, 4.1f, 8.8f, 4.1f)
                curveTo(10.3f, 4.1f, 11.4f, 4.9f, 12.0f, 6.0f)
                curveTo(12.6f, 4.9f, 13.7f, 4.1f, 15.2f, 4.1f)
                curveTo(17.8f, 4.1f, 20.0f, 6.1f, 20.0f, 9.0f)
                curveTo(20.0f, 14.8f, 12.0f, 20.0f, 12.0f, 20.0f)
                close()
            }
            path(
                stroke = White,
                strokeLineWidth = 2.3f,
                strokeLineCap = StrokeCap.Round,
            ) {
                moveTo(3.5f, 3.5f)
                lineTo(20.5f, 20.5f)
            }
        }.build()
    }

    /** Жест shaka (🤙) — отметка подменённого трека. */
    val Shaka: ImageVector by lazy {
        ImageVector.Builder(
            name = "Shaka",
            defaultWidth = 24.dp,
            defaultHeight = 24.dp,
            viewportWidth = 24f,
            viewportHeight = 24f,
        ).apply {
            path(
                stroke = White,
                strokeLineWidth = 1.8f,
                strokeLineCap = StrokeCap.Round,
                strokeLineJoin = StrokeJoin.Round,
            ) {
                moveTo(8.5f, 11.2f)
                lineTo(4.6f, 7.3f)
                curveTo(3.9f, 6.6f, 3.9f, 5.5f, 4.6f, 4.9f)
                curveTo(5.3f, 4.2f, 6.3f, 4.2f, 7.0f, 4.9f)
                lineTo(10.2f, 8.1f)
                curveTo(10.6f, 7.1f, 12.1f, 7.2f, 12.4f, 8.2f)
                curveTo(12.8f, 7.5f, 14.3f, 7.7f, 14.5f, 8.8f)
                curveTo(15.0f, 8.2f, 16.3f, 8.7f, 16.4f, 9.7f)
                lineTo(18.6f, 6.2f)
                curveTo(19.1f, 5.4f, 20.1f, 5.2f, 20.9f, 5.7f)
                curveTo(21.6f, 6.2f, 21.7f, 7.1f, 21.2f, 7.8f)
                lineTo(17.8f, 14.8f)
                curveTo(16.8f, 17.9f, 14.3f, 19.8f, 11.0f, 19.8f)
                curveTo(7.5f, 19.8f, 5.2f, 17.4f, 5.2f, 14.1f)
                curveTo(5.2f, 12.8f, 5.7f, 11.7f, 6.5f, 11.0f)
            }
            path(
                stroke = White,
                strokeLineWidth = 1.6f,
                strokeLineCap = StrokeCap.Round,
            ) {
                moveTo(10.2f, 11.4f)
                lineTo(10.2f, 13.6f)
                moveTo(12.5f, 11.2f)
                lineTo(12.5f, 13.4f)
                moveTo(14.8f, 11.5f)
                lineTo(14.8f, 13.6f)
            }
        }.build()
    }
}
