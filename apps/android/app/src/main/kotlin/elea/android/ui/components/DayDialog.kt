package elea.android.ui.components

import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.DatePicker
import androidx.compose.material3.DatePickerDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.SelectableDates
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberDatePickerState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import elea.android.R
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneOffset

/** Asks for one of [days], at first [day], which may lie outside of them. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun DayDialog(
    day: LocalDate?,
    days: ClosedRange<LocalDate>,
    onPick: (LocalDate) -> Unit,
    onDismiss: () -> Unit,
) {
    val span = remember(days) { days.start.toEpochMillis()..days.endInclusive.toEpochMillis() }
    val state =
        rememberDatePickerState(
            initialSelectedDateMillis = day?.toEpochMillis(),
            // Material refuses a day of any other year.
            yearRange = minOf(days.start, day ?: days.start).year..maxOf(days.endInclusive, day ?: days.start).year,
            selectableDates =
                object : SelectableDates {
                    override fun isSelectableDate(utcTimeMillis: Long) = utcTimeMillis in span
                },
        )
    val picked = state.selectedDateMillis
    DatePickerDialog(
        onDismissRequest = onDismiss,
        confirmButton = {
            TextButton(
                {
                    if (picked != null) onPick(Instant.ofEpochMilli(picked).atOffset(ZoneOffset.UTC).toLocalDate())
                    onDismiss()
                },
                enabled = picked != null,
            ) { Text(stringResource(R.string.done)) }
        },
        dismissButton = { TextButton(onDismiss) { Text(stringResource(R.string.cancel)) } },
    ) {
        DatePicker(
            state,
            // A phone held sideways has too little height for a month.
            Modifier.weight(1f, fill = false).verticalScroll(rememberScrollState()),
            // Material's German headline does not fit its line, and the month shows the day anyway.
            title = null,
            headline = null,
            showModeToggle = false,
        )
    }
}

/** The start of the day as if the user were at UTC, which is how the picker and the labels count. */
internal fun LocalDate.toEpochMillis(): Long = atStartOfDay().toInstant(ZoneOffset.UTC).toEpochMilli()
