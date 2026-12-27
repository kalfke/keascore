package app.keascore.android.ui

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp

/** The same colors as the web app (static/style.css). */
@Immutable
data class KeaColors(
    val page: Color,
    val head: Color,
    val headDim: Color,
    val card: Color,
    val card2: Color,
    val line: Color,
    val text: Color,
    val dim: Color,
    val accent: Color,
    val accentSoft: Color,
    val favorite: Color,
    val live: Color,
    val nav: Color,
    val navOn: Color,
    val chip: Color,
    val chipOn: Color,
    val chipOnText: Color,
    val dark: Boolean,
)

private val Light = KeaColors(
    page = Color(0xFFEDF1F6), head = Color(0xFF374DF5), headDim = Color(0xB8FFFFFF), card = Color.White,
    card2 = Color(0xFFF2F5F9), line = Color(0xFFE3E8EF), text = Color(0xFF222226), dim = Color(0xFF6C6D7A),
    accent = Color(0xFF374DF5), accentSoft = Color(0xFFE4E8FF), favorite = Color(0xFFFFF1C9), live = Color(0xFFD7263D), nav = Color.White,
    navOn = Color(0xFFE4E8FF), chip = Color.White, chipOn = Color(0xFF222226), chipOnText = Color.White, dark = false,
)

private val Dark = KeaColors(
    page = Color.Black, head = Color(0xFF262A31), headDim = Color(0xFFB6B9C1), card = Color(0xFF171C1F),
    card2 = Color(0xFF1F2529), line = Color(0xFF272D32), text = Color(0xFFEEF0F2), dim = Color(0xFF9A9EA6),
    accent = Color(0xFF7B87FF), accentSoft = Color(0xFF303658), favorite = Color(0xFF40361A), live = Color(0xFFFF5A6A), nav = Color(0xFF262A31),
    navOn = Color(0xFF14181B), chip = Color(0xFF262A31), chipOn = Color(0xFFECEEF0), chipOnText = Color(0xFF16191C), dark = true,
)

private val LocalKeaColors = staticCompositionLocalOf { Dark }

/** The line height follows the font size. The usual one is 24 sp for each text, also for a small one. */
private val Type = Typography().run { copy(bodyLarge = bodyLarge.copy(fontSize = 14.sp, lineHeight = 1.25.em, letterSpacing = 0.sp)) }

object Kea {
    val colors: KeaColors @Composable get() = LocalKeaColors.current
}

@Composable
fun KeaScoreTheme(content: @Composable () -> Unit) {
    val dark = isSystemInDarkTheme()
    val c = if (dark) Dark else Light
    val scheme = (if (dark) darkColorScheme() else lightColorScheme()).copy(
        primary = c.accent, onPrimary = Color.White, background = c.page, onBackground = c.text, surface = c.card,
        onSurface = c.text, surfaceVariant = c.card2, onSurfaceVariant = c.dim, surfaceContainer = c.card,
        outline = c.dim, outlineVariant = c.line, error = c.live,
    )
    CompositionLocalProvider(LocalKeaColors provides c) { MaterialTheme(scheme, typography = Type, content = content) }
}
