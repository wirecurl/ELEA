#include "capturetimes.h"

#include "assetinfo.h"
#include "datetexts.h"

#include <QDateTime>
#include <QThreadPool>
#include <QTimeZone>

#include <memory>

using namespace Qt::StringLiterals;

namespace {

constexpr qint64 kDay = 24 * 60 * 60;

qint64 onTheClock(QDate day, QTime time)
{
    return QDateTime(day, time, QTimeZone::UTC).toSecsSinceEpoch();
}

// As the server sees it: the clock where they were taken is up to 14 hours ahead of UTC.
bool isPlausible(qint64 local)
{
    return local >= onTheClock(QDate(1800, 1, 1), QTime(0, 0)) && local <= QDateTime::currentSecsSinceEpoch() + kDay;
}

bool same(const elea::bridge::Moment &one, const elea::bridge::Moment &other)
{
    return one.local == other.local && one.nanos == other.nanos && one.has_offset == other.has_offset
        && (!one.has_offset || one.offset == other.offset);
}

} // namespace

CaptureTimes::CaptureTimes(QObject *parent)
    : QObject(parent)
{
}

CaptureTimes::Status CaptureTimes::status() const
{
    return m_status;
}

PhotoLibrary::Problem CaptureTimes::problem() const
{
    return m_problem;
}

int CaptureTimes::count() const
{
    return int(m_keys.size());
}

int CaptureTimes::undated() const
{
    return m_status == Status::Ready ? int(m_keys.size() - qsizetype(m_times.dated.size())) : 0;
}

QString CaptureTimes::corrected() const
{
    if (!m_times.corrected)
        return {};
    return AssetInfo::timeCorrection(m_times.has_original ? std::optional(m_times.original) : std::nullopt);
}

CaptureTimes::Mode CaptureTimes::mode() const
{
    return m_mode;
}

void CaptureTimes::setMode(Mode mode)
{
    m_mode = mode;
    emit changed();
}

QString CaptureTimes::day() const
{
    return m_day.toString(Qt::ISODate);
}

void CaptureTimes::setDay(const QString &day)
{
    const QDate date = QDate::fromString(day, Qt::ISODate);
    if (date == m_day)
        return;
    m_day = date;
    // Whether a zone keeps summer time depends on the day.
    readOffsets();
    emit changed();
}

QString CaptureTimes::dayText() const
{
    const QLocale locale;
    return m_day.isValid() ? locale.toString(m_day, dateFormat(locale)) : QString();
}

QString CaptureTimes::time() const
{
    return m_time;
}

void CaptureTimes::setTime(const QString &time)
{
    m_time = time;
    emit changed();
}

bool CaptureTimes::timeValid() const
{
    return timeOfDay(m_time).has_value();
}

QVariant CaptureTimes::offset() const
{
    return m_offset ? QVariant(*m_offset) : QVariant();
}

void CaptureTimes::setOffset(const QVariant &offset)
{
    m_offset = offset.isValid() && !offset.isNull() ? std::optional(offset.toInt()) : std::nullopt;
    emit changed();
}

QVariantList CaptureTimes::offsets() const
{
    return m_offsets;
}

void CaptureTimes::readOffsets()
{
    const auto extra = m_times.has_offset ? std::optional(int(m_times.offset)) : std::nullopt;
    m_offsets = offsetOptions(m_day.isValid() ? m_day : QDate::currentDate(), extra);
    emit offsetsChanged();
}

qint64 CaptureTimes::shift() const
{
    return m_shift;
}

void CaptureTimes::setShift(qint64 seconds)
{
    m_shift = seconds;
    emit changed();
}

std::optional<elea::bridge::Moment> CaptureTimes::first() const
{
    return m_times.dated.empty() ? std::nullopt : std::optional(m_times.first);
}

std::optional<elea::bridge::Moment> CaptureTimes::last() const
{
    return m_times.dated.empty() ? std::nullopt : std::optional(m_times.last);
}

std::optional<elea::bridge::Correction> CaptureTimes::correction() const
{
    using elea::bridge::CorrectionKind;
    elea::bridge::Correction correction{};
    switch (m_mode) {
    case Mode::Set: {
        const auto time = timeOfDay(m_time);
        if (!m_day.isValid() || !time)
            return std::nullopt;
        correction.kind = CorrectionKind::Time;
        correction.moment.local = onTheClock(m_day, *time);
        // The fraction of a second orders the photos of one second, so it stays while the time does.
        const auto from = first();
        const auto secondOfDay = [](qint64 local) { return (local % kDay + kDay) % kDay; };
        if (m_keys.size() == 1 && from && secondOfDay(from->local) == secondOfDay(correction.moment.local))
            correction.moment.nanos = from->nanos;
        correction.moment.has_offset = m_offset.has_value();
        correction.moment.offset = m_offset.value_or(0);
        return correction;
    }
    case Mode::Shift:
        if (m_shift == 0)
            return std::nullopt;
        correction.kind = CorrectionKind::Shift;
        correction.seconds = m_shift;
        return correction;
    case Mode::Offset:
        if (!m_offset)
            return std::nullopt;
        correction.kind = CorrectionKind::Offset;
        correction.seconds = *m_offset;
        return correction;
    }
    return std::nullopt;
}

std::optional<elea::bridge::Moment> CaptureTimes::changedFrom(const std::optional<elea::bridge::Moment> &moment) const
{
    const auto change = correction();
    if (!change || (!moment && m_mode != Mode::Set))
        return std::nullopt;
    if (m_mode == Mode::Set)
        return change->moment;
    elea::bridge::Moment after = *moment;
    if (m_mode == Mode::Shift) {
        after.local += change->seconds;
    } else {
        after.has_offset = true;
        after.offset = std::int32_t(change->seconds);
    }
    return after;
}

QVariantList CaptureTimes::outcomes() const
{
    if (m_status != Status::Ready || implausible() || !ready())
        return {};
    QVariantList outcomes;
    const auto add = [&](const std::optional<elea::bridge::Moment> &before) {
        if (const auto after = changedFrom(before))
            outcomes.append(QVariantMap{{u"before"_s, before ? momentText(*before) : tr("No capture time")}, {u"after"_s, momentText(*after)}});
    };
    add(first());
    if (m_times.dated.size() > 1)
        add(last());
    return outcomes;
}

bool CaptureTimes::implausible() const
{
    // The offset leaves the clock as it is.
    if (m_status != Status::Ready || m_mode == Mode::Offset)
        return false;
    const auto refused = [this](const std::optional<elea::bridge::Moment> &moment) {
        const auto after = changedFrom(moment);
        return after && !isPlausible(after->local);
    };
    return refused(first()) || refused(last());
}

bool CaptureTimes::ready() const
{
    if (m_status != Status::Ready || !correction() || affected().isEmpty() || implausible())
        return false;
    if (m_mode == Mode::Shift)
        return true;
    // Those between the first and the last may differ in what the store does not know.
    if (m_mode == Mode::Offset)
        return !m_times.has_offset || m_times.offset != *m_offset;
    const auto unchanged = [this](const std::optional<elea::bridge::Moment> &moment) {
        return moment && same(*moment, *changedFrom(moment));
    };
    return undated() > 0 || !unchanged(first()) || !unchanged(last());
}

void CaptureTimes::ask(const QList<qint64> &keys)
{
    ++m_generation;
    m_keys = keys;
    m_times = {};
    m_problem = PhotoLibrary::Problem::None;
    m_status = m_library && !keys.isEmpty() ? Status::Asking : Status::None;
    emit changed();
    if (m_status == Status::None)
        return;
    const elea::bridge::Library *bridge = &m_library->bridge();
    PhotoLibrary *library = m_library;
    library->workers().start([bridge, library, self = QPointer<CaptureTimes>(this), keys, generation = m_generation] {
        auto result = std::make_shared<elea::bridge::CaptureTimes>(
            bridge->capture_times(toRust(toKeys(keys))));
        // The library outlives its workers; this object may not.
        QMetaObject::invokeMethod(
            library, [self, result, generation] {
                if (self && self->m_generation == generation)
                    self->setResult(*result);
            },
            Qt::QueuedConnection);
    });
}

QList<qint64> CaptureTimes::keys() const
{
    return m_keys;
}

QString CaptureTimes::readable() const
{
    const auto time = timeOfDay(m_time);
    return time ? timeOfDayText(*time) : m_time;
}

QList<qint64> CaptureTimes::affected() const
{
    return m_mode == Mode::Set ? m_keys : QList<qint64>(m_times.dated.begin(), m_times.dated.end());
}

void CaptureTimes::setResult(const elea::bridge::CaptureTimes &result)
{
    m_problem = toProblem(result.error);
    m_status = m_problem == PhotoLibrary::Problem::None ? Status::Ready : Status::Failed;
    m_times = m_status == Status::Ready ? result : elea::bridge::CaptureTimes{};
    const auto from = first();
    const QDateTime clock = from ? QDateTime::fromSecsSinceEpoch(from->local, QTimeZone::UTC) : QDateTime();
    m_mode = m_keys.size() == 1 || !from ? Mode::Set : Mode::Shift;
    m_day = clock.date();
    // The day of a scan may be known when its time is not.
    m_time = timeOfDayText(from ? clock.time() : QTime(12, 0));
    m_offset = m_times.has_offset ? std::optional(int(m_times.offset)) : std::nullopt;
    m_shift = 0;
    readOffsets();
    emit changed();
}
