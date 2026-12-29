#include "assets.h"
#include "comparison.h"
#include "nearbyphotos.h"
#include "photolibrary.h"
#include "selection.h"

#include <QQmlComponent>
#include <QQmlEngine>
#include <QQuickImageProvider>
#include <QQuickItem>
#include <QQuickWindow>
#include <QSignalSpy>
#include <QTemporaryDir>
#include <QTest>
#include <QWheelEvent>
#include <QtQml/QQmlExtensionPlugin>

#include <memory>

Q_IMPORT_QML_PLUGIN(EleaPlugin)

using namespace Qt::StringLiterals;

namespace {

constexpr quint32 kVideo = 1 << 1;
constexpr quint32 kAlbumOnly = 1 << 7;

rust::Vec<elea::bridge::AssetRow> photos(int count, const QHash<int, quint32> &flags = {})
{
    rust::Vec<elea::bridge::AssetRow> rows;
    for (int key = 1; key <= count; ++key)
        rows.push_back({key, 1'797'681'600 - key * 60, 1'797'681'600 - key * 60, 1.5F, 0x808080, flags.value(key), 0, 0, 0});
    return rows;
}

class Pictures : public QQuickImageProvider
{
public:
    Pictures()
        : QQuickImageProvider(Image)
    {
    }

    QImage requestImage(const QString &, QSize *, const QSize &) override
    {
        QImage image(30, 20, QImage::Format_RGB32);
        image.fill(Qt::gray);
        return image;
    }
};

} // namespace

// Comparing photos as it starts from a page of the app.
class TestComparisonView : public QObject
{
    Q_OBJECT

private slots:
    void initTestCase()
    {
        QVERIFY(m_directory.isValid());
        qputenv("XDG_CONFIG_HOME", m_directory.filePath(u"config"_s).toUtf8());
    }

    void init()
    {
        m_library = std::make_unique<PhotoLibrary>(m_directory.filePath(u"data"_s), m_directory.filePath(u"cache"_s));
        PhotoLibrary::setInstance(m_library.get());
        m_engine = std::make_unique<QQmlEngine>();
        m_engine->addImageProvider(u"asset"_s, new Pictures);
        QQmlComponent component(m_engine.get());
        component.setData("import QtQuick\nimport Elea\n"
                          "Window { width: 1200; height: 800; visible: true; Shell { objectName: \"shell\"; anchors.fill: parent; focus: true } }",
                          {});
        m_window.reset(qobject_cast<QQuickWindow *>(component.create()));
        QVERIFY2(m_window, qPrintable(component.errorString()));
        auto *shell = m_window->findChild<QQuickItem *>(u"shell"_s);
        QVERIFY(shell && QTest::qWaitForWindowActive(m_window.get()));
        m_page = shell->property("page").value<QQuickItem *>();
        QVERIFY(m_page);
        m_assets = m_page->findChild<Assets *>();
        m_picked = m_page->findChild<Selection *>();
        m_viewer = m_page->findChild<QQuickItem *>(u"viewer"_s);
        m_timeline = m_page->findChild<QQuickItem *>(u"timeline"_s);
        QVERIFY(m_assets && m_picked && m_viewer && m_timeline);
        m_assets->setRows(photos(20));
        m_told = std::make_unique<QSignalSpy>(m_page, SIGNAL(told(QString,QString)));
        QVERIFY(m_told->isValid());
    }

    void cleanup()
    {
        m_told.reset();
        m_window.reset();
        m_engine.reset();
        m_library.reset();
    }

    void aKeyComparesThePickedPhotos()
    {
        compare({4, 1, 2});
        // As the page shows them.
        QCOMPARE(comparison()->keys(), QList<qint64>({1, 2, 4}));
        QCOMPARE(title(), u"Comparing 3 photo(s)"_s);
        QVERIFY(m_page->property("viewing").toBool());
        QTRY_VERIFY(pane(1)->hasActiveFocus());
        // The page below takes no keys meanwhile.
        QTest::keyClick(m_window.get(), Qt::Key_A, Qt::ControlModifier);
        QCOMPARE(m_picked->count(), 3);

        QTest::keyClick(m_window.get(), Qt::Key_Escape);
        QTRY_VERIFY(!view());
        QVERIFY(m_picked->active());
        QCOMPARE(m_picked->count(), 3);
        QVERIFY(m_timeline->hasActiveFocus());
    }

    void saysWhatCannotBeCompared()
    {
        m_assets->setRows(photos(20, {{3, kVideo}}));
        pick({1, 3});
        QTest::keyClick(m_window.get(), Qt::Key_K);
        QVERIFY(!view());
        QCOMPARE(told(), u"Choose 2 to 12 photos to compare."_s);
        m_picked->selectAll();
        QTest::keyClick(m_window.get(), Qt::Key_K);
        QVERIFY(!view());
        QCOMPARE(told(), u"No more than 12 photos can be compared at once. These are 19."_s);
        m_picked->clear();
        compare({1, 2, 3});
        QCOMPARE(told(), u"Only photos are compared: 1 video(s) are left out."_s);
        QCOMPARE(comparison()->keys(), QList<qint64>({1, 2}));
        close();

        m_picked->setActive(false);
        QVERIFY(QMetaObject::invokeMethod(m_viewer, "show", QVariant(1)));
        QTest::keyClick(m_window.get(), Qt::Key_K);
        QVERIFY(!view());
        QCOMPARE(told(), u"Choose 2 to 12 photos to compare."_s);
    }

    void aSinglePhotoIsComparedWithThoseTheServerFinds()
    {
        m_page->setProperty("onElea", true);
        auto *nearby = m_page->findChild<NearbyPhotos *>();
        QVERIFY(nearby);
        QSignalSpy failed(nearby, &NearbyPhotos::failed);
        pick({3});
        QTest::keyClick(m_window.get(), Qt::Key_K);
        // Nobody is signed in, and that is said instead of finding nothing.
        QTRY_COMPARE(failed.count(), 1);
        QVERIFY(!view());
        QVERIFY(!told().contains(u"similar"_s));

        emit nearby->failed(PhotoLibrary::Problem::Offline, {});
        QCOMPARE(told(), u"This needs the server, which can’t be reached right now."_s);
        emit nearby->failed(PhotoLibrary::Problem::Unsupported, {});
        QCOMPARE(told(), u"This server doesn’t offer that."_s);
        emit nearby->found(3, {3});
        QCOMPARE(told(), u"No similar photos were taken around this one."_s);
        QVERIFY(!view());
        // The user picked another one meanwhile.
        emit nearby->found(5, {4, 5, 6});
        QVERIFY(!view());
        QCOMPARE(m_told->count(), 0);

        emit nearby->found(3, {2, 3, 4});
        QVERIFY(view());
        QCOMPARE(comparison()->keys(), QList<qint64>({2, 3, 4}));
        QCOMPARE(comparison()->focused(), 3);
        QTRY_VERIFY(pane(2)->hasActiveFocus());
    }

    void nothingIsComparedInTheTrash()
    {
        m_page->setProperty("scope", int(Assets::Scope::Trash));
        m_assets->setRows(photos(5));
        pick({1, 2});
        QTest::keyClick(m_window.get(), Qt::Key_K);
        QVERIFY(!view());
        QCOMPARE(m_told->count(), 0);
    }

    void takingOutMakesRoomForTheOthers()
    {
        compare({1, 2, 3});
        const QSizeF before = comparison()->pane();
        QTest::keyClick(m_window.get(), Qt::Key_Right);
        QTest::keyClick(m_window.get(), Qt::Key_X);
        QCOMPARE(comparison()->shown(), QList<qint64>({1, 3}));
        QVERIFY(!pane(2)->isVisible());
        QVERIFY(comparison()->pane().width() * comparison()->pane().height() > before.width() * before.height());
        QTRY_COMPARE(pane(3)->size(), comparison()->pane());
        QTRY_VERIFY(pane(3)->hasActiveFocus());
        QTRY_VERIFY(back(2));
        // Nothing of it is a change.
        QCOMPARE(m_picked->count(), 3);

        QTest::keyClick(m_window.get(), Qt::Key_X);
        QCOMPARE(comparison()->shown(), QList<qint64>({1}));
        QTest::keyClick(m_window.get(), Qt::Key_X);
        QCOMPARE(comparison()->shown(), QList<qint64>({1}));
        QCOMPARE(told(), u"The last photo stays."_s);

        QTest::keyClick(m_window.get(), Qt::Key_X, Qt::ShiftModifier);
        QCOMPARE(comparison()->shown(), QList<qint64>({1, 3}));
        QTRY_VERIFY(back(2));
        QVERIFY(QMetaObject::invokeMethod(back(2), "click"));
        QCOMPARE(comparison()->shown(), QList<qint64>({1, 2, 3}));
        QCOMPARE(comparison()->focused(), 2);
        QTRY_VERIFY(!back(2));
        QTest::keyClick(m_window.get(), Qt::Key_X, Qt::ShiftModifier);
        QCOMPARE(comparison()->shown().size(), 3);
    }

    void theFocusFollowsTheArrows()
    {
        compare({1, 2, 3, 4});
        QCOMPARE(comparison()->columns(), 2);
        QTRY_VERIFY(pane(1)->hasActiveFocus());
        QTest::keyClick(m_window.get(), Qt::Key_Down);
        QTRY_VERIFY(pane(3)->hasActiveFocus());
        QTest::keyClick(m_window.get(), Qt::Key_Right);
        QTRY_VERIFY(pane(4)->hasActiveFocus());
        QTest::keyClick(m_window.get(), Qt::Key_Up);
        QTRY_VERIFY(pane(2)->hasActiveFocus());
        QTest::mouseClick(m_window.get(), Qt::LeftButton, {}, middleOf(pane(1)));
        QCOMPARE(comparison()->focused(), 1);
    }

    void allZoomAndMoveTogether()
    {
        compare({1, 2});
        settle(2);
        const QPointF spot = pane(1)->mapToScene({100, 200});
        const QRectF before = placeOf(1);
        QWheelEvent wheel(spot, m_window->mapToGlobal(spot), {}, {0, 600}, Qt::NoButton, Qt::NoModifier, Qt::NoScrollPhase, false);
        QCoreApplication::sendEvent(m_window.get(), &wheel);
        QVERIFY(comparison()->zoom() > 2);
        QCOMPARE(placeOf(1), placeOf(2));
        // What was below the pointer still is.
        const QRectF after = placeOf(1);
        QVERIFY(qAbs((100 - before.x()) / before.width() - (100 - after.x()) / after.width()) < 0.001);

        const QPoint middle = middleOf(pane(2));
        QTest::mousePress(m_window.get(), Qt::LeftButton, {}, middle);
        for (int step = 1; step <= 5; ++step)
            QTest::mouseMove(m_window.get(), middle + QPoint(20 * step, 0));
        QTest::mouseRelease(m_window.get(), Qt::LeftButton, {}, middle + QPoint(100, 0));
        QCOMPARE(placeOf(1), placeOf(2));
        QVERIFY(placeOf(1).x() > after.x() + 50);
        QCOMPARE(comparison()->focused(), 2);

        QTest::keyClick(m_window.get(), Qt::Key_Z);
        QCOMPARE(comparison()->zoom(), 1.0);
        QTest::keyClick(m_window.get(), Qt::Key_Z);
        QCOMPARE(comparison()->zoom(), 2.5);
        QTest::keyClick(m_window.get(), Qt::Key_Plus);
        QCOMPARE(comparison()->zoom(), 5.0);
        QTest::keyClick(m_window.get(), Qt::Key_Minus);
        QCOMPARE(comparison()->zoom(), 2.5);
        QTest::mouseDClick(m_window.get(), Qt::LeftButton, {}, middle);
        QCOMPARE(comparison()->zoom(), 1.0);
    }

    void withReducedMotionNothingGlides()
    {
        compare({1, 2, 3});
        settle(3);
        QVERIFY(view()->setProperty("reducedMotion", true));
        QTest::keyClick(m_window.get(), Qt::Key_X);
        QCOMPARE(pane(3)->size(), comparison()->pane());
    }

    void itsMenuIsAboutThePhotoWithTheFocus()
    {
        compare({1, 2, 3});
        settle(3);
        QTest::mouseClick(m_window.get(), Qt::RightButton, {}, middleOf(pane(2)));
        auto *menu = view()->findChild<QObject *>(u"comparisonMenu"_s);
        QVERIFY(menu);
        QTRY_VERIFY(menu->property("opened").toBool());
        QCOMPARE(comparison()->focused(), 2);
        QTest::keyClick(m_window.get(), Qt::Key_Down);
        QTest::keyClick(m_window.get(), Qt::Key_Return);
        QCOMPARE(comparison()->shown(), QList<qint64>({1, 3}));
        QTRY_VERIFY(!menu->property("visible").toBool());
        QTest::keyClick(m_window.get(), Qt::Key_F10, Qt::ShiftModifier);
        QTRY_VERIFY(menu->property("opened").toBool());
        // It takes the keys of the photos meanwhile.
        QTest::keyClick(m_window.get(), Qt::Key_Escape);
        QTRY_VERIFY(!menu->property("visible").toBool());
        QVERIFY(view());
        QTRY_VERIFY(pane(3)->hasActiveFocus());
    }

    void whatOthersShowCannotBeAFavorite()
    {
        m_assets->setRows(photos(3, {{1, kAlbumOnly}}));
        compare({1, 2});
        QTest::keyClick(m_window.get(), Qt::Key_Period);
        QCOMPARE(told(), u"Only photos and videos in your libraries can be favorites."_s);
    }

    void saysWhatIsGoneAndEndsWithoutAny()
    {
        compare({1, 2, 3});
        comparison()->setRows(photos(1));
        QCOMPARE(told(), u"2 photo(s) are no longer there."_s);
        QVERIFY(view());
        comparison()->setRows({});
        QTRY_VERIFY(!view());
    }

    void tabStaysWithinIt()
    {
        compare({1, 2});
        QTRY_VERIFY(pane(1)->hasActiveFocus());
        for (int step = 0; step < 20; ++step) {
            QTest::keyClick(m_window.get(), Qt::Key_Tab);
            QTRY_VERIFY(view()->hasActiveFocus());
        }
        for (int step = 0; step < 20; ++step) {
            QTest::keyClick(m_window.get(), Qt::Key_Backtab, Qt::ShiftModifier);
            QTRY_VERIFY(view()->hasActiveFocus());
        }
    }

    void keepingAllAsksNothing()
    {
        m_page->setProperty("keepsTrash", true);
        compare({1, 2});
        keep();
        QTRY_VERIFY(!view());
        QCOMPARE(m_told->count(), 0);
        QCOMPARE(m_picked->count(), 2);
    }

    void asksWhatBecomesOfThoseTakenOut()
    {
        m_page->setProperty("keepsTrash", true);
        m_assets->setRows(photos(5, {{4, kAlbumOnly}}));
        compare({1, 2, 3, 4});
        takeOut({2, 3, 4});
        keep();
        QTRY_VERIFY(question()->property("opened").toBool());
        QCOMPARE(question()->property("title").toString(), u"What about the 2 photo(s) you took out?"_s);
        QVERIFY(question()->property("text").toString().contains(u"1 more are not in your libraries"_s));
        QCOMPARE(question()->property("acceptText").toString(), u"Move 2 to the trash"_s);

        // It is only a question.
        QTest::keyClick(m_window.get(), Qt::Key_Escape);
        QTRY_VERIFY(!question()->property("visible").toBool());
        QVERIFY(view());
        QCOMPARE(comparison()->out().size(), 3);

        keep();
        QTRY_VERIFY(question()->property("opened").toBool());
        QVERIFY(QMetaObject::invokeMethod(question(), "otherwise"));
        QTRY_VERIFY(!view());
        QCOMPARE(m_picked->count(), 4);
    }

    void whatCannotBeTrashedIsNotSaidToBe()
    {
        m_page->setProperty("keepsTrash", true);
        QSignalSpy trashed(m_page, SIGNAL(trashed(QVariant)));
        QSignalSpy failed(m_library.get(), &PhotoLibrary::changeFailed);
        compare({1, 2});
        takeOut({2});
        keep();
        QTRY_VERIFY(question()->property("opened").toBool());
        // Nobody is signed in, so there is no library to change.
        QVERIFY(QMetaObject::invokeMethod(question(), "accept"));
        QCOMPARE(failed.count(), 1);
        QCOMPARE(trashed.count(), 0);
        QVERIFY(view());
        QCOMPARE(comparison()->out(), QList<qint64>({2}));
    }

    void theQuestionGoesWithWhatItIsAbout()
    {
        m_page->setProperty("keepsTrash", true);
        compare({1, 2});
        takeOut({2});
        keep();
        QTRY_VERIFY(question()->property("opened").toBool());
        comparison()->setRows(photos(1));
        QTRY_VERIFY(!view());
    }

    void withoutATrashAllStays()
    {
        m_page->setProperty("keepsTrash", false);
        compare({1, 2});
        takeOut({2});
        keep();
        QTRY_VERIFY(!view());
        QCOMPARE(told(), u"What you took out stays where it is."_s);
    }

    void goingBackEndsIt()
    {
        compare({1, 2});
        bool done = false;
        QVERIFY(QMetaObject::invokeMethod(m_page, "stepBack", qReturnArg(done)));
        QVERIFY(done);
        QTRY_VERIFY(!view());
        QVERIFY(m_picked->active());
    }

private:
    void pick(const QList<int> &keys)
    {
        for (const int key : keys)
            m_picked->toggle(key - 1);
    }

    void compare(const QList<int> &keys)
    {
        pick(keys);
        QTest::keyClick(m_window.get(), Qt::Key_K);
        QVERIFY(view());
    }

    void takeOut(const QList<int> &keys)
    {
        for (const int key : keys)
            comparison()->takeOut(key);
    }

    void keep() { QVERIFY(QMetaObject::invokeMethod(child(view(), u"keepThese"_s), "click")); }

    QObject *question() const { return view()->findChild<QObject *>(u"takenOutDialog"_s); }

    void close()
    {
        QTest::keyClick(m_window.get(), Qt::Key_Escape);
        QTRY_VERIFY(!view());
    }

    // Once the panes are where they belong.
    void settle(int number)
    {
        QTRY_COMPARE(pane(number)->size(), comparison()->pane());
        QTRY_COMPARE(view()->opacity(), 1.0);
    }

    QQuickItem *view() const
    {
        auto *loader = m_page->findChild<QQuickItem *>(u"comparison"_s);
        return loader ? loader->property("item").value<QQuickItem *>() : nullptr;
    }

    Comparison *comparison() const { return view()->findChild<Comparison *>(); }

    QQuickItem *stage() const { return view()->findChild<QQuickItem *>(u"comparisonStage"_s); }

    // Of those with this name, which the photos taken out before may still have.
    static QQuickItem *child(QQuickItem *item, const QString &name)
    {
        for (QQuickItem *one : item->childItems()) {
            if (one->objectName() == name)
                return one;
            if (QQuickItem *found = child(one, name))
                return found;
        }
        return nullptr;
    }

    QQuickItem *pane(int number) const { return child(stage(), u"pane%1"_s.arg(number)); }

    QQuickItem *back(int number) const { return child(view(), u"bringBack%1"_s.arg(number)); }

    QRectF placeOf(int number) const
    {
        const QQuickItem *picture = child(pane(number), u"layer"_s)->parentItem();
        return {picture->position(), picture->size()};
    }

    static QPoint middleOf(const QQuickItem *item)
    {
        return item->mapToScene({item->width() / 2, item->height() / 2}).toPoint();
    }

    QString title() const { return child(view(), u"comparisonTitle"_s)->property("text").toString(); }

    QString told() const { return m_told->isEmpty() ? QString() : m_told->takeLast().at(0).toString(); }

    QTemporaryDir m_directory;
    std::unique_ptr<PhotoLibrary> m_library;
    std::unique_ptr<QQmlEngine> m_engine;
    std::unique_ptr<QQuickWindow> m_window;
    std::unique_ptr<QSignalSpy> m_told;
    QQuickItem *m_page = nullptr;
    Assets *m_assets = nullptr;
    Selection *m_picked = nullptr;
    QQuickItem *m_viewer = nullptr;
    QQuickItem *m_timeline = nullptr;
};

QTEST_MAIN(TestComparisonView)
#include "tst_comparisonview.moc"
