package elea.android.ui.corrections

import elea.android.ui.components.Choice
import java.time.LocalDate
import java.time.LocalTime
import java.time.ZoneId
import java.time.ZoneOffset
import java.util.Locale
import java.util.TimeZone
import kotlin.math.abs

/** Zones that between them have every offset from UTC in use, the best known first. */
private val ZONES =
    listOf(
        "Europe/Berlin",
        "Europe/London",
        "Europe/Athens",
        "Europe/Istanbul",
        "America/New_York",
        "America/Chicago",
        "America/Denver",
        "America/Los_Angeles",
        "America/Anchorage",
        "Pacific/Honolulu",
        "America/Halifax",
        "America/St_Johns",
        "America/Sao_Paulo",
        "America/Bogota",
        "America/La_Paz",
        "America/Noronha",
        "Atlantic/Azores",
        "Atlantic/Cape_Verde",
        "Atlantic/Reykjavik",
        "Africa/Lagos",
        "Africa/Johannesburg",
        "Africa/Nairobi",
        "Asia/Tehran",
        "Asia/Dubai",
        "Asia/Kabul",
        "Asia/Karachi",
        "Asia/Kolkata",
        "Asia/Kathmandu",
        "Asia/Dhaka",
        "Asia/Yangon",
        "Asia/Bangkok",
        "Asia/Shanghai",
        "Asia/Tokyo",
        "Australia/Darwin",
        "Australia/Brisbane",
        "Australia/Sydney",
        "Australia/Adelaide",
        "Pacific/Noumea",
        "Pacific/Auckland",
        "Pacific/Chatham",
        "Pacific/Tongatapu",
        "Pacific/Kiritimati",
        "Pacific/Marquesas",
        "Pacific/Pago_Pago",
    )

/** Before then, some clocks ran by the sun, such as by UTC−10:40. */
private const val FIRST_ZONED_YEAR = 1980

/** What Android calls a zone without a name of its own, such as "GMT+03:00". */
private val Nameless = Regex("GMT[+-].*")

/** How many zones an offset is named after. */
private const val NAMES = 2

/**
 * The offsets from UTC in use in the year of [day], in seconds, each with the zones that had it on that day, such as
 * "UTC+02:00 · Central European Summer Time". [extra] adds one the photos have.
 */
internal fun offsetChoices(
    day: LocalDate,
    extra: Int?,
    locale: Locale,
): List<Choice<Int>> {
    val zoned = if (day.year < FIRST_ZONED_YEAR) day.withYear(FIRST_ZONED_YEAR) else day
    val names = sortedMapOf<Int, LinkedHashSet<String>>()

    fun named(offset: Int) = names.getOrPut(offset) { LinkedHashSet() }
    for (id in ZONES) {
        val rules = ZoneId.of(id).rules

        fun at(day: LocalDate) = day.atTime(LocalTime.NOON).toInstant(ZoneOffset.UTC)
        listOf(zoned.withDayOfYear(1), zoned.withMonth(7).withDayOfMonth(1)).forEach {
            named(rules.getOffset(at(it)).totalSeconds)
        }
        val zones = named(rules.getOffset(at(zoned)).totalSeconds)
        val name = TimeZone.getTimeZone(id).getDisplayName(rules.isDaylightSavings(at(zoned)), TimeZone.LONG, locale)
        if (zones.size < NAMES && !name.matches(Nameless)) zones += name
    }
    if (extra != null) named(extra)
    return names.map { (offset, zones) ->
        Choice(
            offset,
            (listOf(formatOffset(offset)) + zones.joinToString().ifEmpty { null }).filterNotNull().joinToString(" · "),
        )
    }
}

/** An offset from UTC such as "UTC+02:00" or "UTC−05:30". */
internal fun formatOffset(seconds: Int): String {
    val minutes = (abs(seconds) + 30) / 60
    val sign = if (seconds < 0) '−' else '+'
    return "UTC$sign${(minutes / 60).toString().padStart(2, '0')}:${(minutes % 60).toString().padStart(2, '0')}"
}

private val Spaces = Regex("\\s+")

private fun plain(text: String) =
    text
        .lowercase(Locale.ROOT)
        .replace('−', '-')
        .replace(Spaces, " ")
        .trim()

/** Whether an offset is what someone looks for: "+7", "-3:30" or part of a zone's name. */
internal fun Choice<Int>.isOffset(sought: String): Boolean {
    val minutes = abs(value) / 60
    val rest = if (minutes % 60 == 0) "" else ":${(minutes % 60).toString().padStart(2, '0')}"
    val short = "${if (value < 0) '-' else '+'}${minutes / 60}$rest"
    val wanted = plain(sought)
    return wanted in plain(label) || short.startsWith(wanted.removePrefix("utc").trimStart())
}
