package elea.android.ui.photos

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.channels.awaitClose
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.callbackFlow
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.onStart
import kotlinx.coroutines.flow.transformLatest
import java.time.LocalDate
import java.time.ZonedDateTime
import java.time.temporal.ChronoUnit

/**
 * The day it is where the user is, and each day that begins after it. [changes] tells when the clock was set or the
 * time zone changed. A sleeping phone does not wait on, so who comes back to the app has to collect this anew.
 */
@OptIn(ExperimentalCoroutinesApi::class)
internal fun days(
    changes: Flow<Unit>,
    now: () -> ZonedDateTime = ZonedDateTime::now,
): Flow<LocalDate> =
    changes
        .onStart { emit(Unit) }
        .transformLatest {
            while (true) {
                val time = now()
                val day = time.toLocalDate()
                emit(day)
                // The hours to the next day are not always what is left of 24.
                val rest = ChronoUnit.MILLIS.between(time, day.plusDays(1).atStartOfDay(time.zone))
                delay(rest + 1)
            }
        }.distinctUntilChanged()

/** Emits when the clock was set or the time zone changed. */
internal fun clockChanges(context: Context): Flow<Unit> =
    callbackFlow {
        val receiver =
            object : BroadcastReceiver() {
                override fun onReceive(
                    context: Context,
                    intent: Intent,
                ) {
                    trySend(Unit)
                }
            }
        val filter = IntentFilter(Intent.ACTION_TIME_CHANGED).apply { addAction(Intent.ACTION_TIMEZONE_CHANGED) }
        context.registerReceiver(receiver, filter)
        awaitClose { context.unregisterReceiver(receiver) }
    }
