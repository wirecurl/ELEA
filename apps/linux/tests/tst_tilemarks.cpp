#include "tilemarks.h"

#include <QTest>

using namespace Qt::StringLiterals;

namespace {

std::vector<MarkQuad> placed(const QRectF &tile, const TileMarks &marks, qreal taken = 0)
{
    std::vector<MarkQuad> quads;
    placeMarks(tile, marks, taken, quads);
    return quads;
}

// The strongest white in a part of the sheet, 0 to 255.
int brightest(const QImage &sheet, const QRectF &source)
{
    const QRectF part(source.x() * sheet.width(), source.y() * sheet.height(), source.width() * sheet.width(),
                      source.height() * sheet.height());
    const QRect pixels = part.toAlignedRect() & sheet.rect();
    int white = 0;
    for (int y = pixels.top(); y <= pixels.bottom(); ++y) {
        for (int x = pixels.left(); x <= pixels.right(); ++x)
            white = std::max(white, qRed(sheet.pixel(x, y)));
    }
    return white;
}

} // namespace

class TestTileMarks : public QObject
{
    Q_OBJECT

private slots:
    void aPlainPhotoHasNone()
    {
        QVERIFY(!TileMarks{}.any());
        QVERIFY(placed({0, 0, 200, 200}, {}).empty());
        QCOMPARE(topMarksWidth(200, {}), 0.0);
        QCOMPARE(topMarksWidth(200, {.live = true}), 0.0);
    }

    void aStackShowsEachDigitOfItsSize()
    {
        const auto single = placed({0, 0, 200, 200}, {.stack = 9});
        const auto eleven = placed({0, 0, 200, 200}, {.stack = 11});
        const auto twelve = placed({0, 0, 200, 200}, {.stack = 12});
        QCOMPARE(single.size(), 2U);
        QCOMPARE(twelve.size(), 3U);
        QCOMPARE(eleven[1].source, eleven[2].source);
        QCOMPARE(twelve[1].source, eleven[1].source);
        QVERIFY(twelve[2].source != twelve[1].source);
        QVERIFY(twelve[1].target.left() < twelve[2].target.left());
        QCOMPARE(topMarksWidth(200, {.stack = 12}) - topMarksWidth(200, {.stack = 9}), 7.0);
    }

    void marksStayInTheirCorners()
    {
        const QRectF tile(100, 50, 200, 150);
        const TileMarks marks{.stack = 4, .shared = true, .live = true};
        const auto quads = placed(tile, marks);
        QCOMPARE(quads.size(), 4U);
        for (const MarkQuad &quad : quads)
            QVERIFY(tile.contains(quad.target));
        const QRectF shared = quads[0].target;
        const QRectF stack = quads[1].target;
        const QRectF live = quads[3].target;
        QVERIFY(stack.left() < shared.left());
        QCOMPARE(stack.top(), shared.top());
        QCOMPARE(live.right(), shared.right());
        QVERIFY(live.top() > shared.bottom());
        // What the label of the day is told to keep clear of.
        QCOMPARE(tile.right() - topMarksWidth(tile.width(), marks), stack.left() + 3);
    }

    void motionMakesRoomForTheCheckMark()
    {
        const QRectF tile(0, 0, 100, 100);
        const qreal free = placed(tile, {.live = true}).at(0).target.right();
        QCOMPARE(placed(tile, {.live = true}, 22).at(0).target.right(), free - 22);
    }

    void aStackWithoutRoomIsLeftOut()
    {
        const TileMarks marks{.stack = 12, .shared = true, .live = false};
        QCOMPARE(placed({0, 0, kMarkedTile, kMarkedTile}, marks).size(), 1U);
        QCOMPARE(topMarksWidth(kMarkedTile, marks), topMarksWidth(kMarkedTile, {.shared = true}));
        QCOMPARE(placed({0, 0, kMarkedTile, kMarkedTile}, {.stack = 12}).size(), 3U);
        QCOMPARE(placed({0, 0, 80, 80}, marks).size(), 4U);
    }

    void theSheetHoldsEveryMark_data()
    {
        QTest::addColumn<qreal>("ratio");
        QTest::newRow("1") << 1.0;
        QTest::newRow("1.5") << 1.5;
        QTest::newRow("2") << 2.0;
    }

    void theSheetHoldsEveryMark()
    {
        QFETCH(const qreal, ratio);
        const QImage sheet = markSheet(ratio);
        std::vector<MarkQuad> quads = placed({0, 0, 400, 400}, {.stack = 1234567890, .shared = true, .live = true});
        QCOMPARE(quads.size(), 13U);
        for (const MarkQuad &quad : quads) {
            QVERIFY(brightest(sheet, quad.source) > 200);
            QVERIFY(QRectF(0, 0, 1.0001, 1).contains(quad.source));
        }
        QCOMPARE(qAlpha(sheet.pixel(0, 0)), 0);
    }
};

QTEST_MAIN(TestTileMarks)
#include "tst_tilemarks.moc"
