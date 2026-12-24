#include "corrections.h"

#include <QThreadPool>

#include <cmath>
#include <memory>

using namespace Qt::StringLiterals;

namespace {

using elea::bridge::CorrectionKind;

elea::bridge::Correction toCorrection(CorrectionKind kind)
{
    elea::bridge::Correction correction{};
    correction.kind = kind;
    return correction;
}

// About ten centimetres; what a click on the map says beyond that is noise.
double rounded(double degrees)
{
    return std::round(degrees * 1e6) / 1e6;
}

} // namespace

Corrections::Corrections(QObject *parent)
    : QObject(parent)
{
}

bool Corrections::busy() const
{
    return m_busy;
}

void Corrections::correctTime(CaptureTimes *times)
{
    if (const auto correction = times ? times->correction() : std::nullopt)
        correct(Change::Time, times->affected(), *correction);
}

void Corrections::resetTime(const QList<qint64> &keys)
{
    correct(Change::OriginalTime, keys, toCorrection(CorrectionKind::OriginalTime));
}

void Corrections::setLocation(const QList<qint64> &keys, const QGeoCoordinate &at)
{
    if (!at.isValid())
        return;
    auto correction = toCorrection(CorrectionKind::Location);
    correction.latitude = rounded(at.latitude());
    correction.longitude = rounded(at.longitude());
    correct(Change::Location, keys, correction);
}

void Corrections::removeLocation(const QList<qint64> &keys)
{
    correct(Change::NoLocation, keys, toCorrection(CorrectionKind::NoLocation));
}

void Corrections::resetLocation(const QList<qint64> &keys)
{
    correct(Change::OriginalLocation, keys, toCorrection(CorrectionKind::OriginalLocation));
}

void Corrections::undo(const QString &undo)
{
    start<elea::bridge::Outcome>(
        [commands = undo.split(u',', Qt::SkipEmptyParts)](const elea::bridge::Library &library) {
            rust::Vec<rust::String> list;
            for (const QString &command : commands) {
                const QByteArray id = command.toUtf8();
                list.push_back(rust::String(id.constData(), size_t(id.size())));
            }
            return library.undo_corrections(std::move(list));
        },
        [](Corrections &self, const elea::bridge::Outcome &outcome) {
            const PhotoLibrary::Problem problem = toProblem(outcome.error);
            if (problem == PhotoLibrary::Problem::None)
                emit self.undone();
            else
                emit self.failed(problem, toQString(outcome.message));
        });
}

void Corrections::correct(Change change, const QList<qint64> &keys, const elea::bridge::Correction &correction)
{
    start<elea::bridge::Corrected>(
        [keys, correction](const elea::bridge::Library &library) {
            return library.correct(toRust(toKeys(keys)), correction);
        },
        [change](Corrections &self, const elea::bridge::Corrected &corrected) { self.setResult(change, corrected); });
}

void Corrections::setResult(Change change, const elea::bridge::Corrected &corrected)
{
    const PhotoLibrary::Problem problem = toProblem(corrected.error);
    const QString details = toQString(corrected.message);
    if (corrected.count == 0) {
        emit failed(problem, details);
        return;
    }
    QStringList commands;
    for (const rust::String &command : corrected.commands)
        commands.append(toQString(command));
    emit done(change, int(corrected.count), commands.join(u','), problem, details);
    if (corrected.left_out > 0 && m_library)
        emit m_library->photosLeftOut(int(corrected.left_out));
}

template<typename Result>
void Corrections::start(std::function<Result(const elea::bridge::Library &)> call,
                        std::function<void(Corrections &, const Result &)> then)
{
    if (!m_library || m_busy)
        return;
    m_busy = true;
    emit busyChanged();
    const elea::bridge::Library *bridge = &m_library->bridge();
    PhotoLibrary *library = m_library;
    library->workers().start([bridge, library, self = QPointer<Corrections>(this), call = std::move(call),
                              then = std::move(then)] {
        auto result = std::make_shared<Result>(call(*bridge));
        // The library outlives its workers; this object may not.
        QMetaObject::invokeMethod(
            library, [self, result, then] {
                if (!self)
                    return;
                self->m_busy = false;
                emit self->busyChanged();
                then(*self, *result);
            },
            Qt::QueuedConnection);
    });
}
