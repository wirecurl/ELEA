#pragma once

#include <QGeoRectangle>
#include <QObject>
#include <QVariantList>
#include <QtQml/qqmlregistration.h>

// Groups places whose pins would overlap on a map at a zoom level, as a map of photos shows them:
// each cluster sits where its most photographed place is and shows that place's cover.
class PlaceClusters : public QObject
{
    Q_OBJECT
    QML_ELEMENT
    // As PhotoLibrary lists them; places without a location are left out.
    Q_PROPERTY(QVariantList places READ places WRITE setPlaces NOTIFY placesChanged)
    Q_PROPERTY(qreal zoomLevel READ zoomLevel WRITE setZoomLevel NOTIFY zoomLevelChanged)
    // Smallest distance in map pixels between two clusters.
    Q_PROPERTY(qreal spacing READ spacing WRITE setSpacing NOTIFY spacingChanged)
    // Each has the coordinate, city and cover of its first place, the names of all, their count and the region they span.
    Q_PROPERTY(QVariantList clusters READ clusters NOTIFY clustersChanged)
    // Spans every place with a location; invalid without one.
    Q_PROPERTY(QGeoRectangle region READ region NOTIFY placesChanged)

public:
    explicit PlaceClusters(QObject *parent = nullptr);

    QVariantList places() const;
    void setPlaces(const QVariantList &places);
    qreal zoomLevel() const;
    void setZoomLevel(qreal zoomLevel);
    qreal spacing() const;
    void setSpacing(qreal spacing);
    QVariantList clusters() const;
    QGeoRectangle region() const;

signals:
    void placesChanged();
    void zoomLevelChanged();
    void spacingChanged();
    void clustersChanged();

private:
    void update();

    QVariantList m_places;
    qreal m_zoomLevel = 0;
    // Clusters change only from one whole zoom level to the next, so they hold still while zooming.
    int m_level = 0;
    qreal m_spacing = 64;
    QVariantList m_clusters;
    QGeoRectangle m_region;
};
