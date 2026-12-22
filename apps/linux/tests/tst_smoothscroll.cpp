#include "smoothscroll.h"

#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickWindow>
#include <QTest>

#include <cmath>
#include <memory>

using namespace Qt::StringLiterals;

namespace {

QWheelEvent notch(int count, Qt::KeyboardModifiers modifiers = Qt::NoModifier)
{
    return {{100, 100}, {100, 100}, {}, {0, -120 * count}, Qt::NoButton, modifiers, Qt::NoScrollPhase, false};
}

} // namespace

class TestSmoothScroll : public QObject
{
    Q_OBJECT

private slots:
    void init()
    {
        m_window = std::make_unique<QQuickWindow>();
        m_window->resize(400, 300);
        QQmlComponent component(&m_engine);
        component.setData("import QtQuick\nFlickable { width: 400; height: 300; contentHeight: 2000; topMargin: 50 }", {});
        m_flickable.reset(qobject_cast<QQuickItem *>(component.create()));
        QVERIFY2(m_flickable, qPrintable(component.errorString()));
        m_flickable->setParentItem(m_window->contentItem());
        m_flickable->setProperty("contentY", -50);
        m_scroll.setFlickable(m_flickable.get());
        m_window->show();
        QVERIFY(QTest::qWaitForWindowExposed(m_window.get()));
    }

    void cleanup()
    {
        m_scroll.setFlickable(nullptr);
        m_flickable.reset();
        m_window.reset();
    }

    void glidesAsTheTimelineDoes()
    {
        QWheelEvent event = notch(1);
        QCoreApplication::sendEvent(m_flickable.get(), &event);
        QVERIFY(event.isAccepted());
        // A notch moves the visible height to the power of two thirds.
        const qreal expected = -50 + std::pow(300.0, 2.0 / 3.0);
        QTRY_VERIFY(std::abs(contentY() - expected) < 0.01);
    }

    void staysWithinTheContent()
    {
        QWheelEvent down = notch(100);
        QCoreApplication::sendEvent(m_flickable.get(), &down);
        QTRY_COMPARE(contentY(), 2000.0 - 300);
        QWheelEvent up = notch(-100);
        QCoreApplication::sendEvent(m_flickable.get(), &up);
        QTRY_COMPARE(contentY(), -50.0);
    }

    void leavesZoomingWheelsAlone()
    {
        QWheelEvent event = notch(1, Qt::ControlModifier);
        QCOMPARE(m_scroll.eventFilter(m_flickable.get(), &event), false);
    }

    void yieldsWhenSomethingElseMovesTheContent()
    {
        QWheelEvent event = notch(5);
        QCoreApplication::sendEvent(m_flickable.get(), &event);
        m_flickable->setProperty("contentY", 400);
        QTest::qWait(300);
        QCOMPARE(contentY(), 400.0);
    }

private:
    qreal contentY() const { return m_flickable->property("contentY").toReal(); }

    QQmlEngine m_engine;
    std::unique_ptr<QQuickWindow> m_window;
    std::unique_ptr<QQuickItem> m_flickable;
    SmoothScroll m_scroll;
};

QTEST_MAIN(TestSmoothScroll)
#include "tst_smoothscroll.moc"
