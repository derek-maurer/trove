package dev.trove.app

import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Typography
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.sp

val TroveInk = Color(0xFF211C16)
val TroveInk2 = Color(0xFF463E34)
val TroveMuted = Color(0xFF7D7264)
val TrovePaper = Color(0xFFF8F2E7)
val TrovePaper2 = Color(0xFFEFE8DB)
val TroveCard = Color(0xFFFFFDF8)
val TroveLine = Color(0xFFE3D8C7)
val TroveAmber = Color(0xFFE58A2B)
val TroveAmberDeep = Color(0xFFB86412)
val TroveAmberSoft = Color(0xFFFBE7CD)
val TroveAmberWash = Color(0xFFFDF1DF)
val TroveMoss = Color(0xFF3E7A5A)
val TroveMossSoft = Color(0xFFE2EFE5)
val TroveBlue = Color(0xFF3E6FB0)
val TroveBlueSoft = Color(0xFFE4ECF5)
val TroveViolet = Color(0xFF6E5BB8)
val TroveVioletSoft = Color(0xFFECE7F7)
val TroveRose = Color(0xFFB8555B)
val TroveRoseSoft = Color(0xFFF6E4E3)

private val TroveColors = lightColorScheme(
    primary = TroveInk,
    onPrimary = Color(0xFFFBF0DE),
    primaryContainer = TroveAmberSoft,
    onPrimaryContainer = Color(0xFF7A3E08),
    secondary = TroveMoss,
    onSecondary = Color.White,
    secondaryContainer = TroveMossSoft,
    onSecondaryContainer = Color(0xFF2C5D43),
    tertiary = TroveBlue,
    background = TrovePaper,
    onBackground = TroveInk,
    surface = TroveCard,
    onSurface = TroveInk,
    surfaceVariant = TrovePaper2,
    onSurfaceVariant = TroveInk2,
    outline = TroveLine,
    outlineVariant = TroveLine,
    error = TroveRose,
    onError = Color.White,
    errorContainer = TroveRoseSoft,
    onErrorContainer = Color(0xFF8E3B41),
    surfaceContainer = TroveCard,
    surfaceContainerLow = TroveCard,
    surfaceContainerHigh = TrovePaper2,
    surfaceContainerHighest = TrovePaper2,
)

private val TroveTypography = Typography(
    headlineLarge = TextStyle(
        fontFamily = FontFamily.Serif,
        fontWeight = FontWeight.Bold,
        fontSize = 34.sp,
        lineHeight = 38.sp,
        letterSpacing = (-0.5).sp,
    ),
    headlineMedium = TextStyle(
        fontFamily = FontFamily.Serif,
        fontWeight = FontWeight.Bold,
        fontSize = 28.sp,
        lineHeight = 32.sp,
        letterSpacing = (-0.3).sp,
    ),
    titleLarge = TextStyle(fontWeight = FontWeight.SemiBold, fontSize = 20.sp, lineHeight = 24.sp),
    titleMedium = TextStyle(fontWeight = FontWeight.SemiBold, fontSize = 16.sp, lineHeight = 22.sp),
    titleSmall = TextStyle(fontWeight = FontWeight.SemiBold, fontSize = 14.sp, lineHeight = 18.sp),
    bodyLarge = TextStyle(fontSize = 15.sp, lineHeight = 22.sp),
    bodyMedium = TextStyle(fontSize = 13.sp, lineHeight = 19.sp),
    bodySmall = TextStyle(fontSize = 12.sp, lineHeight = 17.sp),
    labelLarge = TextStyle(fontWeight = FontWeight.SemiBold, fontSize = 13.sp, lineHeight = 18.sp),
    labelMedium = TextStyle(fontWeight = FontWeight.SemiBold, fontSize = 11.sp, lineHeight = 15.sp),
    labelSmall = TextStyle(fontWeight = FontWeight.Medium, fontSize = 10.sp, lineHeight = 13.sp),
)

@Composable
fun TroveTheme(content: @Composable () -> Unit) {
    MaterialTheme(
        colorScheme = TroveColors,
        typography = TroveTypography,
        content = content,
    )
}
