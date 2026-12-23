#include "faceframes.h"

#include <QTest>

#include <algorithm>
#include <cmath>

using namespace Qt::StringLiterals;

namespace {

constexpr QRectF kBounds(0, 0, 1000, 800);
constexpr QSizeF kTag(80, 24);
constexpr QRectF kPhoto(100, 50, 1000, 500);

QVariantMap tagged(const QString &id, const QRectF &frame, const QSizeF &tag = kTag, int rank = 0)
{
    return {{u"id"_s, id}, {u"frame"_s, frame}, {u"tag"_s, tag}, {u"rank"_s, rank}};
}

double shared(const QRectF &one, const QRectF &other)
{
    const QRectF both = one.intersected(other);
    return both.width() * both.height();
}

bool isOnPhoto(const QRectF &place)
{
    return place.left() >= 0 && place.top() >= 0 && place.right() <= 1 + 1e-9 && place.bottom() <= 1 + 1e-9
        && place.width() >= 0.005 && place.height() >= 0.005;
}

bool isNear(const QRectF &place, const QRectF &expected)
{
    const auto close = [](double one, double other) { return std::abs(one - other) < 1e-6; };
    const bool same = close(place.left(), expected.left()) && close(place.top(), expected.top())
        && close(place.width(), expected.width()) && close(place.height(), expected.height());
    if (!same)
        qWarning() << place << "is not" << expected;
    return same;
}

} // namespace

// As apps/web/src/lib/face-tags.test.ts and face-frame.test.ts, whose places these are to match.
class TestFaceFrames : public QObject
{
    Q_OBJECT

private slots:
    void placesAreWhereThePhotoShowsThem()
    {
        QCOMPARE(FaceFrames::onPhoto({0.5, 0.25, 0.1, 0.2}, {-100, 50, 2000, 1000}), QRectF(900, 300, 200, 200));
        QCOMPARE(FaceFrames::within({-5, 5, 10, 10}, kBounds), QRectF(0, 5, 5, 10));
        QVERIFY(FaceFrames::within({-20, 5, 10, 10}, kBounds).isEmpty());
    }

    void aTagGoesUnderItsFaceAndOverOneAtTheFoot()
    {
        for (const auto &[frame, expected] : {std::pair(QRectF(400, 300, 100, 120), QRectF(410, 426, 80, 24)),
                                              std::pair(QRectF(400, 680, 100, 120), QRectF(410, 650, 80, 24))}) {
            QCOMPARE(FaceFrames::placeTags({tagged(u"a"_s, frame)}, kBounds)[u"a"_s].toRectF(), expected);
            QCOMPARE(FaceFrames::tagBeside(frame, kTag, kBounds), expected);
        }
    }

    void aTagStaysInThePicture()
    {
        for (const QRectF &frame : {QRectF(-60, 300, 70, 90), QRectF(980, 300, 70, 90), QRectF(0, 0, 40, 50),
                                    QRectF(960, 750, 60, 90), QRectF(-500, -500, 2000, 1800)}) {
            const QVariantMap placed = FaceFrames::placeTags({tagged(u"a"_s, frame)}, kBounds);
            QVERIFY(placed.contains(u"a"_s));
            QVERIFY(kBounds.contains(placed[u"a"_s].toRectF()));
            QVERIFY(kBounds.contains(FaceFrames::tagBeside(frame, kTag, kBounds)));
        }
    }

    void tagsMakeWayForFacesAndForOneAnother()
    {
        // The place under the upper face is taken by the lower one.
        const QRectF upper(400, 200, 100, 120);
        const QRectF lower(395, 322, 110, 120);
        const QVariantMap placed = FaceFrames::placeTags({tagged(u"a"_s, upper), tagged(u"b"_s, lower)}, kBounds);
        const QRectF a = placed[u"a"_s].toRectF();
        const QRectF b = placed[u"b"_s].toRectF();
        QVERIFY(!a.isEmpty() && !b.isEmpty());
        QCOMPARE(shared(a, b), 0.0);
        QVERIFY(shared(a, lower) < 80 * 24 * 0.12);
        QVERIFY(shared(b, upper) < 80 * 24 * 0.12);
    }

    void withoutRoomTheNamedComeFirst()
    {
        constexpr QRectF narrow(0, 0, 120, 60);
        const QVariantMap placed = FaceFrames::placeTags({tagged(u"unnamed"_s, {0, 0, 60, 30}, {110, 24}, 2),
                                                          tagged(u"named"_s, {60, 0, 60, 30}, {110, 24})},
                                                         narrow);
        QCOMPARE(placed.keys(), QStringList{u"named"_s});
        QVERIFY(FaceFrames::placeTags({tagged(u"a"_s, {0, 0, 60, 30}, {121, 24})}, narrow).isEmpty());
        QVERIFY(FaceFrames::placeTags({tagged(u"a"_s, {0, 0, 60, 30}, {0, 0})}, narrow).isEmpty());
    }

    void aCrowdIsMostlyNamedWithoutOneTagOverAnother()
    {
        QVariantList crowd;
        for (int index = 0; index < 40; ++index)
            crowd.append(tagged(QString::number(index), QRectF(index % 8 * 120 + 10, index / 8 * 150 + 10, 70, 85)));
        const QVariantList placed = FaceFrames::placeTags(crowd, kBounds).values();
        QVERIFY(placed.size() > 30);
        for (qsizetype one = 0; one < placed.size(); ++one) {
            for (qsizetype other = one + 1; other < placed.size(); ++other)
                QCOMPARE(shared(placed[one].toRectF(), placed[other].toRectF()), 0.0);
        }
    }

    void aFrameGoesAroundThePointAndStaysOnThePhoto()
    {
        QVERIFY(isNear(FaceFrames::frameAt({600, 300}, kPhoto), {0.456, 0.39, 0.088, 0.22}));
        for (const QPointF &point : {QPointF(100, 50), QPointF(1100, 550), QPointF(-500, 9000)})
            QVERIFY(isOnPhoto(FaceFrames::frameAt(point, kPhoto)));
        const QRectF small = FaceFrames::frameAt({30, 30}, {0, 0, 60, 60});
        QVERIFY(std::max(small.width(), small.height()) <= 1.0 / 3 + 1e-9);
    }

    void aFrameFitsTinyAndVeryWidePhotos()
    {
        for (const QRectF &photo : {QRectF(0, 0, 4, 4), QRectF(0, 300, 1000, 9), QRectF(500, 0, 7, 700)}) {
            QVERIFY(isOnPhoto(FaceFrames::frameAt(photo.center(), photo)));
            const QRectF drawn = FaceFrames::frameBetween(photo.topLeft(), photo.center(), photo);
            QVERIFY(isOnPhoto(drawn));
            QVERIFY(isOnPhoto(FaceFrames::moved(drawn, {900, 900}, photo)));
            QVERIFY(isOnPhoto(FaceFrames::resized(drawn, Qt::BottomRightCorner, {-900, -900}, photo)));
            QVERIFY(isOnPhoto(FaceFrames::grown(drawn, {-900, 900}, photo)));
        }
    }

    void aFrameGoesToTheMiddleOfWhatIsSeen()
    {
        const QRectF place = FaceFrames::frameInMiddle({-3000, 0, 4000, 2000}, {0, 0, 800, 600});
        QVERIFY(std::abs(place.center().x() - 3400.0 / 4000) < 1e-6);
        QVERIFY(std::abs(place.center().y() - 300.0 / 2000) < 1e-6);
    }

    void aFrameIsDrawnFromAnyCorner()
    {
        QVERIFY(isNear(FaceFrames::frameBetween({300, 250}, {200, 150}, kPhoto), {0.1, 0.2, 0.1, 0.2}));
        QVERIFY(isNear(FaceFrames::frameBetween({1000, 500}, {5000, 5000}, kPhoto), {0.9, 0.9, 0.1, 0.1}));
        const QRectF dot = FaceFrames::frameBetween({1100, 550}, {1100, 550}, kPhoto);
        QVERIFY(dot.width() * kPhoto.width() >= 16 - 1e-6 && dot.height() * kPhoto.height() >= 16 - 1e-6);
        QVERIFY(isOnPhoto(dot));
    }

    void aFrameMovesResizesAndGrowsWithinThePhoto()
    {
        constexpr QRectF place(0.4, 0.4, 0.1, 0.2);
        QVERIFY(isNear(FaceFrames::moved(place, {100, -50}, kPhoto), {0.5, 0.3, 0.1, 0.2}));
        QVERIFY(isNear(FaceFrames::moved(place, {9000, 9000}, kPhoto), {0.9, 0.8, 0.1, 0.2}));

        QVERIFY(isNear(FaceFrames::resized(place, Qt::TopLeftCorner, {-100, -50}, kPhoto), {0.3, 0.3, 0.2, 0.3}));
        QVERIFY(isNear(FaceFrames::resized(place, Qt::BottomRightCorner, {100, 50}, kPhoto), {0.4, 0.4, 0.2, 0.3}));
        // Dragged past the opposite corner it stops at its smallest.
        QVERIFY(isNear(FaceFrames::resized(place, Qt::BottomLeftCorner, {900, -900}, kPhoto), {0.484, 0.4, 0.016, 0.032}));
        QVERIFY(isOnPhoto(FaceFrames::resized(place, Qt::TopRightCorner, {9000, -9000}, kPhoto)));

        QVERIFY(isNear(FaceFrames::grown(place, {100, 0}, kPhoto), {0.35, 0.4, 0.2, 0.2}));
        QVERIFY(isOnPhoto(FaceFrames::grown(place, {-9000, 9000}, kPhoto)));
    }
};

QTEST_GUILESS_MAIN(TestFaceFrames)
#include "tst_faceframes.moc"
