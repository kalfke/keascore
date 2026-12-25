package app.keascore.android.ui

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PathFillType
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.addPathNodes
import androidx.compose.ui.unit.dp

/** The same shapes as the web app (static/app.js). */
private val PATHS = mapOf(
    "soccer" to "M12 2a10 10 0 1 0 0 20 10 10 0 0 0 0-20m0 5 3.800 2.800-1.500 4.400H9.700L8.200 9.800zm-7.900 5.600 2-1.300 1.300 4-1.500 1.600a8 8 0 0 1-1.800-4.300m5.300 6.900.800-2.400h3.600l.8 2.400a8 8 0 0 1-5.200 0m8.500-1.600-1.500-1.600 1.300-4 2.200 1.300a8 8 0 0 1-2 4.300M18 6.700l-.7 2.500L13.200 6V4.100A8 8 0 0 1 18 6.700M10.800 4.100V6L6.700 9.200 6 6.700a8 8 0 0 1 4.800-2.600",
    "golf" to "M8 2v15.200c-2.300.3-4 1.200-4 2.300C4 20.900 7.100 22 11 22s7-1.100 7-2.500c0-1.200-2.200-2.200-5-2.400V22h-3V11l9-4.500z",
    "motorsport" to "M4 13a8 8 0 0 1 8-8h4l4 5v7a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2zm6-2-1 4h9v-4z",
    "football" to "M20.500 3.500C17 2 10.600 2.500 6.500 6.500s-4.500 10.500-3 14c3.500 1.500 9.900 1 14-3s4.500-10.500 3-14M8.300 17.100l-1.400-1.400 1.400-1.400-1-1 1.400-1.400 1 1 1.500-1.500-1-1 1.400-1.400 1 1 1.700-1.700 1.400 1.400-1.700 1.700 1 1-1.400 1.400-1-1-1.500 1.500 1 1-1.400 1.400-1-1z",
    "basketball" to "M11 2.100A10 10 0 0 0 5.700 4.300 10 10 0 0 1 8.900 11H11zm2 0V11h2.100a10 10 0 0 1 3.200-6.700A10 10 0 0 0 13 2.100M4.300 5.700A10 10 0 0 0 2.100 11h4.800a8 8 0 0 0-2.600-5.300m15.400 0a8 8 0 0 0-2.600 5.300h4.800a10 10 0 0 0-2.200-5.300M2.100 13a10 10 0 0 0 2.200 5.300A8 8 0 0 0 6.900 13zm6.800 0a10 10 0 0 1-3.200 6.700 10 10 0 0 0 5.300 2.200V13zm4.100 0v8.900a10 10 0 0 0 5.300-2.200 10 10 0 0 1-3.200-6.700zm4.100 0a8 8 0 0 0 2.600 5.300 10 10 0 0 0 2.200-5.300z",
    "baseball" to "M20.600 2.800a1.900 1.900 0 0 0-2.700.1L8.200 13.500 4.500 18l-.8-.2-1.700 1.700L4.500 22l1.700-1.700-.2-.8 4.500-3.700L21.100 6.100a2.300 2.300 0 0 0-.5-3.300M6 3a3.500 3.500 0 1 0 0 7 3.500 3.500 0 0 0 0-7",
    "hockey" to "M4 3l6.500 12H3v4h8.500a3 3 0 0 0 2.600-1.500L21 4l-2.600-1.300-6.200 10.800L6.600 1.700zM16 17h6v3h-6z",
    "tennis" to "M12 2a10 10 0 1 0 0 20 10 10 0 0 0 0-20M4 12c0-2 .8-3.900 2-5.300a7 7 0 0 1 0 10.600A8 8 0 0 1 4 12m8 8a8 8 0 0 1-4.500-1.400 9 9 0 0 0 0-13.200 8 8 0 0 1 9 0 9 9 0 0 0 0 13.200A8 8 0 0 1 12 20m6-2.700a7 7 0 0 1 0-10.600 8 8 0 0 1 0 10.600",
    "mma" to "M7 4h8a4 4 0 0 1 4 4v5a5 5 0 0 1-2 4v3H7v-4a4 4 0 0 1-2-3.500V9h7v2H7v1h7V7H5V6a2 2 0 0 1 2-2",
    "rugby" to "M20.500 3.500C17 2 10.600 2.500 6.500 6.500s-4.500 10.500-3 14c3.500 1.500 9.900 1 14-3s4.500-10.500 3-14m-5.600 11.400c-2.600 2.600-6.300 3.600-9 3.300-.2-2.700.700-6.500 3.300-9.100s6.300-3.500 9-3.300c.2 2.700-.700 6.500-3.300 9.100",
    "aussie" to "M12 2C7 2 3 6.500 3 12s4 10 9 10 9-4.500 9-10S17 2 12 2m1 14h-2v-2H9v-2h2v-1H9V9h2V7h2v2h2v2h-2v1h2v2h-2z",
    "cup" to "M19 5h-2V3H7v2H5a2 2 0 0 0-2 2v1a5 5 0 0 0 4.400 4.900A5 5 0 0 0 11 15.900V19H7v2h10v-2h-4v-3.100a5 5 0 0 0 3.600-3A5 5 0 0 0 21 8V7a2 2 0 0 0-2-2M5 8V7h2v3.800A3 3 0 0 1 5 8m14 0a3 3 0 0 1-2 2.800V7h2z",
)

private val icons = HashMap<String, ImageVector>()

/** The icon of a sport; a cup for one that this app does not know. */
fun sportIcon(id: String): ImageVector = icons.getOrPut(id) {
    ImageVector.Builder(id, 24.dp, 24.dp, 24f, 24f)
        .addPath(addPathNodes(PATHS[id] ?: PATHS["cup"]), PathFillType.EvenOdd, fill = SolidColor(Color.Black)).build()
}
