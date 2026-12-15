package vitapmate.themes.emeraldsovereign

import androidx.compose.foundation.layout.Spacer
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import vitapmate.ui.system.AtmosphereRenderer
import vitapmate.ui.system.LocalDesign

/**
 * Throne-room backlight: one emerald glow high behind the header, a wash of green
 * smoke falling away down the page, and a single hairline of gold where the light
 * catches. Static — nothing moves, nothing redraws — and it reads the active scheme,
 * so mixing this atmosphere with another palette still matches. The glow stays
 * behind chrome, never behind body text, so readability is untouched.
 */
object ThroneRoomAtmosphere : AtmosphereRenderer {
    override val id = THRONE_ROOM_ATMOSPHERE_ID
    override val label = "Throne Room"
    override val params = SovereignParams

    @Composable
    override fun Overlay(modifier: Modifier, intensity: Float) {
        val scheme = MaterialTheme.colorScheme
        val dark = scheme.surface.luminance() < 0.5f
        val glow = LocalDesign.current.param(PARAM_GLOW, DEFAULT_GLOW)
        val level = (intensity.coerceIn(0f, 1f) * glow).coerceIn(0f, 1f)
        if (level <= 0.01f) return

        val emerald = scheme.primary
        val gold = scheme.tertiary
        val glowAlpha = (if (dark) 0.20f else 0.10f) * level
        val smokeAlpha = (if (dark) 0.12f else 0.06f) * level
        val hairlineAlpha = (if (dark) 0.35f else 0.25f) * level

        Spacer(
            modifier.drawWithCache {
                val glowCenter = Offset(size.width * 0.5f, -size.height * 0.12f)
                val glowRadius = size.width * 0.95f
                val smoke = Brush.verticalGradient(
                    colors = listOf(
                        emerald.copy(alpha = smokeAlpha),
                        Color.Transparent,
                    ),
                    startY = 0f,
                    endY = size.height * 0.55f,
                )
                onDrawBehind {
                    drawRect(brush = smoke)
                    drawCircle(
                        brush = Brush.radialGradient(
                            colors = listOf(
                                emerald.copy(alpha = glowAlpha),
                                Color.Transparent,
                            ),
                            center = glowCenter,
                            radius = glowRadius,
                        ),
                        radius = glowRadius,
                        center = glowCenter,
                    )
                    // The one gold hairline: where the backlight catches the stone.
                    val y = size.height * 0.16f
                    drawLine(
                        brush = Brush.horizontalGradient(
                            colors = listOf(
                                Color.Transparent,
                                gold.copy(alpha = hairlineAlpha),
                                Color.Transparent,
                            ),
                        ),
                        start = Offset(size.width * 0.08f, y),
                        end = Offset(size.width * 0.92f, y),
                        strokeWidth = 1f,
                    )
                }
            },
        )
    }
}
