#include "placeclusters.h"

#include <QGeoCoordinate>
#include <QSignalSpy>
#include <QTest>

using namespace Qt::StringLiterals;

namespace {

QVariantMap place(const QString &name, int count, qint64 cover, double latitude, double longitude)
{
    return {{u"city"_s, u"key of "_s + name}, {u"name"_s, name}, {u"count"_s, count}, {u"cover"_s, cover}, {u"latitude"_s, latitude}, {u"longitude"_s, longitude}};
}

QVariantMap unlocated(const QString &name, int count)
{
    return {{u"name"_s, name}, {u"count"_s, count}, {u"cover"_s, 99}};
}

QStringList names(const QVariantList &clusters)
{
    QStringList result;
    for (const QVariant &cluster : clusters)
        result.append(cluster.toMap().value(u"names"_s).toStringList().join(u'+'));
    return result;
}

const QVariantMap esslingen = place(u"Esslingen"_s, 10, 1, 48.74, 9.31);
const QVariantMap stuttgart = place(u"Stuttgart"_s, 30, 2, 48.78, 9.18);
const QVariantMap lisbon = place(u"Lisbon"_s, 5, 3, 38.72, -9.14);

} // namespace

class TestPlaceClusters : public QObject
{
    Q_OBJECT

private slots:
    void mergesNearbyPlacesUntilZoomedIn()
    {
        PlaceClusters clusters;
        clusters.setPlaces({esslingen, lisbon, stuttgart});
        clusters.setZoomLevel(4);
        QCOMPARE(names(clusters.clusters()), (QStringList{u"Stuttgart+Esslingen"_s, u"Lisbon"_s}));
        clusters.setZoomLevel(14);
        QCOMPARE(names(clusters.clusters()), (QStringList{u"Stuttgart"_s, u"Esslingen"_s, u"Lisbon"_s}));
        clusters.setZoomLevel(0);
        QCOMPARE(names(clusters.clusters()), QStringList{u"Stuttgart+Esslingen+Lisbon"_s});
    }

    void showsTheMostPhotographedPlace()
    {
        PlaceClusters clusters;
        clusters.setPlaces({esslingen, stuttgart});
        clusters.setZoomLevel(4);
        const QVariantMap cluster = clusters.clusters().value(0).toMap();
        QCOMPARE(cluster.value(u"count"_s).toInt(), 40);
        QCOMPARE(cluster.value(u"cover"_s).toLongLong(), 2);
        QCOMPARE(cluster.value(u"city"_s).toString(), u"key of Stuttgart"_s);
        QCOMPARE(cluster.value(u"coordinate"_s).value<QGeoCoordinate>(), QGeoCoordinate(48.78, 9.18));
        const auto region = cluster.value(u"region"_s).value<QGeoRectangle>();
        QVERIFY(region.contains(QGeoCoordinate(48.74, 9.31)));
        QVERIFY(region.contains(QGeoCoordinate(48.78, 9.18)));
    }

    void mergesAcrossTheAntimeridian()
    {
        PlaceClusters clusters;
        clusters.setPlaces({place(u"East"_s, 2, 1, -16.5, 179.99), place(u"West"_s, 1, 2, -16.5, -179.99)});
        clusters.setZoomLevel(10);
        QCOMPARE(names(clusters.clusters()), QStringList{u"East+West"_s});
    }

    void leavesOutPlacesWithoutALocation()
    {
        PlaceClusters clusters;
        clusters.setPlaces({unlocated(u"Nowhere"_s, 100), lisbon});
        QCOMPARE(names(clusters.clusters()), QStringList{u"Lisbon"_s});
        QVERIFY(clusters.region().contains(QGeoCoordinate(38.72, -9.14)));

        clusters.setPlaces({unlocated(u"Nowhere"_s, 100)});
        QCOMPARE(clusters.clusters(), QVariantList());
        QVERIFY(!clusters.region().isValid());
    }

    void spansEveryPlaceAndNeverAPoint()
    {
        PlaceClusters clusters;
        clusters.setPlaces({lisbon});
        QVERIFY(clusters.region().width() > 0.0199);
        QVERIFY(clusters.region().height() > 0.0199);
        QCOMPARE(clusters.region().center(), QGeoCoordinate(38.72, -9.14));

        clusters.setPlaces({esslingen, lisbon});
        QVERIFY(clusters.region().contains(QGeoCoordinate(48.74, 9.31)));
        QVERIFY(clusters.region().contains(QGeoCoordinate(38.72, -9.14)));
    }

    void holdsStillWithinAZoomLevel()
    {
        PlaceClusters clusters;
        clusters.setPlaces({esslingen, stuttgart});
        clusters.setZoomLevel(10.1);
        QSignalSpy changed(&clusters, &PlaceClusters::clustersChanged);
        clusters.setZoomLevel(10.9);
        QCOMPARE(changed.count(), 0);
        clusters.setZoomLevel(4.2);
        QCOMPARE(changed.count(), 1);
    }

    void widerSpacingMergesMore()
    {
        PlaceClusters clusters;
        clusters.setPlaces({esslingen, stuttgart});
        clusters.setZoomLevel(10);
        QCOMPARE(clusters.clusters().size(), 2);
        clusters.setSpacing(2000);
        QCOMPARE(clusters.clusters().size(), 1);
    }
};

QTEST_GUILESS_MAIN(TestPlaceClusters)
#include "tst_placeclusters.moc"
