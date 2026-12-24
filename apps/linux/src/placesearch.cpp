#include "placesearch.h"

#include "countries.h"

#include <QGeoCoordinate>
#include <QThreadPool>

#include <memory>

using namespace Qt::StringLiterals;

namespace {

constexpr int kDelayMs = 200;

} // namespace

QString placeLabel(const QString &city, const QString &region, const QString &countryCode)
{
    QStringList parts{city};
    // Of a city that is a state itself, such as Berlin.
    if (!region.isEmpty() && region != city)
        parts.append(region);
    parts.append(countryName(countryCode));
    return parts.join(u", "_s);
}

PlaceSearch::PlaceSearch(QObject *parent)
    : QObject(parent)
{
    m_delay.setSingleShot(true);
    m_delay.setInterval(kDelayMs);
    connect(&m_delay, &QTimer::timeout, this, &PlaceSearch::search);
}

QString PlaceSearch::text() const
{
    return m_text;
}

void PlaceSearch::setText(const QString &text)
{
    const bool same = text.trimmed() == m_text.trimmed();
    m_text = text;
    if (!same) {
        ++m_generation;
        const bool empty = text.trimmed().isEmpty();
        m_status = empty ? Status::None : Status::Searching;
        if (empty) {
            m_places.clear();
            m_delay.stop();
        } else {
            m_delay.start();
        }
    }
    emit changed();
}

PlaceSearch::Status PlaceSearch::status() const
{
    return m_status;
}

PhotoLibrary::Problem PlaceSearch::problem() const
{
    return m_problem;
}

QVariantList PlaceSearch::places() const
{
    return m_places;
}

void PlaceSearch::search()
{
    if (!m_library)
        return;
    const elea::bridge::Library *bridge = &m_library->bridge();
    PhotoLibrary *library = m_library;
    library->workers().start([bridge, library, self = QPointer<PlaceSearch>(this), name = m_text.toUtf8(),
                              generation = m_generation] {
        auto result = std::make_shared<elea::bridge::PlacesResult>(bridge->find_places(toRust(name), namesInGerman()));
        // The library outlives its workers; this object may not.
        QMetaObject::invokeMethod(
            library, [self, result, generation] {
                if (self && self->m_generation == generation)
                    self->setResult(*result);
            },
            Qt::QueuedConnection);
    });
}

void PlaceSearch::setResult(const elea::bridge::PlacesResult &result)
{
    m_problem = toProblem(result.error);
    m_status = m_problem == PhotoLibrary::Problem::None ? Status::Ready : Status::Failed;
    m_places.clear();
    for (const auto &place : result.places) {
        const QString label = placeLabel(toQString(place.city), toQString(place.region), toQString(place.country_code));
        m_places.append(QVariantMap{{u"label"_s, label},
                                    {u"coordinate"_s, QVariant::fromValue(QGeoCoordinate(place.latitude, place.longitude))}});
    }
    emit changed();
}
