#pragma once

#include <QGeoCoordinate>
#include <QObject>
#include <QPointF>
#include <QtQml/qqmlregistration.h>

// The way a map camera moves from one view to another. It zooms as if around the one point that
// sits at the same place on screen in both views, so a place the map zooms into grows where it is
// instead of rushing in at the end.
class MapFlight : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    // From 0 at the start to 1 at the end.
    Q_PROPERTY(qreal progress READ progress WRITE setProgress NOTIFY changed)
    Q_PROPERTY(QGeoCoordinate center READ center NOTIFY changed)
    Q_PROPERTY(qreal zoomLevel READ zoomLevel NOTIFY changed)

public:
    explicit MapFlight(QObject *parent = nullptr);

    // Sets the ends of the flight and puts it at its start.
    Q_INVOKABLE void plan(const QGeoCoordinate &fromCenter, qreal fromZoom, const QGeoCoordinate &toCenter,
                          qreal toZoom);

    qreal progress() const;
    void setProgress(qreal progress);
    QGeoCoordinate center() const;
    qreal zoomLevel() const;

signals:
    void changed();

private:
    // Web Mercator, the world being a unit square.
    QPointF m_from;
    QPointF m_to;
    qreal m_fromZoom = 0;
    qreal m_toZoom = 0;
    qreal m_progress = 0;
};
