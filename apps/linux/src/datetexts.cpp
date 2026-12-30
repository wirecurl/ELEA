#include "datetexts.h"

#include <QDateTime>
#include <QRegularExpression>
#include <QTimeZone>

#include <array>
#include <map>

using namespace Qt::StringLiterals;

namespace {

// Between them they have every offset in use. The best known come first, as an offset is named after the first two.
constexpr std::array kZones{
    "Europe/Berlin",       "Europe/London",      "Europe/Athens",      "Europe/Istanbul",     "America/New_York",
    "America/Chicago",     "America/Denver",     "America/Los_Angeles", "America/Anchorage",  "Pacific/Honolulu",
    "America/Halifax",     "America/St_Johns",   "America/Sao_Paulo",  "America/Bogota",      "America/La_Paz",
    "America/Noronha",     "Atlantic/Azores",    "Atlantic/Cape_Verde", "Atlantic/Reykjavik", "Africa/Lagos",
    "Africa/Johannesburg", "Africa/Nairobi",     "Asia/Tehran",        "Asia/Dubai",          "Asia/Kabul",
    "Asia/Karachi",        "Asia/Kolkata",       "Asia/Kathmandu",     "Asia/Dhaka",          "Asia/Yangon",
    "Asia/Bangkok",        "Asia/Shanghai",      "Asia/Tokyo",         "Australia/Darwin",    "Australia/Brisbane",
    "Australia/Sydney",    "Australia/Adelaide", "Pacific/Noumea",     "Pacific/Auckland",    "Pacific/Chatham",
    "Pacific/Tongatapu",   "Pacific/Kiritimati", "Pacific/Marquesas",  "Pacific/Pago_Pago",
};
constexpr qsizetype kNames = 2;
// Before then, some clocks ran by the sun, such as by UTC−10:40.
constexpr int kFirstZonedYear = 1980;

} // namespace

QString dateFormat(const QLocale &locale, bool year)
{
    static const QRegularExpression weekday(u"dddd[,\\s]*"_s);
    static const QRegularExpression years(u"[,\\s]*y+"_s);
    QString format = locale.dateFormat(QLocale::LongFormat).remove(weekday);
    if (!year)
        format.remove(years);
    return format.trimmed();
}

QString momentText(const elea::bridge::Moment &moment, const QLocale &locale)
{
    const QDateTime clock = QDateTime::fromSecsSinceEpoch(moment.local, QTimeZone::UTC);
    const QString text = locale.toString(clock.date(), dateFormat(locale)) + u", "_s + timeOfDayText(clock.time(), locale);
    return moment.has_offset ? text + u" · "_s + offsetText(moment.offset) : text;
}

QString savedText(qint64 seconds, const QLocale &locale)
{
    const QDateTime moment = QDateTime::fromSecsSinceEpoch(seconds);
    return locale.toString(moment.date(), dateFormat(locale)) + u", "_s
        + locale.toString(moment.time(), QLocale::ShortFormat);
}

QString placeText(qint64 ms, const QLocale &locale)
{
    const qint64 tenths = (ms + 50) / 100;
    const qint64 minutes = tenths / 600;
    const QString seconds = locale.toString(double(tenths % 600) / 10, 'f', 1).rightJustified(4, u'0');
    if (minutes < 60)
        return QString::number(minutes) + u':' + seconds;
    return QString::number(minutes / 60) + u':' + QString::number(minutes % 60).rightJustified(2, u'0') + u':' + seconds;
}

QString lengthText(qint64 ms)
{
    const qint64 seconds = (ms + 500) / 1000;
    if (seconds >= 3600)
        return u"%1:%2:%3"_s.arg(seconds / 3600).arg(seconds / 60 % 60, 2, 10, u'0').arg(seconds % 60, 2, 10, u'0');
    return u"%1:%2"_s.arg(seconds / 60).arg(seconds % 60, 2, 10, u'0');
}

QString offsetText(int seconds)
{
    const int minutes = qRound(qAbs(seconds) / 60.0);
    return (seconds < 0 ? u"UTC−"_s : u"UTC+"_s)
        + u"%1:%2"_s.arg(minutes / 60, 2, 10, QChar(u'0')).arg(minutes % 60, 2, 10, QChar(u'0'));
}

QString timeOfDayText(QTime time, const QLocale &locale)
{
    QString format = locale.timeFormat(QLocale::ShortFormat);
    // The long format would name the time zone of this computer as well.
    if (time.second() != 0)
        format.replace(u"mm"_s, u"mm:ss"_s);
    return locale.toString(time, format);
}

std::optional<QTime> timeOfDay(const QString &text)
{
    static const QRegularExpression pattern(uR"(^([0-9]{1,2})[:.]([0-9]{2})(?:[:.]([0-9]{2}))?\s*(?:([ap])\.?m\.?)?$)"_s,
                                            // For the narrow space some languages have before "PM".
                                            QRegularExpression::CaseInsensitiveOption
                                                | QRegularExpression::UseUnicodePropertiesOption);
    const auto match = pattern.match(text.trimmed());
    if (!match.hasMatch())
        return std::nullopt;
    int hour = match.capturedView(1).toInt();
    if (const auto half = match.capturedView(4); !half.isEmpty()) {
        if (hour < 1 || hour > 12)
            return std::nullopt;
        hour = hour % 12 + (half.compare(u'p', Qt::CaseInsensitive) == 0 ? 12 : 0);
    }
    const QTime time(hour, match.capturedView(2).toInt(), match.capturedView(3).toInt());
    return time.isValid() ? std::optional(time) : std::nullopt;
}

QVariantList offsetOptions(QDate day, std::optional<int> extra, const QLocale &locale)
{
    const int year = qMax(day.year(), kFirstZonedYear);
    const auto noon = [](QDate date) { return QDateTime(date, QTime(12, 0), QTimeZone::UTC); };
    QDateTime at = noon(QDate(year, day.month(), day.day()));
    // 29 February in a year without one.
    if (!at.isValid())
        at = noon(QDate(year, day.month(), 28));
    std::map<int, QStringList> offsets;
    for (const char *id : kZones) {
        const QTimeZone zone(id);
        if (!zone.isValid())
            continue;
        offsets.try_emplace(zone.offsetFromUtc(noon(QDate(year, 1, 1))));
        offsets.try_emplace(zone.offsetFromUtc(noon(QDate(year, 7, 1))));
        QStringList &names = offsets[zone.offsetFromUtc(at)];
        const QString name = zone.displayName(at, QTimeZone::LongName, locale);
        // Without a name of its own a zone is named after its offset.
        if (names.size() < kNames && !name.isEmpty() && !name.startsWith(u"GMT"_s) && !name.startsWith(u"UTC"_s)
            && !names.contains(name))
            names.append(name);
    }
    if (extra)
        offsets.try_emplace(*extra);
    QVariantList options;
    for (const auto &[offset, names] : offsets) {
        const QString label = names.isEmpty() ? offsetText(offset) : offsetText(offset) + u" · "_s + names.join(u", "_s);
        options.append(QVariantMap{{u"value"_s, offset}, {u"label"_s, label}});
    }
    return options;
}
