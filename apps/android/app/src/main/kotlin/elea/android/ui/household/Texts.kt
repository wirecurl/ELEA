package elea.android.ui.household

import android.content.res.Resources
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalResources
import androidx.lifecycle.compose.LocalLifecycleOwner
import elea.android.R
import elea.android.ui.components.announced
import elea.android.ui.photos.showEach
import elea.core.ApiException

/** Why the server did not do something about the household, and what to do about it. */
internal fun ApiException.text(resources: Resources): String =
    resources.getString(
        when (this) {
            is ApiException.Unreachable -> {
                R.string.household_offline
            }

            is ApiException.Refused -> {
                when (code) {
                    "shared_library_exists" -> R.string.household_exists
                    "shared_library_not_found", "not_a_member" -> R.string.household_no_member
                    "already_member" -> R.string.household_already_member
                    "already_invited" -> R.string.household_already_invited
                    "user_not_found" -> R.string.household_no_such_person
                    "library_invitation_not_found" -> R.string.household_no_invitation
                    "notice_not_found" -> R.string.household_no_notice
                    "album_not_found" -> R.string.links_album_unknown
                    "originals_unavailable" -> R.string.problem_originals_away
                    "album_forbidden" -> R.string.refused_album_forbidden
                    "album_member_not_found" -> R.string.sharing_no_such_member
                    "album_not_shareable" -> R.string.smart_blocked_text
                    "smart_album" -> R.string.sharing_smart
                    else -> R.string.problem_server_failed
                }
            }

            is ApiException.Unexpected -> {
                R.string.problem_server_failed
            }
        },
    )

@Composable
internal fun FailureText(failure: ApiException) =
    Text(
        failure.text(LocalResources.current),
        Modifier.announced(),
        color = MaterialTheme.colorScheme.error,
        style = MaterialTheme.typography.bodyMedium,
    )

/** Tells in [messages] what came of the requests of [dealings]. */
@Composable
internal fun Outcomes(
    dealings: Dealings<*>,
    messages: SnackbarHostState,
) {
    val resources = LocalResources.current
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    LaunchedEffect(dealings, messages, resources, lifecycle) {
        dealings.outcomes.showEach(lifecycle) {
            messages.showSnackbar(
                when (it) {
                    is Outcome.Done -> resources.getString(it.text, it.name)
                    is Outcome.Failed -> it.failure.text(resources)
                },
            )
        }
    }
}
