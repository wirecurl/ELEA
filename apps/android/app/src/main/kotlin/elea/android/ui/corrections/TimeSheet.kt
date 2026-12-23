package elea.android.ui.corrections

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.relocation.BringIntoViewRequester
import androidx.compose.foundation.relocation.bringIntoViewRequester
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TimeInput
import androidx.compose.material3.TimePicker
import androidx.compose.material3.rememberTimePickerState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.android.ui.components.Choice
import elea.android.ui.components.ChoiceRows
import elea.android.ui.components.ChoiceSheet
import elea.android.ui.components.DayDialog
import elea.android.ui.components.EleaIcon
import elea.android.ui.components.announced
import elea.android.ui.photos.Labels
import elea.store.EARLIEST_CAPTURE
import elea.store.Library
import elea.store.Moment
import java.time.LocalDate
import java.time.LocalTime

/** Corrects when photos were taken: one time for all, a shift that keeps their distances, or their time zone alone. */
@Composable
internal fun TimeSheet(
    question: CorrectionQuestion.Time,
    library: Library,
    edits: CorrectionEdits,
    labels: Labels,
) {
    val keys = question.keys
    LaunchedEffect(question, library) {
        if (question.moments == null) question.begin(library.moments(keys))
        // They may be gone meanwhile.
        if (question.moments.isNullOrEmpty()) edits.dismiss()
    }
    val moments = question.moments?.ifEmpty { null } ?: return
    val draft = question.draft ?: return
    val now = remember(question) { System.currentTimeMillis() }
    val isOne = keys.size == 1
    val metadata by rememberMetadata(library, keys.singleOrNull())
    // The server has it to the nanosecond; the phone, which knows it without a connection too, to the millisecond.
    val exact =
        moments.singleOrNull()?.let { moment ->
            metadata?.capture?.takeIf { it.moment.local == moment.local }?.local ?: moment.dateTime()
        }
    val correction = draft.correction(exact)
    val preview = correction?.let { previewOf(moments, it, now) }

    CorrectionSheet(
        stringResource(R.string.action_correct_time),
        if (isOne) {
            stringResource(R.string.correct_time_description)
        } else {
            labels.count(R.plurals.correct_time_description_many, moments.size)
        },
        edits,
        canSave = preview != null && !preview.isRefused && !preview.isUnchanged,
        onSave = { correction?.let { edits.correct(it, keys) } },
    ) {
        val change = { to: TimeDraft -> question.draft = to }
        val dated = moments.count { it != null }
        if (!isOne) Modes(draft, dated > 0, change)
        when (draft.mode) {
            TimeMode.SET -> SetFields(draft, now, labels, change)
            TimeMode.SHIFT -> ShiftFields(draft, labels, change)
            TimeMode.OFFSET -> OffsetField(draft.otherOffset, draft.day, null) { change(draft.copy(otherOffset = it)) }
        }
        if (draft.mode != TimeMode.SET && dated < moments.size) {
            Text(
                labels.count(R.plurals.correct_time_undated, moments.size - dated),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                style = MaterialTheme.typography.bodyMedium,
            )
        }
        if (preview != null && preview.isRefused) {
            Text(
                stringResource(R.string.correct_time_refused),
                Modifier.announced(),
                color = MaterialTheme.colorScheme.error,
            )
        } else if (preview != null && !preview.isUnchanged) {
            // Nobody should save what is still below the keyboard.
            val view = remember { BringIntoViewRequester() }
            LaunchedEffect(preview.outcomes) { view.bringIntoView() }
            val terms = listOf(R.string.correct_time_first, R.string.correct_time_last)
            BeforeAfter(
                preview.outcomes.mapIndexed { index, (before, after) ->
                    Becomes(
                        before?.let(labels::exactly) ?: stringResource(R.string.correct_time_none),
                        labels.exactly(after),
                        terms[index].takeIf { preview.outcomes.size > 1 },
                    )
                },
                Modifier.bringIntoViewRequester(view),
            )
        }
        val corrected = metadata?.captureCorrection
        if (isOne && corrected != null) {
            FileValue(timeInFile(corrected.original?.moment, labels))
            OtherButton(stringResource(R.string.correct_reset), !edits.busy) { edits.resetTime(keys) }
        } else if (!isOne) {
            OtherButton(stringResource(R.string.correct_time_reset_many), !edits.busy) { edits.resetTime(keys) }
        }
    }
}

@Composable
private fun Modes(
    draft: TimeDraft,
    hasDated: Boolean,
    onChange: (TimeDraft) -> Unit,
) {
    val choices =
        listOf(
            Triple(TimeMode.SHIFT, R.string.correct_time_shift, R.string.correct_time_shift_hint),
            Triple(TimeMode.SET, R.string.correct_time_set, R.string.correct_time_set_hint),
            Triple(TimeMode.OFFSET, R.string.correct_time_offset, R.string.correct_time_offset_hint),
        )
            // Without any time there is nothing to go from.
            .filter { (mode) -> hasDated || mode == TimeMode.SET }
            .map { (mode, label, hint) -> Choice(mode, stringResource(label), stringResource(hint)) }
    ChoiceRows(choices, draft.mode) { onChange(draft.copy(mode = it)) }
}

/** What the user is asked in a dialog of its own. */
private enum class Asks { DAY, TIME }

@Composable
private fun ColumnScope.SetFields(
    draft: TimeDraft,
    now: Long,
    labels: Labels,
    onChange: (TimeDraft) -> Unit,
) {
    var asks by rememberSaveable { mutableStateOf<Asks?>(null) }
    val day = draft.day
    FieldButton(
        stringResource(R.string.correct_time_day),
        day?.let(labels::day) ?: stringResource(R.string.correct_time_day_missing),
        R.drawable.lucide_calendar,
    ) { asks = Asks.DAY }
    Fields(
        1.6f to { modifier ->
            FieldButton(
                stringResource(R.string.correct_time_time),
                labels.time(draft.time),
                R.drawable.lucide_clock,
                // As much as a text field leaves for its label.
                modifier.padding(top = 8.dp),
            ) { asks = Asks.TIME }
        },
        1f to { modifier ->
            NumberField(stringResource(R.string.correct_time_seconds), draft.seconds, 59, labels, modifier) {
                onChange(draft.copy(seconds = it))
            }
        },
    )
    val unknown = stringResource(R.string.correct_time_zone_unknown)
    OffsetField(draft.offset, day, unknown) { onChange(draft.copy(offset = it)) }

    when (asks) {
        Asks.DAY -> {
            val last = remember(now) { Moment(now, null).dateTime().toLocalDate().plusDays(1) }
            DayDialog(day, EARLIEST_CAPTURE.toLocalDate()..last, { onChange(draft.copy(day = it)) }) { asks = null }
        }

        Asks.TIME -> {
            TimeDialog(draft.time, labels, { onChange(draft.copy(time = it)) }) { asks = null }
        }

        null -> {}
    }
}

/** Below this the clock face does not fit into a dialog, but fields for the numbers do. */
private val LowWindow = 560.dp

/** Asks for a time of day, on a clock face or typed. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun TimeDialog(
    time: LocalTime,
    labels: Labels,
    onPick: (LocalTime) -> Unit,
    onDismiss: () -> Unit,
) {
    val isLow = LocalWindowInfo.current.containerDpSize.height < LowWindow
    var types by rememberSaveable { mutableStateOf(isLow) }
    val state = rememberTimePickerState(time.hour, time.minute, labels.is24Hours)
    // Material's own dialog for it squeezes its buttons at large text; this one puts them below each other.
    AlertDialog(
        onDismissRequest = onDismiss,
        confirmButton = {
            TextButton(
                {
                    onPick(LocalTime.of(state.hour, state.minute))
                    onDismiss()
                },
            ) { Text(stringResource(R.string.done)) }
        },
        dismissButton = { TextButton(onDismiss) { Text(stringResource(R.string.cancel)) } },
        title = {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(stringResource(R.string.correct_time_time), Modifier.weight(1f))
                if (!isLow) {
                    IconButton({ types = !types }) {
                        if (types) {
                            EleaIcon(R.drawable.lucide_clock, stringResource(R.string.correct_time_dial))
                        } else {
                            EleaIcon(R.drawable.lucide_keyboard, stringResource(R.string.correct_time_type))
                        }
                    }
                }
            }
        },
        text = {
            Box(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()), Alignment.Center) {
                if (types) TimeInput(state) else TimePicker(state)
            }
        },
    )
}

@Composable
private fun ShiftFields(
    draft: TimeDraft,
    labels: Labels,
    onChange: (TimeDraft) -> Unit,
) = Column(verticalArrangement = Arrangement.spacedBy(16.dp)) {
    val directions = listOf(true to R.string.correct_time_later, false to R.string.correct_time_earlier)
    SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth()) {
        directions.forEachIndexed { index, (isLater, label) ->
            SegmentedButton(
                draft.isLater == isLater,
                { onChange(draft.copy(isLater = isLater)) },
                SegmentedButtonDefaults.itemShape(index, directions.size),
            ) { Text(stringResource(label)) }
        }
    }
    Fields(
        1f to { modifier ->
            NumberField(stringResource(R.string.correct_time_days), draft.days, MOST_DAYS, labels, modifier) {
                onChange(draft.copy(days = it))
            }
        },
        1f to { modifier ->
            NumberField(stringResource(R.string.correct_time_hours), draft.hours, 23, labels, modifier) {
                onChange(draft.copy(hours = it))
            }
        },
        1f to { modifier ->
            NumberField(stringResource(R.string.correct_time_minutes), draft.minutes, 59, labels, modifier) {
                onChange(draft.copy(minutes = it))
            }
        },
    )
}

/** The width a field needs for its label, before the user makes the text larger. */
private val FieldWidth = 96.dp

/** Fields beside each other with the [shares] of the width, or one below the other where large text leaves no room. */
@Composable
private fun Fields(vararg shares: Pair<Float, @Composable (Modifier) -> Unit>) =
    BoxWithConstraints {
        val gap = Arrangement.spacedBy(12.dp)
        val fits = (maxWidth - 12.dp * (shares.size - 1)) / shares.size >= FieldWidth * LocalDensity.current.fontScale
        if (fits) {
            Row(Modifier.fillMaxWidth(), gap) {
                shares.forEach { (share, field) -> field(Modifier.weight(share)) }
            }
        } else {
            Column(Modifier.fillMaxWidth(), gap) { shares.forEach { (_, field) -> field(Modifier.fillMaxWidth()) } }
        }
    }

@Composable
private fun NumberField(
    label: String,
    text: String,
    most: Int,
    labels: Labels,
    modifier: Modifier,
    onChange: (String) -> Unit,
) {
    val isWrong = numberIn(text, most) == null
    val view = remember { BringIntoViewRequester() }
    LaunchedEffect(isWrong) {
        // What is wrong is said below the field, where the keyboard may be; it has its place with the next frame.
        withFrameNanos {}
        if (isWrong) view.bringIntoView()
    }
    OutlinedTextField(
        text,
        { typed -> onChange(typed.filter(Char::isDigit).take(MOST_DAYS.toString().length)) },
        modifier.bringIntoViewRequester(view),
        label = { Text(label, maxLines = 1) },
        supportingText =
            if (isWrong) {
                { Text(stringResource(R.string.correct_time_at_most, labels.number(most)), Modifier.announced()) }
            } else {
                null
            },
        isError = isWrong,
        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
        singleLine = true,
        shape = MaterialTheme.shapes.large,
    )
}

/** The time zone as an offset from UTC, named for the zones that had it on [day]; with [none] it may be unknown. */
@Composable
private fun OffsetField(
    offset: Int?,
    day: LocalDate?,
    none: String?,
    onChange: (Int?) -> Unit,
) {
    var asks by rememberSaveable { mutableStateOf(false) }
    val initial = remember { offset }
    val locale = LocalConfiguration.current.locales[0]
    val choices = remember(day, initial, locale) { offsetChoices(day ?: LocalDate.now(), initial, locale) }
    FieldButton(
        stringResource(R.string.correct_time_zone),
        choices.firstOrNull { it.value == offset }?.label ?: offset?.let(::formatOffset)
            ?: none ?: stringResource(R.string.correct_time_zone_choose),
        R.drawable.lucide_globe,
    ) { asks = true }
    if (asks) {
        ChoiceSheet(
            stringResource(R.string.correct_time_zone),
            stringResource(R.string.correct_time_zone_search),
            stringResource(R.string.correct_time_zone_empty),
            choices,
            offset,
            none,
            onChange,
            onDismiss = { asks = false },
            matches = { choice, text -> choice.isOffset(text) },
        )
    }
}
