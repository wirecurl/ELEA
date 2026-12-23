#include "memorydays.h"

#include <QDateTime>
#include <QTimeZone>

#include <unicode/udateintervalformat.h>

#include <array>
#include <memory>

using namespace Qt::StringLiterals;

namespace {

QDate dayIn(int year, qint64 seconds)
{
    const QDate shown = QDateTime::fromSecsSinceEpoch(seconds, QTimeZone::UTC).date();
    const QDate day(year, shown.month(), shown.day());
    // 29 February only exists in leap years.
    return day.isValid() ? day : QDate(year, shown.month(), shown.day() - 1);
}

// Empty when ICU cannot say it.
QString span(const QDate &first, const QDate &last, const QLocale &locale)
{
    struct Close
    {
        void operator()(UDateIntervalFormat *format) const { udtitvfmt_close(format); }
    };
    constexpr std::u16string_view kFields = u"yMMMMd";
    constexpr std::u16string_view kZone = u"Etc/UTC";
    // Qt's C locale speaks English; ICU has bare numbers for it.
    const QByteArray language = locale.language() == QLocale::C ? "en"_ba : locale.name().toLatin1();
    UErrorCode status = U_ZERO_ERROR;
    const std::unique_ptr<UDateIntervalFormat, Close> format(
        udtitvfmt_open(language.constData(), kFields.data(), int32_t(kFields.size()), kZone.data(),
                       int32_t(kZone.size()), &status));
    const auto moment = [](const QDate &day) { return UDate(day.startOfDay(QTimeZone::UTC).toMSecsSinceEpoch()); };
    std::array<char16_t, 128> text{};
    const int32_t length = udtitvfmt_format(format.get(), moment(first), moment(last), text.data(),
                                            int32_t(text.size()), nullptr, &status);
    return U_FAILURE(status) ? QString() : QString::fromUtf16(text.data(), length);
}

} // namespace

QString memoryDays(qint64 oldest, qint64 newest, int year, const QLocale &locale)
{
    const QDate first = dayIn(year, oldest);
    const QDate last = dayIn(year, newest);
    const QString both = first == last ? QString() : span(first, last, locale);
    return both.isEmpty() ? locale.toString(last, QLocale::LongFormat) : both;
}
