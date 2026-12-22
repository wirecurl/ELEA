#include "mousebackbutton.h"

#include <QQuickWindow>
#include <QSignalSpy>
#include <QTest>

#include <memory>

namespace {

// An item that takes every button, as a map or a control can.
class Greedy : public QQuickItem
{
public:
    explicit Greedy(QQuickItem *parent)
        : QQuickItem(parent)
    {
        setAcceptedMouseButtons(Qt::AllButtons);
    }

    int presses = 0;

protected:
    void mousePressEvent(QMouseEvent *event) override
    {
        ++presses;
        event->accept();
    }
};

} // namespace

class TestMouseBackButton : public QObject
{
    Q_OBJECT

private slots:
    void init()
    {
        m_window = std::make_unique<QQuickWindow>();
        m_window->resize(200, 200);
        m_button = new MouseBackButton(m_window->contentItem());
        m_greedy = new Greedy(m_window->contentItem());
        m_greedy->setSize({200, 200});
        m_window->show();
        QVERIFY(QTest::qWaitForWindowExposed(m_window.get()));
    }

    void cleanup()
    {
        m_window.reset();
    }

    void reportsTheBackButtonBeforeAnyItemTakesIt()
    {
        QSignalSpy pressed(m_button, &MouseBackButton::pressed);
        QTest::mouseClick(m_window.get(), Qt::BackButton, {}, {100, 100});
        QCOMPARE(pressed.count(), 1);
        QCOMPARE(m_greedy->presses, 0);
    }

    void countsEachPressOfAQuickDoubleClick()
    {
        QSignalSpy pressed(m_button, &MouseBackButton::pressed);
        QTest::mouseDClick(m_window.get(), Qt::BackButton, {}, {100, 100});
        QCOMPARE(pressed.count(), 2);
        QCOMPARE(m_greedy->presses, 0);
    }

    void leavesOtherButtonsToTheItems()
    {
        QSignalSpy pressed(m_button, &MouseBackButton::pressed);
        QTest::mouseClick(m_window.get(), Qt::LeftButton, {}, {100, 100});
        QTest::mouseClick(m_window.get(), Qt::ForwardButton, {}, {100, 100});
        QCOMPARE(pressed.count(), 0);
        QCOMPARE(m_greedy->presses, 2);
    }

    void staysQuietWhileDisabled()
    {
        QSignalSpy pressed(m_button, &MouseBackButton::pressed);
        m_button->setEnabled(false);
        QTest::mouseClick(m_window.get(), Qt::BackButton, {}, {100, 100});
        QCOMPARE(pressed.count(), 0);
        QCOMPARE(m_greedy->presses, 1);
    }

    void stopsWatchingAWindowItLeaves()
    {
        QSignalSpy pressed(m_button, &MouseBackButton::pressed);
        m_button->setParentItem(nullptr);
        QTest::mouseClick(m_window.get(), Qt::BackButton, {}, {100, 100});
        QCOMPARE(pressed.count(), 0);
        delete m_button;
    }

private:
    std::unique_ptr<QQuickWindow> m_window;
    MouseBackButton *m_button = nullptr;
    Greedy *m_greedy = nullptr;
};

QTEST_MAIN(TestMouseBackButton)
#include "tst_mousebackbutton.moc"
