#include "assets.h"
#include "photolibrary.h"
#include "screenawake.h"
#include "selection.h"
#include "slideshow.h"

#include <QMutex>
#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickImageProvider>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSignalSpy>
#include <QTemporaryDir>
#include <QTest>
#include <QtQml/QQmlExtensionPlugin>

#include <memory>

Q_IMPORT_QML_PLUGIN(EleaPlugin)

using namespace Qt::StringLiterals;

namespace {

rust::Vec<elea::bridge::AssetRow> photos(int count)
{
    rust::Vec<elea::bridge::AssetRow> rows;
    for (int key = 1; key <= count; ++key)
        rows.push_back({key, 1'797'681'600 - key * 60, 1'797'681'600 - key * 60, 1.5F, 0x808080, 0, 0, 0, 0});
    return rows;
}

// Has all pictures but those it is told not to.
class Pictures : public QQuickImageProvider
{
public:
    Pictures()
        : QQuickImageProvider(Image)
    {
    }

    QImage requestImage(const QString &id, QSize *, const QSize &requested) override
    {
        const QMutexLocker lock(&m_mutex);
        if (id.contains(u"/full/"_s) || id.contains(u"/kept/"_s))
            m_requested = requested;
        for (const QString &part : std::as_const(m_missing)) {
            if (id.contains(part))
                return {};
        }
        QImage image(30, 20, QImage::Format_RGB32);
        image.fill(Qt::gray);
        return image;
    }

    void miss(const QStringList &parts)
    {
        const QMutexLocker lock(&m_mutex);
        m_missing = parts;
    }

    QSize requested()
    {
        const QMutexLocker lock(&m_mutex);
        return m_requested;
    }

private:
    QMutex m_mutex;
    QStringList m_missing;
    QSize m_requested;
};

} // namespace

// The slideshow as it starts from a page of the app.
class TestSlideshowView : public QObject
{
    Q_OBJECT

private slots:
    void initTestCase()
    {
        QVERIFY(m_directory.isValid());
        // Where the settings are.
        qputenv("XDG_CONFIG_HOME", m_directory.filePath(u"config"_s).toUtf8());
    }

    void init()
    {
        QFile::remove(m_directory.filePath(u"config/tst_slideshowview/settings.ini"_s));
        m_library = std::make_unique<PhotoLibrary>(m_directory.filePath(u"data"_s), m_directory.filePath(u"cache"_s));
        PhotoLibrary::setInstance(m_library.get());
        m_engine = std::make_unique<QQmlEngine>();
        m_pictures = new Pictures;
        m_engine->addImageProvider(u"asset"_s, m_pictures);
        QQmlComponent component(m_engine.get());
        component.setData("import QtQuick\nimport Elea\n"
                          "Window { width: 1200; height: 800; visible: true; Shell { objectName: \"shell\"; anchors.fill: parent; focus: true } }",
                          {});
        m_window.reset(qobject_cast<QQuickWindow *>(component.create()));
        QVERIFY2(m_window, qPrintable(component.errorString()));
        m_shell = m_window->findChild<QQuickItem *>(u"shell"_s);
        QVERIFY(m_shell);
        QVERIFY(QTest::qWaitForWindowActive(m_window.get()));
        m_page = m_shell->property("page").value<QQuickItem *>();
        QVERIFY(m_page);
        m_assets = m_page->findChild<Assets *>();
        m_picked = m_page->findChild<Selection *>();
        m_viewer = m_page->findChild<QQuickItem *>(u"viewer"_s);
        m_timeline = m_page->findChild<QQuickItem *>(u"timeline"_s);
        QVERIFY(m_assets && m_picked && m_viewer && m_timeline);
        m_assets->setRows(photos(5));
    }

    void cleanup()
    {
        m_window.reset();
        m_engine.reset();
        m_library.reset();
    }

    void aKeyStartsItWithTheFirstInView()
    {
        QTest::keyClick(m_window.get(), Qt::Key_S);
        QVERIFY(view());
        QTRY_COMPARE(show()->shown(), 1);
        QCOMPARE(m_window->visibility(), QWindow::FullScreen);
        QVERIFY(m_page->property("viewing").toBool());
        // The page below takes no keys meanwhile.
        QTest::keyClick(m_window.get(), Qt::Key_A, Qt::ControlModifier);
        QVERIFY(!m_picked->active());
        // At the size of the screen, which the window has only later.
        QCOMPARE(m_pictures->requested(), m_window->screen()->size());
    }

    void startsFromTheKeyboardCursorOrThePickedOnes()
    {
        m_timeline->setProperty("selectedIndex", 2);
        begin();
        QTRY_COMPARE(show()->shown(), 3);
        end();
        m_picked->toggle(3);
        begin();
        QTRY_COMPARE(show()->shown(), 4);
        QTest::keyClick(m_window.get(), Qt::Key_Right);
        QTRY_COMPARE(show()->shown(), 5);
        end();
        m_picked->toggle(1);
        begin();
        QTRY_COMPARE(show()->shown(), 2);
        QTest::keyClick(m_window.get(), Qt::Key_Right);
        QTRY_COMPARE(show()->shown(), 4);
        QTRY_COMPARE(show()->upcoming(), 2);
        end();
        QVERIFY(m_picked->active());
        QCOMPARE(m_timeline->property("selectedIndex").toInt(), 3);
    }

    void theViewerIsAtTheLastOneAfterwards()
    {
        QVERIFY(QMetaObject::invokeMethod(m_viewer, "show", QVariant(1)));
        begin();
        QTRY_COMPARE(show()->shown(), 2);
        QTest::keyClick(m_window.get(), Qt::Key_Right);
        QTRY_COMPARE(show()->shown(), 3);
        QTest::keyClick(m_window.get(), Qt::Key_Right);
        QTRY_COMPARE(show()->shown(), 4);
        end();
        QVERIFY(m_viewer->property("active").toBool());
        QCOMPARE(m_viewer->property("index").toInt(), 3);
        // The keys are the viewer's again.
        QTest::keyClick(m_window.get(), Qt::Key_Left);
        QCOMPARE(m_viewer->property("index").toInt(), 2);
    }

    void allEntriesStartIt_data()
    {
        QTest::addColumn<QString>("name");
        // The button of the menu it is in, if it is in one.
        QTest::addColumn<QString>("menu");
        QTest::addColumn<bool>("viewed");
        QTest::addColumn<bool>("picked");
        QTest::newRow("page") << u"pageSlideshowButton"_s << QString() << false << false;
        QTest::newRow("viewer") << u"viewerSlideshowItem"_s << u"viewerMoreButton"_s << true << false;
        QTest::newRow("picked") << u"slideshowItem"_s << u"moreAction"_s << false << true;
    }

    void allEntriesStartIt()
    {
        QFETCH(const QString, name);
        QFETCH(const QString, menu);
        QFETCH(const bool, viewed);
        QFETCH(const bool, picked);
        if (viewed)
            QVERIFY(QMetaObject::invokeMethod(m_viewer, "show", QVariant(1)));
        if (picked)
            m_picked->toggle(1);
        for (const QString &step : {menu, name}) {
            if (step.isEmpty())
                continue;
            auto *button = m_page->findChild<QQuickItem *>(step);
            QVERIFY(button);
            QTRY_VERIFY(button->isVisible() && button->isEnabled());
            QVERIFY(QMetaObject::invokeMethod(button, "click"));
        }
        QVERIFY(view());
        QTRY_COMPARE(show()->shown(), viewed || picked ? 2 : 1);
    }

    void theWindowIsAsItWasAfterwards_data()
    {
        QTest::addColumn<QWindow::Visibility>("before");
        QTest::newRow("window") << QWindow::Windowed;
        QTest::newRow("maximised") << QWindow::Maximized;
        QTest::newRow("full screen") << QWindow::FullScreen;
    }

    void theWindowIsAsItWasAfterwards()
    {
        QFETCH(const QWindow::Visibility, before);
        m_window->setVisibility(before);
        begin();
        QCOMPARE(m_window->visibility(), QWindow::FullScreen);
        end();
        QCOMPARE(m_window->visibility(), before);
        // Also when the page goes away below it, as when the server signs the app out.
        begin();
        delete m_shell;
        QCOMPARE(m_window->visibility(), before);
    }

    void leavingFullScreenEndsIt()
    {
        m_window->showMaximized();
        begin();
        QTRY_VERIFY(view()->property("covering").toBool());
        // As the desktop does it, which decides what the window is then.
        m_window->showNormal();
        QTRY_VERIFY(!view());
        QCOMPARE(m_window->visibility(), QWindow::Windowed);
    }

    void aDesktopMayRefuseTheFullScreen()
    {
        begin();
        m_window->showNormal();
        QTest::qWait(700);
        QVERIFY(view());
        QTest::keyClick(m_window.get(), Qt::Key_Escape);
        QTRY_VERIFY(!view());
        QCOMPARE(m_window->visibility(), QWindow::Windowed);
    }

    void theScreenStaysOnOnlyWhileItPlays()
    {
        begin();
        auto *awake = view()->findChild<ScreenAwake *>();
        QVERIFY(awake);
        QVERIFY(awake->active());
        QTRY_VERIFY(show()->running());
        QTest::keyClick(m_window.get(), Qt::Key_Space);
        QVERIFY(!awake->active());
        QVERIFY(!show()->running());
        QTest::keyClick(m_window.get(), Qt::Key_Space);
        QVERIFY(awake->active());
        QVERIFY(show()->running());
        m_window->showMinimized();
        QVERIFY(!awake->active());
        QVERIFY(!show()->running());
        // Minimised, it goes on when the user is back.
        m_window->showFullScreen();
        QVERIFY(awake->active());
        m_assets->setRows({});
        QVERIFY(!awake->active());
    }

    void aClickPausesAndControlsKeepTheirClicks()
    {
        begin();
        QTRY_COMPARE(show()->shown(), 1);
        // It fades out where the controls are.
        QTRY_VERIFY(!m_shell->findChild<QQuickItem *>(u"dock"_s)->isVisible());
        QTest::mouseClick(m_window.get(), Qt::LeftButton, {}, QPoint(300, 300));
        QVERIFY(paused());
        QTest::mouseClick(m_window.get(), Qt::LeftButton, {}, middleOf(u"forth"_s));
        QTRY_COMPARE(show()->shown(), 2);
        QVERIFY(paused());
        // Clicked, a button leaves the space bar to the slideshow.
        QTest::keyClick(m_window.get(), Qt::Key_Space);
        QVERIFY(!paused());
        QCOMPARE(show()->shown(), 2);
        QTest::mouseClick(m_window.get(), Qt::LeftButton, {}, middleOf(u"close"_s));
        QTRY_VERIFY(!view());
    }

    void fingersStepEndAndCallTheControls()
    {
        begin();
        QTRY_COMPARE(show()->shown(), 1);
        swipe({600, 400}, {-200, 10});
        QTRY_COMPARE(show()->shown(), 2);
        swipe({600, 400}, {200, -10});
        QTRY_COMPARE(show()->shown(), 1);
        view()->setProperty("controlsShown", true);
        QTest::touchEvent(m_window.get(), m_finger.get()).press(1, {600, 400});
        QTest::touchEvent(m_window.get(), m_finger.get()).release(1, {600, 400});
        QVERIFY(!view()->property("controlsShown").toBool());
        QVERIFY(!paused());
        QTest::touchEvent(m_window.get(), m_finger.get()).press(1, {600, 400});
        QTest::touchEvent(m_window.get(), m_finger.get()).release(1, {600, 400});
        QVERIFY(view()->property("controlsShown").toBool());
        swipe({600, 300}, {10, 200});
        QTRY_VERIFY(!view());
    }

    void aFingerIsNoPointerThatMoves()
    {
        begin();
        QTRY_COMPARE(show()->shown(), 1);
        tap({600, 400});
        waitForFrames();
        QVERIFY(!controls());
        tap({300, 500});
        waitForFrames();
        QVERIFY(controls());
        tap({310, 505});
        waitForFrames();
        QVERIFY(!controls());
        QTest::touchEvent(m_window.get(), m_finger.get()).press(1, {600, 400});
        waitForFrames();
        for (int step = 1; step <= 4; ++step) {
            QTest::touchEvent(m_window.get(), m_finger.get()).move(1, {600 - 50 * step, 400});
            waitForFrames();
        }
        QTest::touchEvent(m_window.get(), m_finger.get()).release(1, {390, 400});
        QTRY_COMPARE(show()->shown(), 2);
        waitForFrames();
        QVERIFY(!controls());
        QTest::mouseMove(m_window.get(), QPoint(700, 300));
        QVERIFY(controls());
    }

    void aFingerThatRestsCallsAndHidesTheControls()
    {
        begin();
        QTRY_COMPARE(show()->shown(), 1);
        view()->setProperty("controlsShown", false);
        QPoint at(600, 400);
        for (const bool shown : {true, false, true}) {
            QTest::touchEvent(m_window.get(), m_finger.get()).press(1, at);
            waitForFrames();
            QTest::touchEvent(m_window.get(), m_finger.get()).release(1, at);
            QCOMPARE(controls(), shown);
            waitForFrames();
            QCOMPARE(controls(), shown);
            at += QPoint(40, 30);
        }
    }

    void theControlsAndThePointerHideWhenNothingMoves()
    {
        begin();
        QTRY_COMPARE(show()->shown(), 1);
        QTest::mouseMove(m_window.get(), QPoint(500, 300));
        QVERIFY(controls());
        QTRY_VERIFY_WITH_TIMEOUT(!controls(), 5000);
        QCOMPARE(m_window->cursor().shape(), Qt::BlankCursor);
        QTest::mouseMove(m_window.get(), QPoint(520, 300));
        QVERIFY(controls());
        QCOMPARE(m_window->cursor().shape(), Qt::ArrowCursor);
        // They stay below the pointer.
        QTest::mouseMove(m_window.get(), middleOf(u"pause"_s));
        QTest::qWait(3200);
        QVERIFY(controls());
        QTest::mouseMove(m_window.get(), QPoint(520, 300));
        QTRY_VERIFY_WITH_TIMEOUT(!controls(), 5000);
        // And at the keyboard's focus.
        QTest::keyClick(m_window.get(), Qt::Key_Tab);
        QVERIFY(controls());
        QTest::qWait(3200);
        QVERIFY(controls());
    }

    void tabStaysWithinTheControls()
    {
        begin();
        QTRY_COMPARE(show()->shown(), 1);
        const auto focused = [this] {
            const QQuickItem *item = m_window->activeFocusItem();
            return item ? item->objectName() : QString();
        };
        for (int round = 0; round < 2; ++round) {
            QCOMPARE(focused(), u"stage"_s);
            // Nothing is before the first photo, so there is no way back.
            for (const QString &name : {u"close"_s, u"pause"_s, u"forth"_s, u"time"_s}) {
                QTest::keyClick(m_window.get(), Qt::Key_Tab);
                QCOMPARE(focused(), name);
            }
            QTest::keyClick(m_window.get(), Qt::Key_Tab);
            QTRY_COMPARE(focused(), u"stage"_s);
        }
        QTest::keyClick(m_window.get(), Qt::Key_Backtab, Qt::ShiftModifier);
        QCOMPARE(focused(), u"time"_s);
        QTest::keyClick(m_window.get(), Qt::Key_Backtab, Qt::ShiftModifier);
        QCOMPARE(focused(), u"forth"_s);
    }

    void theTimeIsKept()
    {
        begin();
        QCOMPARE(show()->seconds(), 5);
        auto *time = view()->findChild<QQuickItem *>(u"time"_s);
        QVERIFY(time);
        QCOMPARE(time->property("displayText").toString(), u"5 s"_s);
        time->forceActiveFocus(Qt::TabFocusReason);
        QTest::keyClick(m_window.get(), Qt::Key_Space);
        QTRY_VERIFY(time->property("popup").value<QObject *>()->property("opened").toBool());
        QTest::keyClick(m_window.get(), Qt::Key_Down);
        QTest::keyClick(m_window.get(), Qt::Key_Return);
        QTRY_COMPARE(show()->seconds(), 10);
        // The keys are the slideshow's again.
        QTRY_VERIFY(view()->findChild<QQuickItem *>(u"stage"_s)->hasActiveFocus());
        QTest::keyClick(m_window.get(), Qt::Key_Space);
        QVERIFY(paused());
        end();
        begin();
        QCOMPARE(show()->seconds(), 10);
    }

    void oneFadesInOverTheOther()
    {
        begin();
        QTRY_COMPARE(show()->shown(), 1);
        QTRY_COMPARE(onScreen()->opacity(), 1.0);
        QTest::keyClick(m_window.get(), Qt::Key_Right);
        QTRY_COMPARE(show()->shown(), 2);
        QVERIFY(onScreen()->opacity() < 1);
        QCOMPARE(show()->under(), 1);
        QTRY_COMPARE(onScreen()->opacity(), 1.0);
        QTRY_COMPARE(show()->under(), -1);
    }

    void withReducedMotionNothingFades()
    {
        begin();
        QVERIFY(view()->setProperty("reducedMotion", true));
        QTRY_COMPARE(show()->shown(), 1);
        for (int step = 0; step < 3; ++step) {
            show()->next();
            QTRY_VERIFY(!show()->waiting());
            QCOMPARE(onScreen()->opacity(), 1.0);
            QTRY_COMPARE(show()->under(), -1);
        }
    }

    void whatIsMissingIsPassedOver()
    {
        m_pictures->miss({u"asset/2/"_s, u"2/"_s, u"/full/"_s});
        begin();
        QTRY_COMPARE(show()->shown(), 1);
        show()->next();
        QTRY_COMPARE(show()->shown(), 3);
        QVERIFY(!nothing()->isVisible());
    }

    void saysSoWhenNothingCanBeShown()
    {
        m_pictures->miss({u"/full/"_s, u"/kept/"_s});
        begin();
        QTRY_VERIFY(show()->stuck());
        QVERIFY(nothing()->isVisible());
        m_pictures->miss({});
        auto *retry = view()->findChild<QQuickItem *>(u"retry"_s);
        QVERIFY(retry && retry->isVisible());
        QVERIFY(QMetaObject::invokeMethod(retry, "click"));
        QTRY_COMPARE(show()->shown(), 1);
        QVERIFY(!nothing()->isVisible());
    }

private:
    QQuickItem *view() const
    {
        const auto *loader = m_page->findChild<QObject *>(u"slideshow"_s);
        return loader && loader->property("active").toBool() ? loader->property("item").value<QQuickItem *>() : nullptr;
    }

    Slideshow *show() const { return view() ? view()->property("show").value<Slideshow *>() : nullptr; }
    QQuickItem *onScreen() const { return view()->property("onScreen").value<QQuickItem *>(); }
    QQuickItem *nothing() const { return view()->findChild<QQuickItem *>(u"nothing"_s); }
    bool paused() const { return view()->property("paused").toBool(); }
    bool controls() const { return view()->property("controlsShown").toBool(); }

    void begin()
    {
        QTest::keyClick(m_window.get(), Qt::Key_S);
        QVERIFY(view());
    }

    void end()
    {
        QTest::keyClick(m_window.get(), Qt::Key_Escape);
        QTRY_VERIFY(!view());
    }

    QPoint middleOf(const QString &name) const
    {
        const auto *item = view()->findChild<QQuickItem *>(name);
        return item ? item->mapToScene(QPointF(item->width() / 2, item->height() / 2)).toPoint() : QPoint();
    }

    // Qt moves the pointer below a finger only with a frame.
    void waitForFrames()
    {
        for (int frame = 0; frame < 2; ++frame) {
            QSignalSpy shown(m_window.get(), &QQuickWindow::frameSwapped);
            m_window->update();
            QVERIFY(shown.count() > 0 || shown.wait());
        }
    }

    void tap(QPoint at)
    {
        QTest::touchEvent(m_window.get(), m_finger.get()).press(1, at);
        QTest::touchEvent(m_window.get(), m_finger.get()).release(1, at);
    }

    void swipe(QPoint from, QPoint by)
    {
        QTest::touchEvent(m_window.get(), m_finger.get()).press(1, from);
        for (int step = 1; step <= 8; ++step)
            QTest::touchEvent(m_window.get(), m_finger.get()).move(1, from + by * step / 8);
        QTest::touchEvent(m_window.get(), m_finger.get()).release(1, from + by);
    }

    QTemporaryDir m_directory;
    std::unique_ptr<QPointingDevice> m_finger{QTest::createTouchDevice()};
    std::unique_ptr<PhotoLibrary> m_library;
    std::unique_ptr<QQmlEngine> m_engine;
    std::unique_ptr<QQuickWindow> m_window;
    // Of the engine and of the window.
    Pictures *m_pictures = nullptr;
    QQuickItem *m_shell = nullptr;
    QQuickItem *m_page = nullptr;
    Assets *m_assets = nullptr;
    Selection *m_picked = nullptr;
    QQuickItem *m_viewer = nullptr;
    QQuickItem *m_timeline = nullptr;
};

QTEST_MAIN(TestSlideshowView)
#include "tst_slideshowview.moc"
