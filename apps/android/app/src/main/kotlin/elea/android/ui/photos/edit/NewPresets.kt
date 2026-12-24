package elea.android.ui.photos.edit

import android.content.res.Resources
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.retain.RetainObserver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.android.ui.components.Choice
import elea.android.ui.components.Dropdown
import elea.android.ui.components.announced
import elea.android.ui.components.nameOf
import elea.android.ui.components.nameProblem
import elea.core.ApiException
import elea.engine.Colour
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.receiveAsFlow
import kotlinx.coroutines.launch

private const val NOTHING = "{}"

/** Keeps light and colour as presets by what [create] does with a name, a group and adjustments. It outlasts a rotation. */
@Stable
internal class NewPresets(
    private val work: CoroutineScope = CoroutineScope(SupervisorJob() + Dispatchers.Main),
    private val create: suspend (name: String, group: String?, adjustments: String) -> Unit,
) : RetainObserver {
    /** Whether the user is asked about a new one. */
    var isOpen by mutableStateOf(false)
        private set

    var isSaving by mutableStateOf(false)
        private set

    /** Why the last one was not saved. */
    var failure: ApiException? by mutableStateOf(null)
        private set

    private val told = Channel<String>(Channel.UNLIMITED)

    /** The names of those that were. */
    val saved = told.receiveAsFlow()

    fun open() {
        failure = null
        isOpen = true
    }

    fun close() {
        if (!isSaving) isOpen = false
    }

    fun save(
        name: String,
        group: String?,
        adjustments: String,
    ) {
        if (isSaving) return
        isSaving = true
        failure = null
        work.launch {
            try {
                create(name, group, adjustments)
                told.trySend(name)
                isOpen = false
            } catch (e: ApiException) {
                failure = e
            } finally {
                isSaving = false
            }
        }
    }

    override fun onRetained() = Unit

    override fun onEnteredComposition() = Unit

    override fun onExitedComposition() = Unit

    override fun onRetired() = work.cancel()

    override fun onUnused() = work.cancel()
}

/** What a new preset is listed under. */
private enum class Place { NONE, NEW, GROUP }

/** Asks how to keep [adjustments] as one of the [presets]; [groups] are those there are. */
@Composable
internal fun PresetDialog(
    presets: NewPresets,
    adjustments: String,
    groups: List<String>,
) {
    val name = rememberTextFieldState()
    val newGroup = rememberTextFieldState()
    var place by rememberSaveable { mutableStateOf(Place.NONE) }
    var group by rememberSaveable { mutableStateOf("") }
    val reduced = remember(adjustments) { Colour.withoutExposure(adjustments) }
    // Without exposure and white balance there would be nothing left.
    val isAll = reduced == NOTHING
    var withAll by rememberSaveable { mutableStateOf(isAll) }
    // Nothing is wrong yet before the user is done.
    var isTried by rememberSaveable { mutableStateOf(false) }
    val busy = presets.isSaving
    val problems =
        listOf(nameProblem(nameOf(name.text)), nameProblem(nameOf(newGroup.text)).takeIf { place == Place.NEW })
    val submit = {
        isTried = true
        if (problems.all { it == null }) {
            val under =
                when (place) {
                    Place.NONE -> null
                    Place.NEW -> nameOf(newGroup.text)
                    Place.GROUP -> group
                }
            presets.save(nameOf(name.text), under, if (withAll) adjustments else reduced)
        }
    }
    val (nameWrong, groupWrong) = problems.map { problem -> problem.takeIf { isTried }?.let { stringResource(it) } }
    AlertDialog(
        onDismissRequest = presets::close,
        title = { Text(stringResource(R.string.preset_save_title)) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), Arrangement.spacedBy(12.dp)) {
                Text(stringResource(R.string.preset_save_description))
                NameField(name, stringResource(R.string.name), nameWrong, busy)
                Dropdown(
                    stringResource(R.string.preset_group),
                    listOf(Choice(Place.NONE to "", stringResource(R.string.preset_group_none))) +
                        groups.map { Choice(Place.GROUP to it, it) } +
                        Choice(Place.NEW to "", stringResource(R.string.preset_group_new)),
                    current = place to group,
                    enabled = !busy,
                ) { (chosen, of) ->
                    place = chosen
                    group = of
                }
                if (place == Place.NEW) {
                    NameField(newGroup, stringResource(R.string.preset_group_name), groupWrong, busy)
                }
                ExposureSwitch(withAll, enabled = !isAll && !busy) { withAll = it }
                presets.failure?.let {
                    Text(
                        it.presetText(LocalResources.current),
                        Modifier.announced(),
                        color = MaterialTheme.colorScheme.error,
                    )
                }
            }
        },
        confirmButton = { TextButton(submit, enabled = !busy) { Text(stringResource(R.string.save)) } },
        dismissButton = {
            TextButton(presets::close, enabled = !busy) { Text(stringResource(R.string.cancel)) }
        },
    )
}

@Composable
private fun NameField(
    typed: TextFieldState,
    label: String,
    problem: String?,
    busy: Boolean,
) = OutlinedTextField(
    typed,
    Modifier.fillMaxWidth(),
    label = { Text(label) },
    readOnly = busy,
    supportingText = problem?.let { { Text(it, Modifier.announced()) } },
    isError = problem != null,
    keyboardOptions = KeyboardOptions(KeyboardCapitalization.Sentences),
    lineLimits = TextFieldLineLimits.SingleLine,
    shape = MaterialTheme.shapes.large,
)

@Composable
private fun ExposureSwitch(
    isOn: Boolean,
    enabled: Boolean,
    onChange: (Boolean) -> Unit,
) = Row(
    Modifier.toggleable(isOn, enabled, Role.Switch, onValueChange = onChange),
    Arrangement.spacedBy(16.dp),
    Alignment.CenterVertically,
) {
    Column(Modifier.weight(1f)) {
        Text(
            stringResource(R.string.preset_with_exposure),
            color = MaterialTheme.colorScheme.onSurface,
            style = MaterialTheme.typography.bodyLarge,
        )
        Text(stringResource(R.string.preset_with_exposure_hint))
    }
    Switch(isOn, onCheckedChange = null, enabled = enabled)
}

private fun ApiException.presetText(resources: Resources): String =
    resources.getString(
        when {
            this is ApiException.Unreachable -> R.string.preset_offline
            this is ApiException.Refused && code == "too_many_presets" -> R.string.preset_too_many
            else -> R.string.problem_server_failed
        },
    )
