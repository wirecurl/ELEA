package elea.android.ui.household

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import elea.android.R
import elea.android.ui.Nav
import elea.android.ui.components.Choice
import elea.android.ui.components.ChoiceRows
import elea.android.ui.components.DayDialog
import elea.android.ui.components.EleaIcon
import elea.android.ui.components.FirstStep
import elea.android.ui.components.GroupRow
import elea.android.ui.components.IconAction
import elea.android.ui.components.Page
import elea.android.ui.components.Progress
import elea.android.ui.components.Readable
import elea.android.ui.components.RowGroup
import elea.android.ui.components.announced
import elea.android.ui.components.pageScroll
import elea.android.ui.photos.Labels
import elea.android.ui.photos.Messages
import elea.android.ui.photos.rememberLabels
import elea.store.ContributionRule
import elea.store.Household
import elea.store.Library
import elea.store.Problem
import java.time.LocalDate

/** The place of the rule that is edited, which is after the last for a new one. */
internal data class RuleQuestion(
    val index: Int,
)

/** By which rules the user's new photos go into the shared library on their own. */
@Composable
internal fun ContributionRulesPage(
    library: Library,
    nav: Nav,
) {
    val household = library.household
    val rules = viewModel { Asked(household::contributionRules) }
    val dealings = viewModel { Dealings<RuleQuestion>() }
    val status by library.status.collectAsStateWithLifecycle()
    val labels = rememberLabels()
    val list = rememberLazyListState()
    val messages = remember { SnackbarHostState() }
    // Again once the server is back.
    LaunchedEffect(rules, status.problem == null) { rules.load() }
    Outcomes(dealings, messages)

    val shown = rules.value
    Box(Modifier.fillMaxSize()) {
        val add = { dealings.ask(RuleQuestion(shown.orEmpty().size)) }
        Page(
            stringResource(R.string.rules_title),
            list.pageScroll(),
            onBack = nav::back,
            actions = {
                if (shown != null && shown.size < Household.MOST_RULES) {
                    IconAction(R.drawable.lucide_plus, stringResource(R.string.rules_add), onClick = add)
                }
            },
        ) { covered ->
            Rows(list, covered, isOffline = status.problem == Problem.OFFLINE) {
                item { Paragraph(stringResource(R.string.rules_text)) }
                if (shown == null) {
                    item { Waiting(rules) }
                } else if (shown.isEmpty()) {
                    item { Paragraph(stringResource(R.string.rules_none)) }
                    item { FirstStep(stringResource(R.string.rules_add), add) }
                } else {
                    item {
                        RowGroup {
                            shown.forEachIndexed { index, rule ->
                                GroupRow(
                                    kindText(rule.cameraOnly),
                                    icon = R.drawable.lucide_users,
                                    summary = sinceText(rule.startDate, labels),
                                ) { dealings.ask(RuleQuestion(index)) }
                            }
                        }
                    }
                    if (shown.size >= Household.MOST_RULES) item { Paragraph(stringResource(R.string.rules_limit)) }
                }
            }
        }
        Messages(library, messages, Modifier.align(Alignment.BottomCenter).safeDrawingPadding())
    }
    val index = dealings.question?.index
    if (index != null && shown != null) {
        RuleDialog(shown.getOrNull(index), dealings, labels) { rule ->
            val changed = shown.with(index, rule)
            dealings.send(Outcome.Done(R.string.rules_saved)) {
                household.setContributionRules(changed)
                rules.set(changed)
            }
        }
    }
}

/** These with [rule] at [index], which may be one after the last, or without the one there if that is null. */
internal fun List<ContributionRule>.with(
    index: Int,
    rule: ContributionRule?,
): List<ContributionRule> = take(index) + listOfNotNull(rule) + drop(index + 1)

@Composable
internal fun Paragraph(text: String) =
    Readable {
        Text(
            text,
            Modifier.fillMaxWidth().padding(horizontal = 28.dp),
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            style = MaterialTheme.typography.bodyMedium,
        )
    }

/** What stands for something that the server has not told yet, or why it does not. */
@Composable
internal fun Waiting(asked: Asked<*>) =
    Readable {
        Box(Modifier.fillMaxWidth().padding(horizontal = 28.dp, vertical = 16.dp), Alignment.Center) {
            asked.failure?.let { FailureText(it) } ?: Progress()
        }
    }

@Composable
private fun kindText(cameraOnly: Boolean) =
    stringResource(if (cameraOnly) R.string.rules_camera_only else R.string.rules_everything)

@Composable
private fun sinceText(
    day: LocalDate?,
    labels: Labels,
) = if (day == null) {
    stringResource(R.string.rules_since_always)
} else {
    stringResource(R.string.rules_since_day, labels.day(day))
}

/** Edits a [rule], or makes one if that is null. [onDone] gets what became of it: null when it is to go. */
@Composable
private fun RuleDialog(
    rule: ContributionRule?,
    dealings: Dealings<RuleQuestion>,
    labels: Labels,
    onDone: (ContributionRule?) -> Unit,
) {
    var cameraOnly by rememberSaveable { mutableStateOf(rule?.cameraOnly ?: true) }
    var fromDay by rememberSaveable { mutableStateOf(rule?.startDate != null) }
    var day by rememberSaveable { mutableStateOf(rule?.startDate) }
    // Nothing is wrong yet before the user is done.
    var tried by rememberSaveable { mutableStateOf(false) }
    val enabled = !dealings.busy
    ServerDialog(
        stringResource(if (rule == null) R.string.rules_add else R.string.rules_edit),
        stringResource(R.string.save),
        dealings,
        onConfirm = {
            tried = true
            if (!fromDay || day != null) onDone(ContributionRule(cameraOnly, day.takeIf { fromDay }))
        },
    ) {
        Row(
            Modifier
                .fillMaxWidth()
                .toggleable(cameraOnly, enabled, Role.Switch) { cameraOnly = it }
                .heightIn(min = 48.dp),
            Arrangement.spacedBy(16.dp),
            Alignment.CenterVertically,
        ) {
            Text(
                stringResource(R.string.rules_camera_only),
                Modifier.weight(1f),
                color = MaterialTheme.colorScheme.onSurface,
                style = MaterialTheme.typography.bodyLarge,
            )
            Switch(cameraOnly, onCheckedChange = null, enabled = enabled)
        }
        ChoiceRows(
            listOf(
                Choice(false, stringResource(R.string.rules_since_always)),
                Choice(true, stringResource(R.string.rules_since_pick)),
            ),
            fromDay,
            enabled = enabled,
        ) { fromDay = it }
        if (fromDay) {
            StartDay(day, labels, enabled) { day = it }
            if (tried && day == null) {
                Text(
                    stringResource(R.string.rules_day_missing),
                    Modifier.announced(),
                    color = MaterialTheme.colorScheme.error,
                )
            }
        }
        if (rule != null) {
            OutlinedButton({ onDone(null) }, Modifier.fillMaxWidth(), enabled) {
                Text(stringResource(R.string.rules_remove), color = MaterialTheme.colorScheme.error)
            }
        }
    }
}

@Composable
private fun StartDay(
    day: LocalDate?,
    labels: Labels,
    enabled: Boolean,
    onPick: (LocalDate) -> Unit,
) {
    var picking by rememberSaveable { mutableStateOf(false) }
    OutlinedButton({ picking = true }, Modifier.heightIn(min = 52.dp), enabled) {
        EleaIcon(R.drawable.lucide_calendar, null, size = 20.dp)
        Text(day?.let(labels::day) ?: stringResource(R.string.link_expiry_pick), Modifier.padding(start = 10.dp))
    }
    if (picking) {
        // Any day a photo can be from, and one to come, such as that of the wedding.
        val days = LocalDate.of(1900, 1, 1)..LocalDate.now().plusYears(20)
        DayDialog(day, days, onPick, onDismiss = { picking = false })
    }
}
