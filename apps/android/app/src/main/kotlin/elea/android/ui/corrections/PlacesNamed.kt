package elea.android.ui.corrections

import androidx.annotation.StringRes
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import elea.android.R
import elea.android.ui.people.plain
import elea.core.ApiException
import elea.store.Coordinates
import elea.store.KnownPlace
import elea.store.Library
import elea.store.PlaceSummary
import kotlinx.coroutines.delay
import kotlin.time.Duration.Companion.milliseconds

/** Why there are only places of the library. */
internal enum class PlacesProblem(
    @StringRes val text: Int,
) {
    OFFLINE(R.string.correct_location_offline),
    UNAVAILABLE(R.string.correct_location_search_failed),
}

/** What the server says to a name; both null until it did. */
internal class PlacesAnswer(
    val places: List<KnownPlace>? = null,
    val problem: PlacesProblem? = null,
)

/** The pause in typing after which the server is asked. */
private val Pause = 250.milliseconds

/** The places the server knows by a [name]; until it answers, what it said to the one before. */
@Composable
internal fun rememberPlacesNamed(
    library: Library,
    name: String,
): PlacesAnswer {
    val answer by produceState(PlacesAnswer(), library, name) {
        if (name.isEmpty()) {
            value = PlacesAnswer()
            return@produceState
        }
        delay(Pause)
        value =
            try {
                PlacesAnswer(library.placesNamed(name))
            } catch (e: ApiException) {
                val offline = e is ApiException.Unreachable
                PlacesAnswer(problem = if (offline) PlacesProblem.OFFLINE else PlacesProblem.UNAVAILABLE)
            }
    }
    return answer
}

/** More places of the library than this would keep those of the server out of sight. */
private const val MOST_KNOWN = 4

/** A place to choose, and whether something in the library is from there. */
internal data class PlaceFound(
    val place: KnownPlace,
    val isKnown: Boolean,
)

/** What there is to choose for a [name]: the places of the library, [known] without a server, and then those [named]. */
internal fun placesFound(
    known: List<PlaceSummary>,
    named: List<KnownPlace>,
    name: String,
): List<PlaceFound> {
    val sought = plain(name)
    val ours =
        known
            .filter { summary ->
                val place = summary.place
                listOfNotNull(place.city, place.german?.city).any { plain(it).startsWith(sought) }
            }.sortedByDescending { it.count }
            .take(MOST_KNOWN)
            .map { KnownPlace(it.id, it.place, Coordinates(it.latitude, it.longitude)) }
    val ids = ours.map { it.id }.toSet()
    return ours.map { PlaceFound(it, isKnown = true) } +
        named.filter { it.id !in ids }.map { PlaceFound(it, isKnown = false) }
}
