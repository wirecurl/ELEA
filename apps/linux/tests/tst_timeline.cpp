#include "assets.h"
#include "screenreader.h"
#include "selection.h"
#include "timelineitem.h"

#include <QSignalSpy>
#include <QTest>

using namespace Qt::StringLiterals;

namespace {

constexpr qint64 kDay = 24 * 3600;
// 19 December 2026, noon.
constexpr qint64 kStart = 1'797'681'600;

// count assets, newest first, a few per day, with varied aspect ratios.
rust::Vec<elea::bridge::AssetRow> library(int count, qint64 firstKey = 1)
{
    rust::Vec<elea::bridge::AssetRow> rows;
    for (int i = 0; i < count; ++i) {
        const float ratio = std::array{1.5F, 0.66F, 1.0F, 1.78F, 0.75F}[size_t(i % 5)];
        const qint64 taken = kStart - qint64(i / 3) * kDay - i;
        rows.push_back({firstKey + i, taken, taken, ratio, 0x808080, i % 11 == 0 ? 1U : 0U, 0, 0, 0});
    }
    return rows;
}

void send(QQuickItem *item, QEvent::Type type, QPointF position, Qt::KeyboardModifiers modifiers = {},
          Qt::MouseButton button = Qt::LeftButton)
{
    const Qt::MouseButtons buttons = type == QEvent::MouseButtonRelease ? Qt::NoButton : Qt::MouseButtons(button);
    QMouseEvent event(type, position, position, button, buttons, modifiers);
    QCoreApplication::sendEvent(item, &event);
}

void press(QQuickItem *item, Qt::Key key, Qt::KeyboardModifiers modifiers = {})
{
    QKeyEvent event(QEvent::KeyPress, key, modifiers);
    QCoreApplication::sendEvent(item, &event);
}

void click(QQuickItem *item, QPointF position, Qt::KeyboardModifiers modifiers = {})
{
    send(item, QEvent::MouseButtonPress, position, modifiers);
    send(item, QEvent::MouseButtonRelease, position, modifiers);
}

} // namespace

class TestTimeline : public QObject
{
    Q_OBJECT

private slots:
    void init()
    {
        m_assets = std::make_unique<Assets>();
        m_timeline = std::make_unique<TimelineItem>();
        m_timeline->setSize({1200, 800});
        m_timeline->setLeftInset(32);
        m_timeline->setRightInset(32);
        m_timeline->setTopInset(76);
        m_timeline->setSections(TimelineItem::Sections::Month);
        m_timeline->setSectionsUpTo(18);
        m_timeline->setMosaicUpTo(8);
        m_timeline->setHeaderHeight(116);
        m_assets->setRows(library(500));
        m_timeline->setAssets(m_assets.get());
    }

    void tilesNeverOverlap_data()
    {
        QTest::addColumn<int>("level");
        for (int level = 0; level < 8; ++level)
            QTest::addRow("level %d", level) << level;
    }

    void tilesNeverOverlap()
    {
        QFETCH(int, level);
        m_timeline->setZoomLevel(level);
        std::vector<QRectF> rects;
        for (int i = 0; i < m_assets->count(); ++i) {
            const QRectF rect = m_timeline->tileRect(i);
            QVERIFY2(rect.width() > 0 && rect.height() > 0, qPrintable(u"tile %1 is empty"_s.arg(i)));
            QVERIFY(rect.left() >= 32 - 0.01);
            QVERIFY(rect.right() <= 1200 - 32 + 0.01);
            rects.push_back(rect.adjusted(0.01, 0.01, -0.01, -0.01));
        }
        for (size_t a = 0; a < rects.size(); ++a) {
            for (size_t b = a + 1; b < rects.size() && rects[b].top() < rects[a].bottom() + 1000; ++b)
                QVERIFY2(!rects[a].intersects(rects[b]), qPrintable(u"tiles %1 and %2 overlap"_s.arg(a).arg(b)));
        }
    }

    void monthsStartWithAHeading()
    {
        m_timeline->setZoomLevel(4);
        const QVariantList headers = m_timeline->headers();
        QVERIFY(!headers.isEmpty());
        const QVariantMap first = headers.front().toMap();
        QCOMPARE(first.value(u"index"_s).toInt(), 0);
        QCOMPARE(first.value(u"y"_s).toReal(), 76.0);
        // Dense levels drop the headings.
        m_timeline->setZoomLevel(7);
        QVERIFY(m_timeline->headers().isEmpty());
    }

    void zoomKeepsThePhotoUnderThePointer()
    {
        m_timeline->setZoomLevel(4);
        m_timeline->scrollToFraction(0.5);
        const int top = m_timeline->topIndex();
        const QRectF before = m_timeline->tileRect(top + 3);
        const QPointF pointer = before.center();
        m_timeline->zoomAt(-1, pointer.x(), pointer.y());
        QCOMPARE(m_timeline->zoomLevel(), 3);
        QVERIFY(m_timeline->tileRect(top + 3).contains(QPointF(m_timeline->tileRect(top + 3).center().x(), pointer.y())));
    }

    void reloadKeepsTheTopPhoto()
    {
        m_timeline->setZoomLevel(4);
        m_timeline->scrollToFraction(0.4);
        const int top = m_timeline->topIndex();
        const qint64 key = m_assets->assetKey(top);
        const qreal y = m_timeline->tileRect(top).top();

        // New photos arrive at the top of the library.
        rust::Vec<elea::bridge::AssetRow> rows;
        for (int i = 0; i < 7; ++i)
            rows.push_back({10'000 + i, kStart + kDay + i, kStart + kDay + i, 1.0F, 0x808080, 0, 0, 0});
        for (const auto &row : library(500))
            rows.push_back(row);
        m_assets->setRows(rows);

        const int moved = m_assets->indexOfKey(key);
        QCOMPARE(moved, top + 7);
        QCOMPARE(m_timeline->tileRect(moved).top(), y);
    }

    void aViewAtTheTopShowsWhatComesFirst()
    {
        m_timeline->setZoomLevel(4);
        QCOMPARE(m_timeline->scrollFraction(), 0.0);
        m_assets->setRows(library(100, 51));
        m_assets->setRows(library(150));
        QVERIFY(m_assets->indexOfKey(51) > 0);
        QCOMPARE(m_timeline->scrollFraction(), 0.0);
        QCOMPARE(m_timeline->topIndex(), 0);
    }

    void scrollsToAnAsset()
    {
        m_timeline->setZoomLevel(4);
        const int index = m_assets->sections(Assets::Span::Month).at(2).toMap().value(u"index"_s).toInt();
        m_timeline->scrollToIndex(index, 70);
        QCOMPARE(m_timeline->tileRect(index).top(), 76.0 + 70.0);

        const qreal scrolled = m_timeline->scrollFraction();
        m_timeline->scrollToIndex(-1, 0);
        QCOMPARE(m_timeline->scrollFraction(), scrolled);
        m_timeline->scrollToIndex(0, 10'000);
        QCOMPARE(m_timeline->scrollFraction(), 0.0);
    }

    void foretellsThePhotoAtAFraction_data()
    {
        QTest::addColumn<qreal>("fraction");
        for (const qreal fraction : {0.0, 0.25, 0.5, 0.731, 1.0})
            QTest::addRow("%.3f", fraction) << fraction;
    }

    void foretellsThePhotoAtAFraction()
    {
        QFETCH(qreal, fraction);
        m_timeline->setZoomLevel(4);
        const int foretold = m_timeline->topIndexAtFraction(fraction);
        m_timeline->scrollToFraction(fraction);
        QCOMPARE(foretold, m_timeline->topIndex());
    }

    void foretellsWithinTheRange()
    {
        QCOMPARE(m_timeline->topIndexAtFraction(-0.5), 0);
        m_timeline->scrollToFraction(1);
        QCOMPARE(m_timeline->topIndexAtFraction(7), m_timeline->topIndex());
        QVERIFY(m_timeline->topIndex() > 0);
    }

    void daysAreNamedWhereTheMarksLeaveRoom()
    {
        constexpr quint32 shared = 1U << 5;
        rust::Vec<elea::bridge::AssetRow> rows = library(12);
        for (auto &row : rows)
            row.flags = shared;
        rows[0].stack = 4;
        m_assets->setRows(rows);
        m_timeline->setMarkDays(true);
        m_timeline->setZoomLevel(2);
        const auto taken = [this](qsizetype day) {
            return m_timeline->dayMarks().at(day).toMap().value(u"taken"_s).toReal();
        };
        QVERIFY(m_timeline->dayMarks().size() >= 2);
        QVERIFY(taken(0) > 0);
        QCOMPARE(taken(1), 0.0);

        const qreal stack = taken(0);
        QSignalSpy changed(m_timeline.get(), &TimelineItem::marksSharedChanged);
        m_timeline->setMarksShared(true);
        QCOMPARE(changed.count(), 1);
        QVERIFY(taken(0) > stack);
        QVERIFY(taken(1) > 0);

        // Narrow photos leave no room for the name.
        m_timeline->setSize({560, 800});
        QVERIFY(m_timeline->tileRect(3).width() < 140);
        for (const QVariant &mark : m_timeline->dayMarks())
            QVERIFY(mark.toMap().value(u"width"_s).toReal() >= 140);
    }

    void aTileIsNowhereBeforeItIsLaidOut()
    {
        Assets assets;
        TimelineItem timeline;
        timeline.setSize({1200, 800});
        // Hears of the assets first.
        QList<QRectF> early;
        connect(&assets, &Assets::reset, this, [&] { early = {timeline.tileRect(0), timeline.tileRect(9)}; });
        timeline.setAssets(&assets);
        QVERIFY(timeline.tileRect(0).isNull());
        assets.setRows(library(10));
        QCOMPARE(early, QList<QRectF>({{}, {}}));
        QVERIFY(!timeline.tileRect(0).isEmpty() && !timeline.tileRect(9).isEmpty());
        assets.setRows(library(3));
        QVERIFY(timeline.tileRect(9).isNull());
    }

    void emptyLibrary()
    {
        m_assets->setRows({});
        QCOMPARE(m_timeline->topIndex(), 0);
        QCOMPARE(m_timeline->topIndexAtFraction(0.5), -1);
        QVERIFY(m_timeline->tileRect(0).isNull());
        QVERIFY(m_timeline->headers().isEmpty());
        m_timeline->zoom(1);
        QCOMPARE(m_timeline->zoomLevel(), 3);
    }

    void aClickOpensUntilTheSelectionIsActive()
    {
        Selection selection;
        selection.setAssets(m_assets.get());
        m_timeline->setSelection(&selection);
        m_timeline->setZoomLevel(4);
        QSignalSpy activated(m_timeline.get(), &TimelineItem::activated);

        click(m_timeline.get(), m_timeline->tileRect(2).center());
        QCOMPARE(activated.count(), 1);
        QCOMPARE(activated.front().front().toInt(), 2);
        QCOMPARE(selection.count(), 0);

        click(m_timeline.get(), m_timeline->tileRect(2).center(), Qt::ControlModifier);
        QCOMPARE(selection.keys(), (QList<qint64>{m_assets->assetKey(2)}));
        click(m_timeline.get(), m_timeline->tileRect(4).center());
        click(m_timeline.get(), m_timeline->tileRect(7).center(), Qt::ShiftModifier);
        QCOMPARE(selection.count(), 5);
        click(m_timeline.get(), m_timeline->tileRect(2).center());
        QCOMPARE(selection.count(), 4);
        QCOMPARE(activated.count(), 1);
    }

    void aSweepPicksFromThePhotoItBeganOn()
    {
        Selection selection;
        selection.setAssets(m_assets.get());
        m_timeline->setSelection(&selection);
        m_timeline->setZoomLevel(4);
        QSignalSpy activated(m_timeline.get(), &TimelineItem::activated);
        const auto centre = [this](int index) { return m_timeline->tileRect(index).center(); };
        const auto key = [this](int index) { return m_assets->assetKey(index); };

        send(m_timeline.get(), QEvent::MouseButtonPress, centre(0));
        send(m_timeline.get(), QEvent::MouseMove, centre(0) + QPointF(3, 0));
        QVERIFY(!selection.active());
        send(m_timeline.get(), QEvent::MouseMove, centre(2));
        QCOMPARE(selection.keys(), (QList<qint64>{key(0), key(1), key(2)}));
        send(m_timeline.get(), QEvent::MouseButtonRelease, centre(2));

        // Another sweep adds, without a key held.
        send(m_timeline.get(), QEvent::MouseButtonPress, centre(5));
        send(m_timeline.get(), QEvent::MouseMove, centre(7));
        send(m_timeline.get(), QEvent::MouseButtonRelease, centre(7));
        QCOMPARE(selection.keys(), (QList<qint64>{key(0), key(1), key(2), key(5), key(6), key(7)}));

        // One that begins on a picked photo drops.
        send(m_timeline.get(), QEvent::MouseButtonPress, centre(1));
        send(m_timeline.get(), QEvent::MouseMove, centre(6));
        send(m_timeline.get(), QEvent::MouseButtonRelease, centre(6));
        QCOMPARE(selection.keys(), (QList<qint64>{key(0), key(7)}));
        QCOMPARE(activated.count(), 0);
    }

    void aSweepFromBetweenPhotosPicksNothing()
    {
        Selection selection;
        selection.setAssets(m_assets.get());
        m_timeline->setSelection(&selection);
        m_timeline->setZoomLevel(4);
        const QRectF first = m_timeline->tileRect(0);
        const QPointF heading(first.center().x(), first.top() - 20);
        send(m_timeline.get(), QEvent::MouseButtonPress, heading);
        send(m_timeline.get(), QEvent::MouseMove, m_timeline->tileRect(2).center());
        send(m_timeline.get(), QEvent::MouseButtonRelease, m_timeline->tileRect(2).center());
        QVERIFY(!selection.active());
    }

    void aRightClickAsksForTheMenu()
    {
        Selection selection;
        selection.setAssets(m_assets.get());
        m_timeline->setSelection(&selection);
        m_timeline->setZoomLevel(4);
        QSignalSpy requested(m_timeline.get(), &TimelineItem::menuRequested);
        QSignalSpy activated(m_timeline.get(), &TimelineItem::activated);
        const QPointF centre = m_timeline->tileRect(3).center();

        send(m_timeline.get(), QEvent::MouseButtonPress, centre, {}, Qt::RightButton);
        send(m_timeline.get(), QEvent::MouseMove, m_timeline->tileRect(6).center(), {}, Qt::RightButton);
        send(m_timeline.get(), QEvent::MouseButtonRelease, centre, {}, Qt::RightButton);
        QCOMPARE(requested.count(), 1);
        QCOMPARE(requested.first().at(0).toInt(), 3);
        QCOMPARE(requested.first().at(1).toPointF(), centre);
        QCOMPARE(m_timeline->selectedIndex(), 3);
        QCOMPARE(activated.count(), 0);
        QVERIFY(!selection.active());

        const QPointF heading(m_timeline->tileRect(0).center().x(), m_timeline->tileRect(0).top() - 20);
        send(m_timeline.get(), QEvent::MouseButtonPress, heading, {}, Qt::RightButton);
        QCOMPARE(requested.count(), 1);
    }

    void arrowKeysMoveTheCursorAcrossTheGrid()
    {
        m_timeline->setZoomLevel(4);
        QCOMPARE(m_timeline->selectedIndex(), -1);
        press(m_timeline.get(), Qt::Key_Right);
        QCOMPARE(m_timeline->selectedIndex(), m_timeline->topIndex());
        press(m_timeline.get(), Qt::Key_Left);
        QCOMPARE(m_timeline->selectedIndex(), 0);
        press(m_timeline.get(), Qt::Key_Up);
        QCOMPARE(m_timeline->selectedIndex(), 0);
        press(m_timeline.get(), Qt::Key_Right);
        press(m_timeline.get(), Qt::Key_Right);
        QCOMPARE(m_timeline->selectedIndex(), 2);

        const QRectF here = m_timeline->tileRect(2);
        press(m_timeline.get(), Qt::Key_Down);
        const int below = m_timeline->selectedIndex();
        const QRectF there = m_timeline->tileRect(below);
        QVERIFY(there.top() >= here.bottom());
        // No photo of that row lies closer across.
        for (int i = 0; i < m_assets->count(); ++i) {
            const QRectF other = m_timeline->tileRect(i);
            if (qFuzzyCompare(other.top(), there.top()))
                QVERIFY(std::abs(other.center().x() - here.center().x()) >= std::abs(there.center().x() - here.center().x()));
        }
        press(m_timeline.get(), Qt::Key_Up);
        QVERIFY(m_timeline->tileRect(m_timeline->selectedIndex()).bottom() <= there.top());
    }

    void onlyStepsOfTheArrowKeysAreHeard()
    {
        m_timeline->setZoomLevel(4);
        QSignalSpy stepped(m_timeline.get(), &TimelineItem::stepped);
        press(m_timeline.get(), Qt::Key_Right);
        QCOMPARE(stepped.count(), 0);
        QCOMPARE(m_timeline->heardIndex(), -1);

        const ScreenReader reader;
        press(m_timeline.get(), Qt::Key_Right);
        QCOMPARE(stepped.count(), 1);
        QCOMPARE(m_timeline->heardIndex(), 1);
        press(m_timeline.get(), Qt::Key_Left);
        QCOMPARE(stepped.count(), 2);
        press(m_timeline.get(), Qt::Key_Left);
        QCOMPARE(stepped.count(), 2);

        for (const auto key : {Qt::Key_PageDown, Qt::Key_End, Qt::Key_Home, Qt::Key_Plus, Qt::Key_Minus})
            press(m_timeline.get(), key);
        m_timeline->scrollToFraction(0.5);
        m_timeline->setSelectedIndex(3);
        QCOMPARE(stepped.count(), 2);
        QCOMPARE(m_timeline->heardIndex(), 3);
    }

    void theCursorStaysInView()
    {
        m_timeline->setZoomLevel(4);
        press(m_timeline.get(), Qt::Key_Right);
        for (int i = 0; i < 60; ++i)
            press(m_timeline.get(), Qt::Key_Down);
        const QRectF cursor = m_timeline->tileRect(m_timeline->selectedIndex());
        QVERIFY(m_timeline->selectedIndex() > 60);
        QVERIFY(cursor.top() >= 76 - 0.01);
        QVERIFY(cursor.bottom() <= 800 + 0.01);

        const int last = m_assets->count() - 1;
        m_timeline->setSelectedIndex(last);
        press(m_timeline.get(), Qt::Key_Right);
        QCOMPARE(m_timeline->selectedIndex(), last);
        press(m_timeline.get(), Qt::Key_Down);
        QCOMPARE(m_timeline->selectedIndex(), last);
        QVERIFY(m_timeline->tileRect(last).bottom() <= 800 + 0.01);
    }

    void shiftArrowsPickFromTheCursor()
    {
        Selection selection;
        selection.setAssets(m_assets.get());
        m_timeline->setSelection(&selection);
        m_timeline->setZoomLevel(4);
        press(m_timeline.get(), Qt::Key_Right);
        press(m_timeline.get(), Qt::Key_Right);
        QCOMPARE(selection.count(), 0);
        press(m_timeline.get(), Qt::Key_Right, Qt::ShiftModifier);
        press(m_timeline.get(), Qt::Key_Right, Qt::ShiftModifier);
        QCOMPARE(selection.keys(), (QList<qint64>{m_assets->assetKey(1), m_assets->assetKey(2), m_assets->assetKey(3)}));
        QVERIFY(selection.active());
        press(m_timeline.get(), Qt::Key_Left, Qt::ShiftModifier);
        QCOMPARE(selection.count(), 3);
    }

    void withoutASelectionADragPicksNothing()
    {
        m_timeline->setZoomLevel(4);
        const QRectF first = m_timeline->tileRect(0);
        send(m_timeline.get(), QEvent::MouseButtonPress, first.center());
        QSignalSpy activated(m_timeline.get(), &TimelineItem::activated);
        send(m_timeline.get(), QEvent::MouseMove, first.center() + QPointF(200, 0));
        send(m_timeline.get(), QEvent::MouseButtonRelease, first.center() + QPointF(200, 0));
        QCOMPARE(activated.count(), 0);
    }

private:
    std::unique_ptr<Assets> m_assets;
    std::unique_ptr<TimelineItem> m_timeline;
};

QTEST_MAIN(TestTimeline)
#include "tst_timeline.moc"
