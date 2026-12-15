package vitapmate.themes.emeraldsovereign

import androidx.compose.material3.ColorScheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.ui.graphics.Color
import vitapmate.ui.AppPalette
import vitapmate.ui.Tone
import vitapmate.ui.system.DesignConfig
import vitapmate.ui.system.DesignPreset
import vitapmate.ui.system.EXPRESSIVE_ID
import vitapmate.ui.system.FONT_SERIF
import vitapmate.ui.system.MOTION_GENTLE
import vitapmate.ui.system.PreviewKind
import vitapmate.ui.system.ThemePack
import vitapmate.ui.system.ThemePalette
import vitapmate.ui.system.ThemeParam

internal const val EMERALD_SOVEREIGN_PACK_ID = "emerald_sovereign"
internal const val THRONE_ROOM_ATMOSPHERE_ID = "throne_room"
internal const val EMERALD_STEEL_PALETTE_ID = "emerald_steel"

internal const val PARAM_GLOW = "sovereign.glow"

internal const val DEFAULT_GLOW = 0.65f

internal val SovereignParams = listOf(
    ThemeParam(key = PARAM_GLOW, label = "Throne-room glow", default = DEFAULT_GLOW, min = 0f, max = 1f),
)

// Signature colours: deep emerald cloth, dull cold steel, and a ration of antique gold
// on near-black stone. The ratio is the theme — green everywhere stops reading regal.
internal val CloakEmerald = Color(0xFF0E5A36)
internal val VividEmerald = Color(0xFF45C47E)
internal val AbyssStone = Color(0xFF0A0F0C)
internal val MaskSteel = Color(0xFF9FA9B2)
internal val AntiqueGold = Color(0xFFC9A227)
internal val BoneSilver = Color(0xFFE8E6DA)
internal val HallStone = Color(0xFFF2F0E6)

/**
 * Emerald Sovereign theme pack: a throne room at night — emerald cloak green and
 * forged steel on near-black stone, antique gold kept to a hairline — and a pale
 * stone hall by day. Palette and atmosphere only; surfaces, controls and the nav
 * bar stay Material 3, so attendance colours keep their usual meaning.
 */
object EmeraldSovereignPack : ThemePack {
    override val id = EMERALD_SOVEREIGN_PACK_ID

    override val preset = DesignPreset(
        id = EMERALD_SOVEREIGN_PACK_ID,
        label = "Emerald Sovereign",
        tagline = "Emerald cloak, forged steel & throne-room gold",
        badge = "Throne",
        config = DesignConfig(
            presetId = EMERALD_SOVEREIGN_PACK_ID,
            surfaceId = EXPRESSIVE_ID,
            controlsId = EXPRESSIVE_ID,
            navBarId = EXPRESSIVE_ID,
            atmosphereId = THRONE_ROOM_ATMOSPHERE_ID,
            paletteId = EMERALD_STEEL_PALETTE_ID,
            fontId = FONT_SERIF,
            motionId = MOTION_GENTLE,
            cornerScale = 0.75f,
            borderScale = 1.1f,
            shadowScale = 1f,
            atmosphereIntensity = 0.7f,
            params = mapOf(PARAM_GLOW to DEFAULT_GLOW),
        ),
        previewPrimary = VividEmerald,
        previewSurface = AbyssStone,
        previewAccent = AntiqueGold,
        previewKind = PreviewKind.Flat,
    )

    override val atmospheres = listOf(ThroneRoomAtmosphere)
    override val palettes = listOf(EmeraldSteelPalette)
}

val EmeraldSteelPalette = ThemePalette(
    id = EMERALD_STEEL_PALETTE_ID,
    label = "Emerald & Steel",
    primarySwatch = CloakEmerald,
    accentSwatch = AntiqueGold,
    surfaceSwatch = AbyssStone,
    resolve = ::emeraldSteelColorScheme,
)

private fun emeraldSteelColorScheme(dark: Boolean, pureBlack: Boolean): Pair<ColorScheme, AppPalette> {
    val scheme = if (!dark) {
        lightColorScheme(
            primary = CloakEmerald,
            onPrimary = Color.White,
            primaryContainer = Color(0xFFCDEBD8),
            onPrimaryContainer = Color(0xFF07301D),
            inversePrimary = Color(0xFF7BDCA8),
            secondary = Color(0xFF4A5A52),
            onSecondary = Color.White,
            secondaryContainer = Color(0xFFDCE5DC),
            onSecondaryContainer = Color(0xFF1C2A20),
            tertiary = Color(0xFF8A6D1F),
            onTertiary = Color.White,
            tertiaryContainer = Color(0xFFF2E3B3),
            onTertiaryContainer = Color(0xFF3A2E08),
            background = HallStone,
            onBackground = Color(0xFF161D17),
            surface = HallStone,
            onSurface = Color(0xFF161D17),
            surfaceVariant = Color(0xFFDCE3D8),
            onSurfaceVariant = Color(0xFF424B42),
            surfaceTint = CloakEmerald,
            inverseSurface = Color(0xFF1A241C),
            inverseOnSurface = Color(0xFFEEF2E8),
            error = Color(0xFFB3261E),
            onError = Color.White,
            errorContainer = Color(0xFFF9DEDC),
            onErrorContainer = Color(0xFF410E0B),
            outline = Color(0xFF6E7A6C),
            outlineVariant = Color(0xFFC4CCBC),
            scrim = Color.Black,
            surfaceBright = Color(0xFFFBFAF2),
            surfaceDim = Color(0xFFE4E1D0),
            surfaceContainerLowest = Color.White,
            surfaceContainerLow = Color(0xFFF7F5EC),
            surfaceContainer = Color(0xFFEAE8DA),
            surfaceContainerHigh = Color(0xFFE2E0CF),
            surfaceContainerHighest = Color(0xFFD8D6C2),
        )
    } else {
        val bg = if (pureBlack) Color.Black else AbyssStone
        val lowest = if (pureBlack) Color.Black else Color(0xFF060906)
        val low = if (pureBlack) Color(0xFF0C120E) else Color(0xFF101712)
        val mid = if (pureBlack) Color(0xFF111A13) else Color(0xFF141E16)
        val high = if (pureBlack) Color(0xFF16221A) else Color(0xFF1A261D)
        val highest = if (pureBlack) Color(0xFF1D2C21) else Color(0xFF223026)
        darkColorScheme(
            primary = VividEmerald,
            onPrimary = Color(0xFF052E1B),
            primaryContainer = CloakEmerald,
            onPrimaryContainer = Color(0xFFB9F0D2),
            inversePrimary = CloakEmerald,
            secondary = MaskSteel,
            onSecondary = Color(0xFF1C2329),
            secondaryContainer = Color(0xFF243028),
            onSecondaryContainer = Color(0xFFDCE5DC),
            tertiary = AntiqueGold,
            onTertiary = Color(0xFF33270A),
            tertiaryContainer = Color(0xFF4A3A12),
            onTertiaryContainer = Color(0xFFF2D98C),
            background = bg,
            onBackground = BoneSilver,
            surface = bg,
            onSurface = BoneSilver,
            surfaceVariant = Color(0xFF1E2A20),
            onSurfaceVariant = Color(0xFFB8BDB2),
            surfaceTint = VividEmerald,
            inverseSurface = BoneSilver,
            inverseOnSurface = Color(0xFF142018),
            error = Color(0xFFFFB4AB),
            onError = Color(0xFF690005),
            errorContainer = Color(0xFF93000A),
            onErrorContainer = Color(0xFFFFDAD6),
            outline = Color(0xFF7E8A7F),
            outlineVariant = Color(0xFF2A352C),
            scrim = Color.Black,
            surfaceBright = Color(0xFF28382C),
            surfaceDim = bg,
            surfaceContainerLowest = lowest,
            surfaceContainerLow = low,
            surfaceContainer = mid,
            surfaceContainerHigh = high,
            surfaceContainerHighest = highest,
        )
    }
    val accent = Tone(
        base = scheme.primary,
        subtle = if (dark) Color(0xFF123524) else Color(0xFFDDF0E4),
        onSubtle = scheme.onPrimaryContainer,
    )
    return scheme to AppPalette.fromSeed(scheme, dark, accent, CloakEmerald)
}
