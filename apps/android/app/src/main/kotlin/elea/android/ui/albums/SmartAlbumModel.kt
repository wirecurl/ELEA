package elea.android.ui.albums

import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import elea.android.ui.components.nameOf
import elea.android.ui.components.nameProblem
import elea.core.ApiException
import elea.store.AlbumCriteria
import kotlinx.coroutines.launch
import java.time.LocalDate

/** The criteria of a smart album as a user changes them, until [save] has given them to the server. */
internal class SmartAlbumModel(
    /** Those it begins with, and what this app does not know of them. */
    val initial: AlbumCriteria,
    /** Whether it needs a name, as a new one does. */
    val isNew: Boolean,
    today: LocalDate,
    /** Answers with the id of the album; the last argument says whether the user accepts what others see from then on. */
    private val save: suspend (name: String, AlbumCriteria, acceptsFuturePhotos: Boolean) -> String,
) : ViewModel() {
    val name = TextFieldState()

    /** All but the time. */
    var rule by mutableStateOf(initial.rule)
    var time by mutableStateOf(TimeDraft.of(initial.rule.time, today))

    /** Nothing is wrong yet before the user is done. */
    var hasTried by mutableStateOf(false)
        private set

    /** Whether the server has yet to answer, or has taken it, after which the page goes. */
    var busy by mutableStateOf(false)
        private set
    var failure by mutableStateOf<ApiException?>(null)
        private set

    /** Whether the user is asked if others may see whatever the criteria match. */
    var asks by mutableStateOf(false)
        private set

    /** The album once the server has it. */
    var saved by mutableStateOf<String?>(null)
        private set

    /** What was entered; null while the time is wrong or no criterion is set. */
    val criteria: AlbumCriteria?
        get() = if (time.problem == null) initial.with(rule.copy(time = time.time)).takeIf { it.isSet } else null

    val nameProblem: Int? get() = if (isNew) nameProblem(nameOf(name.text)) else null

    fun submit(acceptsFuturePhotos: Boolean = false) {
        hasTried = true
        asks = false
        val criteria = criteria
        if (busy || criteria == null || nameProblem != null) return
        busy = true
        failure = null
        viewModelScope.launch {
            try {
                saved = save(nameOf(name.text), criteria, acceptsFuturePhotos)
            } catch (e: ApiException) {
                if (e.isAbout("future_photos_not_accepted")) asks = true else failure = e
                busy = false
            }
        }
    }

    fun dismiss() {
        asks = false
    }
}
