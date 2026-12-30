#pragma once

#include "photolibrary.h"

#include <QDate>
#include <QLocale>
#include <QString>
#include <QTime>
#include <QVariantList>

#include <optional>

// Days and times as people read and type them, in the language of the app unless a test asks for another.

// The long date without the weekday, such as "d. MMMM yyyy".
QString dateFormat(const QLocale &locale, bool year = true);

// A time on the clock where a photo was taken, such as "1. Mai 2024, 14:05 · UTC+02:00".
QString momentText(const elea::bridge::Moment &moment, const QLocale &locale = QLocale());

// When something was saved, on the clock of this computer, from seconds since 1970.
QString savedText(qint64 seconds, const QLocale &locale = QLocale());

// A place in a video to a tenth of a second, such as "1:02.5", from milliseconds.
QString placeText(qint64 ms, const QLocale &locale = QLocale());

// How long a video plays, such as "1:02".
QString lengthText(qint64 ms);

// Seconds east of UTC, such as "UTC+02:00".
QString offsetText(int seconds);

// With the seconds unless they are zero.
QString timeOfDayText(QTime time, const QLocale &locale = QLocale());

// Reads "14:05", "14.05.30" or "2:05 pm"; nothing when it is no time of day.
std::optional<QTime> timeOfDay(const QString &text);

// [{value, label}]: the offsets from UTC in use in the year of the day, in seconds and in order, each with the time
// zones that had it on that day. extra adds one that may not be among them.
QVariantList offsetOptions(QDate day, std::optional<int> extra, const QLocale &locale = QLocale());
