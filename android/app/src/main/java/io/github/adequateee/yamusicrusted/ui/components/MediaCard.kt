package io.github.adequateee.yamusicrusted.ui.components

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.adequateee.yamusicrusted.R
import uniffi.yamusic.CardDto

@Composable
fun MediaCard(
    card: CardDto,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    size: Dp = 148.dp,
) {
    val colors = MaterialTheme.colorScheme
    val shape = if (card.round) CircleShape else RoundedCornerShape(12.dp)
    val isVk = card.target.startsWith("vk:")

    Column(
        modifier = modifier
            .width(size)
            .clip(RoundedCornerShape(12.dp))
            .clickable(onClick = onClick),
        horizontalAlignment = if (card.round) Alignment.CenterHorizontally else Alignment.Start,
    ) {
        CoverArt(
            coverUrl = card.coverUrl,
            contentDescription = card.title,
            isVk = isVk,
            isArtist = card.round,
            placeholderIconSize = 40.dp,
            modifier = Modifier
                .size(size)
                .clip(shape),
        )

        Spacer(modifier = Modifier.height(8.dp))

        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = if (card.round) Arrangement.Center else Arrangement.Start,
        ) {
            Text(
                text = card.title,
                color = colors.onBackground,
                fontSize = 13.sp,
                fontWeight = FontWeight.Medium,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
                textAlign = if (card.round) TextAlign.Center else TextAlign.Start,
                lineHeight = 16.sp,
                modifier = Modifier.weight(1f, fill = false),
            )
            if (card.explicit) {
                Spacer(modifier = Modifier.width(4.dp))
                CompactBadge(
                    text = stringResource(R.string.player_explicit_badge),
                    backgroundColor = colors.surfaceVariant,
                    contentColor = colors.onSurfaceVariant,
                )
            }
        }

        if (card.subtitle.isNotBlank()) {
            Spacer(modifier = Modifier.height(2.dp))
            Text(
                text = card.subtitle,
                color = colors.onSurfaceVariant,
                fontSize = 12.sp,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                textAlign = if (card.round) TextAlign.Center else TextAlign.Start,
                modifier = Modifier.fillMaxWidth(),
            )
        }
    }
}
