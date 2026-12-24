#pragma once

#include <QLocale>
#include <QString>

// The country with the ISO 3166 code `code` by its name in the language of `locale`, as ICU knows it; Qt only knows
// English names. The code itself when ICU has no name for it.
QString countryName(const QString &code, const QLocale &locale = QLocale());

// Whether places go by their German names, the only others an Elea server knows.
bool namesInGerman(const QLocale &locale = QLocale());
