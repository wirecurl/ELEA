package elea.android.ui.theme

import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Shapes
import androidx.compose.material3.Typography
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.Hyphens
import androidx.compose.ui.text.style.LineBreak
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import elea.android.R

private val FiraSans =
    FontFamily(
        Font(R.font.fira_sans_regular, FontWeight.Normal),
        Font(R.font.fira_sans_medium, FontWeight.Medium),
        Font(R.font.fira_sans_semibold, FontWeight.SemiBold),
        Font(R.font.fira_sans_bold, FontWeight.Bold),
    )

private fun style(
    size: Int,
    line: Int,
    weight: FontWeight = FontWeight.Normal,
    tracking: Double = 0.0,
) = TextStyle(
    fontFamily = FiraSans,
    fontSize = size.sp,
    lineHeight = line.sp,
    fontWeight = weight,
    letterSpacing = tracking.em,
)

/** The web app's display, title and headline, and its text sizes below them. */
internal val EleaTypography =
    Typography(
        displayLarge = style(40, 44, FontWeight.Bold, -0.025),
        displayMedium = style(40, 44, FontWeight.Bold, -0.025),
        displaySmall = style(40, 44, FontWeight.Bold, -0.025),
        // The title of a page. Between the web's display and title, as a phone holds it closer than a desk does.
        headlineLarge =
            style(34, 40, FontWeight.Bold, -0.02).copy(hyphens = Hyphens.Auto, lineBreak = LineBreak.Heading),
        headlineMedium = style(28, 34, FontWeight.Bold, -0.02),
        headlineSmall = style(20, 26, FontWeight.SemiBold, -0.015),
        titleLarge = style(20, 26, FontWeight.SemiBold, -0.015),
        titleMedium = style(16, 22, FontWeight.Medium).copy(hyphens = Hyphens.Auto),
        titleSmall = style(14, 20, FontWeight.Medium),
        bodyLarge = style(16, 24),
        bodyMedium = style(14, 20),
        bodySmall = style(12, 16),
        labelLarge = style(14, 20, FontWeight.Medium),
        labelMedium = style(12, 16, FontWeight.Medium),
        labelSmall = style(12, 16, FontWeight.Medium),
    )

internal val EleaShapes =
    Shapes(
        extraSmall = RoundedCornerShape(6.dp),
        small = RoundedCornerShape(8.dp),
        medium = RoundedCornerShape(12.dp),
        large = RoundedCornerShape(16.dp),
        extraLarge = RoundedCornerShape(24.dp),
    )
