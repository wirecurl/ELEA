#include "scrollmotion.h"

#include <QTest>

namespace {

constexpr qreal kView = 1000; // a notch moves 1000^(2/3) = 100 pixels
constexpr qreal kFrame = 1.0 / 60;

QWheelEvent notches(int count)
{
    return {{}, {}, {}, {0, -120 * count}, Qt::NoButton, Qt::NoModifier, Qt::NoScrollPhase, false};
}

QWheelEvent touchpad(Qt::ScrollPhase phase, int pixels)
{
    return {{}, {}, {0, -pixels}, {0, -pixels * 8}, Qt::NoButton, Qt::NoModifier, phase, false};
}

qreal settle(ScrollMotion &motion, qreal position, qreal maximum)
{
    for (int frame = 0; frame < 600 && motion.active(); ++frame)
        position = motion.advance(position, maximum, kFrame);
    return position;
}

} // namespace

class TestScrollMotion : public QObject
{
    Q_OBJECT

private slots:
    void aWheelNotchGlidesToWhereItPoints()
    {
        ScrollMotion motion;
        QCOMPARE(motion.wheel(notches(1), 0, 10'000, kView, 0), 0.0);
        QVERIFY(motion.active());
        const qreal first = motion.advance(0, 10'000, kFrame);
        QVERIFY(first > 0 && first < 100);
        QCOMPARE(settle(motion, first, 10'000), 100.0);
        QVERIFY(!motion.active());
    }

    void notchesAddUpWhileGliding()
    {
        ScrollMotion motion;
        motion.wheel(notches(1), 0, 10'000, kView, 0);
        const qreal position = motion.advance(0, 10'000, kFrame);
        motion.wheel(notches(2), position, 10'000, kView, 0);
        QCOMPARE(settle(motion, position, 10'000), 300.0);
    }

    void glidesStopAtTheEnds()
    {
        ScrollMotion motion;
        motion.wheel(notches(3), 0, 50, kView, 0);
        QCOMPARE(settle(motion, 0, 50), 50.0);
        motion.glide(-1e12, 50, 50);
        QCOMPARE(settle(motion, 50, 50), 0.0);
    }

    void aTouchpadMovesWithTheFingersAndCoasts()
    {
        ScrollMotion motion;
        qreal position = motion.wheel(touchpad(Qt::ScrollBegin, 0), 0, 10'000, kView, 0);
        for (int step = 1; step <= 5; ++step)
            position = motion.wheel(touchpad(Qt::ScrollUpdate, 20), position, 10'000, kView, step * 10'000'000);
        QCOMPARE(position, 100.0);
        QVERIFY(!motion.active());
        motion.wheel(touchpad(Qt::ScrollEnd, 0), position, 10'000, kView, 60'000'000);
        QVERIFY(motion.active());
        const qreal coasted = settle(motion, position, 10'000);
        QVERIFY(coasted > position + 100);
        QVERIFY(!motion.active());
    }

    void aSlowTouchpadDoesNotCoast()
    {
        ScrollMotion motion;
        qreal position = motion.wheel(touchpad(Qt::ScrollBegin, 0), 0, 10'000, kView, 0);
        position = motion.wheel(touchpad(Qt::ScrollUpdate, 1), position, 10'000, kView, 10'000'000);
        position = motion.wheel(touchpad(Qt::ScrollUpdate, 1), position, 10'000, kView, 60'000'000);
        motion.wheel(touchpad(Qt::ScrollEnd, 0), position, 10'000, kView, 90'000'000);
        QVERIFY(!motion.active());
    }

    void coastingStopsAtTheEnd()
    {
        ScrollMotion motion;
        motion.fling(5000);
        QCOMPARE(settle(motion, 0, 300), 300.0);
        QVERIFY(!motion.active());
    }

    void aTouchpadStopsAGlide()
    {
        ScrollMotion motion;
        motion.wheel(notches(1), 0, 10'000, kView, 0);
        motion.wheel(touchpad(Qt::ScrollBegin, 0), 0, 10'000, kView, 0);
        QVERIFY(!motion.active());
    }

    void stopEndsEveryMotion()
    {
        ScrollMotion motion;
        motion.fling(5000);
        motion.stop();
        QVERIFY(!motion.active());
        QCOMPARE(motion.advance(10, 300, kFrame), 10.0);
    }
};

QTEST_GUILESS_MAIN(TestScrollMotion)
#include "tst_scrollmotion.moc"
