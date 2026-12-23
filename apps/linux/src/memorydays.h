#pragma once

#include <QLocale>
#include <QString>

// The days a memory of `year` is from: "Wednesday, 28 February 2024", or "28–29 February 2024" where it holds both.
// The times are the wall clock read as UTC, those of a memory of Immich in the year it is shown.
QString memoryDays(qint64 oldest, qint64 newest, int year, const QLocale &locale = QLocale());
