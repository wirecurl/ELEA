#include "countries.h"

#include <unicode/uloc.h>

#include <array>

QString countryName(const QString &code, const QLocale &locale)
{
    // Anything else would read as a locale of its own, such as "de_DE@calendar".
    const auto isAsciiUpper = [](QChar letter) { return letter >= u'A' && letter <= u'Z'; };
    if (code.size() != 2 || !isAsciiUpper(code[0]) || !isAsciiUpper(code[1]))
        return code;
    const QByteArray region = "und_" + code.toLatin1();
    const QByteArray language = locale.name().toLatin1();
    std::array<char16_t, 128> name{};
    UErrorCode status = U_ZERO_ERROR;
    const int32_t length = uloc_getDisplayCountry(region.constData(), language.constData(), name.data(),
                                                  static_cast<int32_t>(name.size()), &status);
    if (U_FAILURE(status) || length <= 0)
        return code;
    return QString::fromUtf16(name.data(), length);
}

bool namesInGerman(const QLocale &locale)
{
    return locale.language() == QLocale::German;
}
