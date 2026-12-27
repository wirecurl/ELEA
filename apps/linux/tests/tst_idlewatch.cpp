#include "idlewatch.h"

#include <QSignalSpy>
#include <QTest>
#include <QWindow>

using namespace std::chrono_literals;

class TestIdleWatch : public QObject
{
    Q_OBJECT

private slots:
    void isOverOnceNobodyWasThereForLongEnough()
    {
        IdleWatch watch(200ms, 1h);
        const QSignalSpy over(&watch, &IdleWatch::over);
        QTest::qWait(300);
        QCOMPARE(over.size(), 0);
        watch.start();
        QTRY_COMPARE(over.size(), 1);
        QTest::qWait(300);
        QCOMPARE(over.size(), 1);
    }

    void aTouchPutsItOffAndIsToldNowAndThen()
    {
        IdleWatch watch(1s, 200ms);
        const QSignalSpy over(&watch, &IdleWatch::over);
        const QSignalSpy touched(&watch, &IdleWatch::touched);
        watch.start();
        for (int i = 0; i < 30; ++i) {
            QTest::qWait(50);
            watch.touch();
        }
        QCOMPARE(over.size(), 0);
        QVERIFY2(touched.size() >= 2 && touched.size() <= 8, qPrintable(QString::number(touched.size())));
        QTRY_COMPARE(over.size(), 1);
    }

    void aKeyCountsAsATouch()
    {
        IdleWatch watch(1h, 0ms);
        const QSignalSpy touched(&watch, &IdleWatch::touched);
        QWindow window;
        window.show();
        QVERIFY(QTest::qWaitForWindowExposed(&window));
        QTest::keyClick(&window, Qt::Key_Right);
        QCOMPARE(touched.size(), 0);
        watch.start();
        QTest::keyClick(&window, Qt::Key_Right);
        QVERIFY(!touched.isEmpty());
        watch.stop();
        const qsizetype before = touched.size();
        QTest::keyClick(&window, Qt::Key_Right);
        QCOMPARE(touched.size(), before);
    }

    // As after the computer has slept: nothing ran meanwhile, and the touch must not put off what is due.
    void aTouchThatComesTooLateEndsIt()
    {
        IdleWatch watch(100ms, 0ms);
        const QSignalSpy over(&watch, &IdleWatch::over);
        const QSignalSpy touched(&watch, &IdleWatch::touched);
        watch.start();
        QTest::qSleep(150);
        watch.touch();
        QCOMPARE(over.size(), 1);
        QCOMPARE(touched.size(), 0);
    }
};

QTEST_MAIN(TestIdleWatch)
#include "tst_idlewatch.moc"
