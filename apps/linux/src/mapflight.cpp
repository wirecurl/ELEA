#include "mapflight.h"

#include <algorithm>
#include <cmath>
#include <numbers>

namespace {

// Beyond this the projection runs off to infinity; maps stop here too.
constexpr qreal kMaxLatitude = 85.05112878;

QPointF project(const QGeoCoordinate &coordinate)
{
    const qreal latitude = std::clamp(coordinate.latitude(), -kMaxLatitude, kMaxLatitude) * std::numbers::pi / 180;
    return {(coordinate.longitude() + 180) / 360,
            (1 - std::log(std::tan(latitude) + 1 / std::cos(latitude)) / std::numbers::pi) / 2};
}

QGeoCoordinate unproject(QPointF point)
{
    const qreal x = point.x() - std::floor(point.x());
    return {std::atan(std::sinh(std::numbers::pi * (1 - 2 * point.y()))) * 180 / std::numbers::pi, x * 360 - 180};
}

} // namespace

MapFlight::MapFlight(QObject *parent)
    : QObject(parent)
{
}

void MapFlight::plan(const QGeoCoordinate &fromCenter, qreal fromZoom, const QGeoCoordinate &toCenter, qreal toZoom)
{
    m_from = project(fromCenter);
    m_to = project(toCenter);
    // The short way round, across the date line if need be.
    if (m_to.x() - m_from.x() > 0.5)
        m_to.rx() -= 1;
    else if (m_to.x() - m_from.x() < -0.5)
        m_to.rx() += 1;
    m_fromZoom = fromZoom;
    m_toZoom = toZoom;
    m_progress = 0;
    emit changed();
}

qreal MapFlight::progress() const
{
    return m_progress;
}

void MapFlight::setProgress(qreal progress)
{
    progress = std::clamp(progress, 0.0, 1.0);
    if (progress == m_progress)
        return;
    m_progress = progress;
    emit changed();
}

QGeoCoordinate MapFlight::center() const
{
    // With the scale s(t) = 2^-(zoom(t) - fromZoom), the point that holds still gives
    // center(t) = from + (to - from) * (1 - s(t)) / (1 - s(1)).
    const qreal zoomChange = m_toZoom - m_fromZoom;
    const qreal share = std::abs(zoomChange) < 1e-6
        ? m_progress
        : (1 - std::exp2(-zoomChange * m_progress)) / (1 - std::exp2(-zoomChange));
    return unproject(m_from + (m_to - m_from) * share);
}

qreal MapFlight::zoomLevel() const
{
    return m_fromZoom + (m_toZoom - m_fromZoom) * m_progress;
}
