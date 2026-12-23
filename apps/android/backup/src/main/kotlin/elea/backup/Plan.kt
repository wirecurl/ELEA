package elea.backup

import elea.media.MediaKind
import kotlin.time.Duration
import kotlin.time.Duration.Companion.hours
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.Duration.Companion.minutes
import kotlin.time.Duration.Companion.seconds

/** What Android is asked to wake the app for. */
internal enum class Occasion {
    /** New or changed media. */
    MEDIA,

    /** Files are left and can go up under the conditions asked for. */
    LEFT,

    /** Now and then while charging, when jobs are free, in case a change went unnoticed. */
    ROUTINE,
}

internal data class Conditions(
    val overMobile: Boolean,
    val charging: Boolean,
)

internal data class Wake(
    val occasion: Occasion,
    val conditions: Conditions,
    val delay: Duration = Duration.ZERO,
)

/** What may go up when a run ends in [waiting], or none is under way: without the backup only what was shared. */
internal fun BackupSettings.lane(waiting: Waiting?): Lane =
    if (on && waiting != Waiting.MEDIA_ACCESS && waiting != Waiting.LOCATION_ACCESS) Lane.ALL else Lane.SHARED

/**
 * When to run again after a run ended in [waiting] with [left] files of its [lane] to go. Every wake-up counts: in the RARE standby
 * bucket Android grants three a day off the charger, so none is spent on looking whether there is something to do.
 */
internal fun plan(
    settings: BackupSettings,
    waiting: Waiting?,
    left: Count,
    /** How long the server or the files left want to rest. */
    rest: Duration,
): List<Wake> {
    val any = settings.conditions(MediaKind.entries)
    return buildList {
        if (settings.on) add(Wake(Occasion.ROUTINE, any.copy(charging = true)))
        if (settings.on && waiting !in NEEDS_USER) add(Wake(Occasion.MEDIA, any))
        if (left.all > 0 && waiting != Waiting.SIGNED_OUT && waiting != Waiting.LOCAL_NETWORK) {
            val delay = if (waiting == Waiting.BATTERY_SAVER) BATTERY_SAVER_REST else maxOf(rest, SETTLE)
            add(Wake(Occasion.LEFT, settings.conditions(MediaKind.entries.filter { left.of(it) > 0 }), delay))
        }
    }
}

/** Goes on with a run that Android ended together with the app. During a longer one it merely joins it. */
internal fun fallback(settings: BackupSettings): Wake =
    Wake(Occasion.LEFT, settings.conditions(MediaKind.entries), 1.minutes)

private fun BackupSettings.conditions(kinds: Collection<MediaKind>) =
    Conditions(kinds.any(::overMobile), onlyWhileCharging)

/** Only the user can put these right, mostly in the app, which then starts the backup again. */
internal val NEEDS_USER =
    setOf(Waiting.SIGNED_OUT, Waiting.MEDIA_ACCESS, Waiting.LOCATION_ACCESS, Waiting.LOCAL_NETWORK)

/** No job can wait for the battery saver to end. */
private val BATTERY_SAVER_REST = 1.hours

/** Keeps a run that Android's conditions let in but the app's own turn away from starting over at once. */
private val SETTLE = 10.seconds

internal fun LastRun.rest(
    nextDueMillis: Long?,
    nowMillis: Long,
): Duration = maxOf(maxOf(retryMillis, quietMillis), nextDueMillis ?: 0, nowMillis).minus(nowMillis).milliseconds
