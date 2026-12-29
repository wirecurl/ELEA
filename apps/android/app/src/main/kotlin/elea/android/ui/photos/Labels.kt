package elea.android.ui.photos

import android.content.Context
import android.content.res.Resources
import android.icu.text.Collator
import android.icu.text.DateIntervalFormat
import android.icu.text.DecimalFormatSymbols
import android.icu.text.ListFormatter
import android.icu.text.MeasureFormat
import android.icu.text.NumberFormat
import android.icu.text.RuleBasedCollator
import android.icu.util.DateInterval
import android.icu.util.Measure
import android.icu.util.MeasureUnit
import android.icu.util.TimeZone
import android.text.format.DateFormat
import android.text.format.Formatter
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalResources
import elea.android.R
import elea.android.ui.corrections.formatOffset
import elea.android.ui.people.plain
import elea.engine.Adjustable
import elea.store.Album
import elea.store.CityName
import elea.store.Destination
import elea.store.Expiry
import elea.store.FoundIn
import elea.store.FoundRow
import elea.store.Moment
import elea.store.Month
import elea.store.Place
import elea.store.PlaceNames
import elea.store.PlacedBy
import elea.store.Timeline
import elea.store.Trip
import java.time.Instant
import java.time.LocalDate
import java.time.LocalTime
import java.time.YearMonth
import java.time.ZoneId
import java.time.ZoneOffset
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle
import java.util.Locale

/** What a place is called where the interface has this [locale]. */
internal fun Place.namesIn(locale: Locale): PlaceNames =
    german?.takeIf { locale.language == Locale.GERMAN.language } ?: PlaceNames(city, region)

internal fun CityName.nameIn(locale: Locale): String =
    german?.takeIf { locale.language == Locale.GERMAN.language } ?: city

/** What the city or region is called where the interface has this [locale]; null for countries. */
internal fun Destination.nameIn(locale: Locale): String? {
    val (name, german) =
        when (this) {
            is Destination.City -> name to german
            is Destination.Region -> name to german
            is Destination.Countries -> return null
        }
    return german?.takeIf { locale.language == Locale.GERMAN.language } ?: name
}

private fun countryIn(
    locale: Locale,
    code: String,
): String =
    Locale
        .Builder()
        .setRegion(code)
        .build()
        .getDisplayCountry(locale)

/** Whether [text] is in what the city, region or country of this place is called in English or German. */
internal fun Place.isCalled(text: String): Boolean {
    val sought = plain(text)
    return listOf(Locale.ENGLISH, Locale.GERMAN).any { locale ->
        val (city, region) = namesIn(locale)
        plain(listOfNotNull(city, region, countryIn(locale, countryCode)).joinToString()).contains(sought)
    }
}

/** What the timeline writes, in the user's language. */
@Stable
internal class Labels(
    private val context: Context,
    private val resources: Resources,
) {
    private val locale: Locale = resources.configuration.locales[0]
    private val numbers = NumberFormat.getIntegerInstance(locale)
    private val tenths =
        NumberFormat.getInstance(locale).apply {
            minimumFractionDigits = 1
            maximumFractionDigits = 1
        }
    private val months = DateTimeFormatter.ofPattern(DateFormat.getBestDateTimePattern(locale, "LLLLyyyy"), locale)
    private val spans = DateIntervalFormat.getInstance("yMMM", locale).apply { timeZone = TimeZone.GMT_ZONE }
    private val daySpans = DateIntervalFormat.getInstance("yMMMMd", locale).apply { timeZone = TimeZone.GMT_ZONE }
    private val moments = DateTimeFormatter.ofLocalizedDateTime(FormatStyle.LONG, FormatStyle.SHORT).withLocale(locale)
    private val exact = DateTimeFormatter.ofLocalizedDateTime(FormatStyle.LONG, FormatStyle.MEDIUM).withLocale(locale)
    private val days = DateTimeFormatter.ofLocalizedDate(FormatStyle.LONG).withLocale(locale)
    private val shortDays = DateTimeFormatter.ofLocalizedDate(FormatStyle.MEDIUM).withLocale(locale)
    private val times = DateTimeFormatter.ofLocalizedTime(FormatStyle.SHORT).withLocale(locale)
    private val hundredths =
        NumberFormat.getInstance(locale).apply {
            minimumFractionDigits = 2
            maximumFractionDigits = 2
        }
    private val signs = DecimalFormatSymbols.getInstance(locale)
    private val degrees = NumberFormat.getInstance(locale).apply { maximumFractionDigits = 5 }

    /** What marks a photo with a RAW. */
    val raw: String = resources.getString(R.string.tile_raw)

    /** A wall clock in milliseconds as if it were UTC, as the timeline has it. */
    fun moment(at: Long): String = moments.format(clock(at))

    /** To the second, with the offset from UTC if it is known. */
    fun exactly(moment: Moment): String =
        listOfNotNull(exact.format(clock(moment.local)), moment.offsetSeconds?.let(::formatOffset)).joinToString(" · ")

    fun day(at: Long): String = days.format(clock(at))

    /** An instant by the clock where the user is now. */
    fun momentHere(instant: Long): String = moments.format(Instant.ofEpochMilli(instant).atZone(ZoneId.systemDefault()))

    fun day(day: LocalDate): String = days.format(day)

    /** The day of an instant where the user is now. */
    fun dayHere(instant: Long): String = days.format(Instant.ofEpochMilli(instant).atZone(ZoneId.systemDefault()))

    fun time(at: Long): String = times.format(clock(at))

    fun time(time: LocalTime): String = times.format(time)

    /** Whether the user counts the hours of a day to 24. */
    val is24Hours: Boolean get() = DateFormat.is24HourFormat(context)

    private fun clock(at: Long) = Instant.ofEpochMilli(at).atOffset(ZoneOffset.UTC)

    fun bytes(size: Long): String = Formatter.formatShortFileSize(context, size)

    fun coordinates(
        latitude: Double,
        longitude: Double,
    ): String = "${degrees.format(latitude)}°, ${degrees.format(longitude)}°"

    /** A place such as "Munich, Bavaria, Germany". */
    fun place(place: Place): String =
        listOfNotNull(city(place), region(place), country(place.countryCode)).joinToString()

    fun city(place: Place): String = place.namesIn(locale).city

    /** The region of a place, unless it bears the city's name. */
    fun region(place: Place): String? {
        val names = place.namesIn(locale)
        return names.region?.takeUnless { it.equals(names.city, ignoreCase = true) }
    }

    fun country(code: String): String = countryIn(locale, code)

    /** What the user called a [trip], else where it went, such as "Nice" or "Austria and Italy". */
    fun name(trip: Trip): String =
        trip.name ?: when (val destination = trip.destination) {
            null -> resources.getString(R.string.trip)
            is Destination.Countries -> list(destination.countryCodes.map(::country))
            else -> destination.nameIn(locale).orEmpty()
        }

    /** Up to three names, and how many more there are. */
    fun names(all: List<String>): String {
        val more = all.size - NAMES
        val shown = if (more > 0) all.take(NAMES) + count(R.plurals.timeline_more_places, more) else all
        return ListFormatter.getInstance(locale).format(shown)
    }

    /** All of [names], such as "Anna, Ben and Cleo". */
    fun list(names: List<String>): String = ListFormatter.getInstance(locale).format(names)

    /** The same with an "or", for [names] of which any one will do. */
    fun choice(names: List<String>): String =
        if (names.size < 2) {
            list(names)
        } else {
            resources.getString(R.string.names_or, names.dropLast(1).joinToString(), names.last())
        }

    /** Sorts texts as the user's language does, and numbers in them by what they count. */
    fun sorting(): Comparator<Any> =
        Collator.getInstance(locale).also { (it as? RuleBasedCollator)?.numericCollation = true }

    /** A day in a few characters, such as "31 May 2024". */
    fun shortDay(day: LocalDate): String = shortDays.format(day)

    /** A place in a video to a tenth of a second. */
    fun exactTime(milliseconds: Long): String = formatTenths(milliseconds, signs.decimalSeparator)

    /** Seconds in short, with their unit. */
    fun seconds(milliseconds: Long): String =
        MeasureFormat
            .getInstance(locale, MeasureFormat.FormatWidth.SHORT, tenths)
            .format(Measure(milliseconds / 1000.0, MeasureUnit.SECOND))

    fun number(value: Int): String = numbers.format(value)

    /** An angle to a tenth, as the ruler of the editor has it. */
    fun degrees(value: Double): String = tenths.format(value)

    /** The value of a slider for light and colour, with its sign where it can have one. */
    fun amount(
        setting: Adjustable,
        value: Double,
    ): String {
        val number = (if (setting.step < 1) hundredths else numbers).format(value)
        return if (setting.range.start < 0) signed(value, number) else number
    }

    /** A number that can be below 0, with its sign. */
    fun signed(value: Int): String = signed(value.toDouble(), number(value))

    private fun signed(
        value: Double,
        number: String,
    ) = if (value > 0) "${signs.plusSignString}$number" else number

    fun month(month: YearMonth): String = months.format(month)

    /** The heading of a month, such as "Added in May 2024" where photos are [placedBy] when they arrived. */
    fun month(
        month: YearMonth,
        placedBy: PlacedBy,
    ): String =
        when (placedBy) {
            PlacedBy.TAKEN -> month(month)
            PlacedBy.ADDED -> resources.getString(R.string.timeline_added, month(month))
            PlacedBy.EDITED -> resources.getString(R.string.timeline_edited, month(month))
        }

    /** The months from one to the other, whichever is older, such as "Nov 2023 – Feb 2024" or "Added Mar – May 2024". */
    fun months(
        one: YearMonth,
        other: YearMonth,
        placedBy: PlacedBy,
    ): String {
        if (one == other) return month(one, placedBy)
        val (from, to) = listOf(one, other).sorted().map { it.atDay(1).atStartOfDay().toInstant(ZoneOffset.UTC) }
        val span = spans.format(DateInterval(from.toEpochMilli(), to.toEpochMilli()))
        return when (placedBy) {
            PlacedBy.TAKEN -> span
            PlacedBy.ADDED -> resources.getString(R.string.timeline_added_span, span)
            PlacedBy.EDITED -> resources.getString(R.string.timeline_edited_span, span)
        }
    }

    /** The days from [first] to [last], such as "28 – 29 February 2024". */
    fun days(
        first: LocalDate,
        last: LocalDate,
    ): String {
        if (first == last) return day(first)
        val (from, to) = listOf(first, last).map { it.atStartOfDay().toInstant(ZoneOffset.UTC).toEpochMilli() }
        return daySpans.format(DateInterval(from, to))
    }

    /** The days on which what [timeline] shows was taken; the newest comes first. */
    fun days(timeline: Timeline): String =
        days(clock(timeline.takenAt(timeline.size - 1)).toLocalDate(), clock(timeline.takenAt(0)).toLocalDate())

    /** How long ago a memory is, such as "3 years ago". */
    fun yearsAgo(years: Int): String = count(R.plurals.memory_years_ago, years)

    /** A text with the number [value] in it and whatever [more] it asks for after that. */
    fun count(
        plural: Int,
        value: Int,
        vararg more: String,
    ): String = resources.getQuantityString(plural, value, number(value), *more)

    /** What a month holds, such as "Lisbon, Porto and 2 more places · 312 items". */
    fun detail(month: Month): String {
        val more =
            if (month.morePlaces >
                0
            ) {
                listOf(count(R.plurals.timeline_more_places, month.morePlaces))
            } else {
                emptyList()
            }
        val places = month.places.map { it.nameIn(locale) } + more
        val count = count(R.plurals.timeline_count, month.count)
        return if (places.isEmpty()) count else "${ListFormatter.getInstance(locale).format(places)} · $count"
    }

    /** What a tile is called for a screen reader, such as "Photo, 31 May 2024 at 23:30, favourite". */
    fun tile(
        timeline: Timeline,
        index: Int,
        note: FoundNote? = null,
    ): String =
        listOfNotNull(
            resources.getString(
                when {
                    timeline.isVideo(index) -> R.string.tile_video
                    timeline.isLive(index) -> R.string.tile_live_photo
                    else -> R.string.tile_photo
                },
            ),
            moment(timeline.takenAt(index)),
            timeline.durationMs(index)?.takeIf { timeline.isVideo(index) }?.let { formatDuration(it.toLong()) },
            if (timeline.isFavourite(index)) resources.getString(R.string.tile_favourite) else null,
            if (timeline.isShared(index)) resources.getString(R.string.tile_shared) else null,
            if (timeline.isOnlyOnPhone(index)) resources.getString(R.string.tile_only_on_phone) else null,
            raw.takeIf { timeline.isRaw(index) },
            timeline.entry(index)?.addedBy?.let { resources.getString(R.string.info_contributor, it) },
            timeline.photos(index).takeIf { it > 1 }?.let { count(R.plurals.tile_stack, it) },
            *timeline
                .expiry(index)
                ?.let(::expiry)
                .orEmpty()
                .toTypedArray(),
            note?.text,
        ).joinToString()

    /** By which text a photo was found and where that is from, such as "Caption: At the lake · File: lake.jpg". */
    fun found(rows: List<FoundRow>): FoundNote =
        foundNote(rows) { source ->
            val label =
                when (source) {
                    FoundIn.CAPTION -> R.string.search_found_caption
                    FoundIn.FILE_NAME -> R.string.search_found_file_name
                    FoundIn.PHOTO -> R.string.search_found_text
                    FoundIn.CAMERA -> R.string.search_found_camera
                    FoundIn.KEYWORD -> R.string.search_found_keyword
                }
            resources.getString(label, "")
        }

    /** Whose an [album] is, whom it is shared with and that it fills itself, as far as that is so. */
    fun about(album: Album): List<String> =
        listOfNotNull(
            album.owner?.let { resources.getString(R.string.album_shared_by, it) },
            album.members.takeIf { it > 0 && album.owner == null }?.let { count(R.plurals.album_shared_with, it) },
            if (album.isSmart) resources.getString(R.string.album_smart) else null,
        )

    /** How long the trash keeps something, and who put it there, such as "12 days left" and "Deleted by Ben". */
    fun expiry(expiry: Expiry): List<String> =
        listOfNotNull(
            expiry.at?.let { at ->
                when (val left = daysUntil(at, now = System.currentTimeMillis())) {
                    0 -> resources.getString(R.string.trash_due)
                    else -> count(R.plurals.trash_days_left, left)
                }
            },
            expiry.by?.let { resources.getString(R.string.trash_deleted_by, it) },
        )
}

private const val DAY = 24 * 60 * 60 * 1000L

/** The days until [at], of which one that has begun counts; none once it is past. */
internal fun daysUntil(
    at: Long,
    now: Long,
): Int = ((at - now + DAY - 1).coerceAtLeast(0) / DAY).toInt()

/** How many names a list says before it only counts. */
private const val NAMES = 3

@Composable
internal fun rememberLabels(): Labels {
    val context = LocalContext.current
    val resources = LocalResources.current
    return remember(context, resources, resources.configuration.locales) { Labels(context, resources) }
}

/** A duration such as "0:05.3", "12:34.0" or "1:02:03.4", with this [decimal] point. */
internal fun formatTenths(
    milliseconds: Long,
    decimal: Char,
): String {
    val tenths = (milliseconds + 50) / 100
    return "${formatDuration(tenths / 10 * 1000)}$decimal${tenths % 10}"
}

/** A duration such as "0:05", "12:34" or "1:02:03". */
internal fun formatDuration(milliseconds: Long): String {
    val total = (milliseconds + 500L) / 1000
    val (hours, minutes, seconds) = Triple(total / 3600, total / 60 % 60, total % 60)

    fun two(value: Long) = value.toString().padStart(2, '0')
    return if (hours > 0) "$hours:${two(minutes)}:${two(seconds)}" else "$minutes:${two(seconds)}"
}
