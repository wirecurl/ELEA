#include "placeclusters.h"

#include <QGeoCoordinate>

#include <algorithm>
#include <cmath>
#include <numbers>

using namespace Qt::StringLiterals;

namespace {

// Web Mercator, as the map tiles use it: the world is 256 pixels wide at zoom level 0.
constexpr double kTileSize = 256;
constexpr double kMercatorLimit = 85.05112878;
// A single place or a tight group still gets a region worth zooming to.
constexpr double kSmallestSpan = 0.02;

struct Pixel {
    double x;
    double y;
};

Pixel project(const QGeoCoordinate &coordinate, double worldSize)
{
    const double latitude = std::clamp(coordinate.latitude(), -kMercatorLimit, kMercatorLimit) * std::numbers::pi / 180;
    return {(coordinate.longitude() + 180) / 360 * worldSize,
            (1 - std::asinh(std::tan(latitude)) / std::numbers::pi) / 2 * worldSize};
}

QGeoRectangle widened(const QGeoRectangle &region)
{
    if (region.width() >= kSmallestSpan && region.height() >= kSmallestSpan)
        return region;
    return {region.center(), std::max(region.width(), kSmallestSpan), std::max(region.height(), kSmallestSpan)};
}

struct Cluster {
    QVariantMap first;
    QGeoCoordinate coordinate;
    Pixel pixel;
    int count;
    QStringList names;
    QGeoRectangle region;
};

} // namespace

PlaceClusters::PlaceClusters(QObject *parent)
    : QObject(parent)
{
}

QVariantList PlaceClusters::places() const
{
    return m_places;
}

void PlaceClusters::setPlaces(const QVariantList &places)
{
    if (m_places == places)
        return;
    m_places = places;
    QGeoRectangle region;
    for (const QVariant &place : std::as_const(m_places)) {
        const QVariantMap fields = place.toMap();
        if (!fields.contains(u"latitude"_s))
            continue;
        const QGeoCoordinate coordinate(fields.value(u"latitude"_s).toDouble(), fields.value(u"longitude"_s).toDouble());
        if (region.isValid())
            region.extendRectangle(coordinate);
        else
            region = QGeoRectangle(coordinate, coordinate);
    }
    m_region = region.isValid() ? widened(region) : QGeoRectangle();
    emit placesChanged();
    update();
}

qreal PlaceClusters::zoomLevel() const
{
    return m_zoomLevel;
}

void PlaceClusters::setZoomLevel(qreal zoomLevel)
{
    if (qFuzzyCompare(m_zoomLevel, zoomLevel))
        return;
    m_zoomLevel = zoomLevel;
    emit zoomLevelChanged();
    const int level = int(std::floor(zoomLevel));
    if (level != m_level) {
        m_level = level;
        update();
    }
}

qreal PlaceClusters::spacing() const
{
    return m_spacing;
}

void PlaceClusters::setSpacing(qreal spacing)
{
    if (qFuzzyCompare(m_spacing, spacing))
        return;
    m_spacing = spacing;
    emit spacingChanged();
    update();
}

QVariantList PlaceClusters::clusters() const
{
    return m_clusters;
}

QGeoRectangle PlaceClusters::region() const
{
    return m_region;
}

void PlaceClusters::update()
{
    QVariantList places = m_places;
    std::ranges::stable_sort(places, std::greater{}, [](const QVariant &place) { return place.toMap().value(u"count"_s).toInt(); });

    const double worldSize = kTileSize * std::exp2(m_level);
    std::vector<Cluster> clusters;
    for (const QVariant &place : std::as_const(places)) {
        const QVariantMap fields = place.toMap();
        if (!fields.contains(u"latitude"_s))
            continue;
        const QGeoCoordinate coordinate(fields.value(u"latitude"_s).toDouble(), fields.value(u"longitude"_s).toDouble());
        const Pixel pixel = project(coordinate, worldSize);
        const auto near = std::ranges::find_if(clusters, [&](const Cluster &cluster) {
            const double across = std::abs(cluster.pixel.x - pixel.x);
            // Across the antimeridian, the short way round.
            return std::hypot(std::min(across, worldSize - across), cluster.pixel.y - pixel.y) < m_spacing;
        });
        const int count = fields.value(u"count"_s).toInt();
        const QString name = fields.value(u"name"_s).toString();
        if (near == clusters.end()) {
            clusters.push_back({fields, coordinate, pixel, count, {name}, QGeoRectangle(coordinate, coordinate)});
        } else {
            near->count += count;
            near->names.append(name);
            near->region.extendRectangle(coordinate);
        }
    }

    QVariantList result;
    result.reserve(qsizetype(clusters.size()));
    for (const Cluster &cluster : clusters) {
        result.append(QVariantMap{{u"coordinate"_s, QVariant::fromValue(cluster.coordinate)},
                                  {u"cover"_s, cluster.first.value(u"cover"_s)},
                                  {u"count"_s, cluster.count},
                                  {u"city"_s, cluster.first.value(u"city"_s)},
                                  {u"names"_s, cluster.names},
                                  {u"region"_s, QVariant::fromValue(widened(cluster.region))}});
    }
    if (result == m_clusters)
        return;
    m_clusters = result;
    emit clustersChanged();
}
