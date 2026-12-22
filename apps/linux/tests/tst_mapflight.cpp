#include "mapflight.h"

#include <QSignalSpy>
#include <QTest>

#include <cmath>

namespace {

bool near(const QGeoCoordinate &a, const QGeoCoordinate &b)
{
    return std::abs(a.latitude() - b.latitude()) < 1e-9 && std::abs(a.longitude() - b.longitude()) < 1e-9;
}

// Web Mercator x and y, in pixels of a world 256 pixels wide at zoom 0.
QPointF pixels(const QGeoCoordinate &coordinate, qreal zoom)
{
    const qreal latitude = qDegreesToRadians(coordinate.latitude());
    const qreal size = 256 * std::exp2(zoom);
    return {(coordinate.longitude() + 180) / 360 * size,
            (1 - std::log(std::tan(latitude) + 1 / std::cos(latitude)) / M_PI) / 2 * size};
}

} // namespace

class TestMapFlight : public QObject
{
    Q_OBJECT

private slots:
    void startsAndEndsAtTheViewsItJoins()
    {
        MapFlight flight;
        const QGeoCoordinate from(48.74, 9.31);
        const QGeoCoordinate to(48.78, 9.18);
        flight.plan(from, 9, to, 12);
        QVERIFY(near(flight.center(), from));
        QCOMPARE(flight.zoomLevel(), 9.0);
        flight.setProgress(1);
        QVERIFY(near(flight.center(), to));
        QCOMPARE(flight.zoomLevel(), 12.0);
    }

    void keepsOnePointStillOnScreenWhileZooming()
    {
        MapFlight flight;
        const QGeoCoordinate from(48.74, 9.31);
        const QGeoCoordinate to(48.78, 9.18);
        flight.plan(from, 9, to, 12);
        // The point that holds still, from where both centers sit on screen relative to it.
        const qreal scale = std::exp2(-3.0);
        const QPointF start = pixels(from, 0);
        const QPointF end = pixels(to, 0);
        const QPointF still = (end - start * scale) / (1 - scale);
        const QPointF offset = (still - start) * std::exp2(9.0);
        for (const qreal progress : {0.25, 0.5, 0.75}) {
            flight.setProgress(progress);
            const QPointF now = (still - pixels(flight.center(), 0)) * std::exp2(flight.zoomLevel());
            QVERIFY2((now - offset).manhattanLength() < 1e-6, qPrintable(QString::number(progress)));
        }
    }

    void pansEvenlyWithoutAChangeOfZoom()
    {
        MapFlight flight;
        flight.plan({0, 10}, 5, {0, 20}, 5);
        flight.setProgress(0.5);
        QVERIFY(near(flight.center(), {0, 15}));
        QCOMPARE(flight.zoomLevel(), 5.0);
    }

    void crossesTheDateLineTheShortWay()
    {
        MapFlight flight;
        flight.plan({0, 170}, 3, {0, -170}, 3);
        flight.setProgress(0.5);
        QVERIFY(std::abs(std::abs(flight.center().longitude()) - 180) < 1e-9);
        flight.setProgress(0.75);
        QVERIFY(near(flight.center(), {0, -175}));
    }

    void keepsTheProgressWithinItsEnds()
    {
        MapFlight flight;
        flight.plan({10, 10}, 4, {20, 20}, 6);
        QSignalSpy changed(&flight, &MapFlight::changed);
        flight.setProgress(2);
        QCOMPARE(flight.progress(), 1.0);
        flight.setProgress(1);
        QCOMPARE(changed.count(), 1);
        flight.setProgress(-1);
        QCOMPARE(flight.zoomLevel(), 4.0);
    }

    void plansFromTheStart()
    {
        MapFlight flight;
        flight.plan({10, 10}, 4, {20, 20}, 6);
        flight.setProgress(1);
        flight.plan({30, 30}, 7, {40, 40}, 8);
        QCOMPARE(flight.progress(), 0.0);
        QVERIFY(near(flight.center(), {30, 30}));
    }
};

QTEST_MAIN(TestMapFlight)
#include "tst_mapflight.moc"
