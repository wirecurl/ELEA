package elea.android.ui.albums

import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.text.input.clearText
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import elea.core.ApiException
import elea.store.AlbumLink
import elea.store.NewAlbumLink
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import java.time.Instant
import java.time.ZonedDateTime

/** The links of an album as the server has them, asked for anew whenever the page shows. */
internal class AlbumLinksModel(
    private val load: suspend () -> List<AlbumLink>,
    private val revoke: suspend (link: String) -> Unit,
) : ViewModel() {
    /** Null until they are there; what came last stays while they are asked for again. */
    var links by mutableStateOf<List<AlbumLink>?>(null)
        private set
    var failure by mutableStateOf<ApiException?>(null)
        private set

    /** The link that is being revoked. */
    var revoking by mutableStateOf<String?>(null)
        private set

    private var loading: Job? = null

    fun refresh() {
        loading?.cancel()
        loading =
            viewModelScope.launch {
                failure = null
                try {
                    links = load()
                } catch (e: ApiException) {
                    failure = e
                }
            }
    }

    /** Revokes a link and says how that went; null when it went well. */
    fun revoke(
        link: AlbumLink,
        onDone: (ApiException?) -> Unit,
    ) {
        if (revoking != null) return
        revoking = link.id
        viewModelScope.launch {
            val failed =
                try {
                    revoke(link.id)
                    null
                } catch (e: ApiException) {
                    e
                }
            revoking = null
            if (failed == null || failed.isAbout("link_not_found")) links = links?.filter { it.id != link.id }
            onDone(failed)
            refresh()
        }
    }
}

/** Whether a link still works; one ends [soon][SOON] while it has today or the seven days after it left. */
internal enum class LinkState { WORKS, SOON, EXPIRED }

private const val SOON_DAYS = 7L

internal fun AlbumLink.stateAt(now: ZonedDateTime): LinkState {
    val end = expiresAt?.let { Instant.ofEpochMilli(it).atZone(now.zone) } ?: return LinkState.WORKS
    return when {
        end <= now -> LinkState.EXPIRED
        end.toLocalDate() <= now.toLocalDate().plusDays(SOON_DAYS) -> LinkState.SOON
        else -> LinkState.WORKS
    }
}

/** A new link, from the form to the address the server tells only once. */
internal class NewAlbumLinkModel(
    private val create: suspend (NewAlbumLink) -> String,
) : ViewModel() {
    /** Neither is ever saved with the state of the page, which the system keeps in a file. */
    val password = TextFieldState()
    var address by mutableStateOf<String?>(null)
        private set

    var busy by mutableStateOf(false)
        private set
    var failure by mutableStateOf<ApiException?>(null)
        private set

    fun create(link: NewAlbumLink) {
        if (busy) return
        busy = true
        failure = null
        viewModelScope.launch {
            try {
                address = create.invoke(link)
                password.clearText()
            } catch (e: ApiException) {
                failure = e
            }
            busy = false
        }
    }
}

internal fun ApiException.isAbout(code: String): Boolean = this is ApiException.Refused && this.code == code
