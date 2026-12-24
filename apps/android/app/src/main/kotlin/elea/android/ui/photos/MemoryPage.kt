package elea.android.ui.photos

import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.android.memories.LocalReminders
import elea.android.ui.MemoryRoute
import elea.store.Library
import elea.store.Scope
import elea.store.TimelineView
import java.time.LocalDate

/** What was taken in an earlier [year] on the [day] that is remembered. */
internal data class MemoryOf(
    val day: LocalDate,
    val year: Int,
)

/** The photos and videos of a memory, which stays the same after midnight. */
@Composable
internal fun MemoryPage(
    library: Library,
    route: MemoryRoute,
    onBack: () -> Unit,
) {
    val scope = Scope.entries.firstOrNull { it.key == route.scope } ?: Scope.ALL
    val memory = MemoryOf(LocalDate.parse(route.day), route.year)
    val photos = rememberPhotos(library, TimelineView.LIBRARY, scope, memory = memory)
    val state = rememberPhotosState()
    val reminders = LocalReminders.current
    LaunchedEffect(reminders, memory.day) { reminders.opened(memory.day) }
    val labels = rememberLabels()
    var picks by rememberSaveable { mutableStateOf(route.picks) }
    val all = state.grid.timeline
    LaunchedEffect(all, picks) {
        if (!picks || all == null) return@LaunchedEffect
        state.selection.replace((0 until all.size).mapTo(HashSet(), all::key))
        picks = false
    }
    val nothing: (@Composable (PaddingValues) -> Unit)? =
        if (photos.timeline?.size == 0) {
            { covered ->
                Statement(
                    R.drawable.lucide_rotate_ccw_clock,
                    R.string.memory_empty_title,
                    R.string.memory_empty_text,
                    state.empty,
                    covered,
                )
            }
        } else {
            null
        }
    PhotosPage(
        photos,
        labels.yearsAgo(memory.day.year - memory.year),
        state,
        onBack,
        header = {
            val timeline = photos.timeline?.takeIf { it.size > 0 }
            Text(
                timeline?.let { "${labels.days(it)} · ${labels.count(R.plurals.timeline_count, it.size)}" }.orEmpty(),
                Modifier
                    .windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Horizontal))
                    .padding(start = 20.dp, end = 20.dp, bottom = 12.dp),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                style = MaterialTheme.typography.bodyMedium,
            )
        },
        instead = nothing,
    )
}
