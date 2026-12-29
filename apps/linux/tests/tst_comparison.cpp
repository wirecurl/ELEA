#include "comparison.h"

#include <QFile>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QSignalSpy>
#include <QTest>

#include <algorithm>
#include <array>
#include <cmath>
#include <optional>

using namespace Qt::StringLiterals;

namespace {

constexpr quint32 kVideo = 1 << 1;
constexpr quint32 kAlbumOnly = 1 << 7;

elea::bridge::AssetRow row(qint64 key)
{
    return {key, 1'797'681'600 - key * 60, 1'797'681'600 - key * 60, 1.5F, 0x808080, 0, 0, 0, 0};
}

rust::Vec<elea::bridge::AssetRow> rows(const QList<qint64> &keys)
{
    rust::Vec<elea::bridge::AssetRow> rows;
    for (const qint64 key : keys)
        rows.push_back(row(key));
    return rows;
}

class View : public Assets
{
public:
    View() { setRows(rows({1, 2, 3, 4, 5})); }
};

QSizeF size(const QJsonValue &value)
{
    return {value[0].toDouble(), value[1].toDouble()};
}

bool isNear(qreal one, qreal other)
{
    return std::abs(one - other) < 0.001;
}

} // namespace

class TestComparison : public QObject
{
    Q_OBJECT

private slots:
    void initTestCase()
    {
        QFile file(QStringLiteral(ELEA_COMPARISON_CASES));
        QVERIFY(file.open(QIODevice::ReadOnly));
        m_cases = QJsonDocument::fromJson(file.readAll()).object();
    }

    void photosAreAsLargeAsTheRoomAllows()
    {
        for (const QJsonValue &one : cases(u"arrangements"_s)) {
            QList<qreal> aspects;
            for (const QJsonValue &aspect : one[u"aspects"_s].toArray())
                aspects.append(aspect.toDouble());
            const Arrangement found = Arrangement::of(size(one[u"room"_s]), aspects, one[u"gap"_s].toDouble());
            const QJsonValue result = one[u"result"_s];
            const QByteArray name = one[u"name"_s].toString().toUtf8();
            QVERIFY2(found.columns == result[u"columns"_s].toInt(), name.constData());
            QVERIFY2(found.pane == QSizeF(result[u"width"_s].toDouble(), result[u"height"_s].toDouble()), name.constData());
        }
    }

    void allShowTheSameSpot()
    {
        for (const QJsonValue &one : cases(u"views"_s)) {
            const QByteArray name = one[u"name"_s].toString().toUtf8();
            const QSizeF pane = size(one[u"pane"_s]);
            const qreal aspect = one[u"pane"_s][2].toDouble();
            ComparedView view;
            for (const QJsonValue &step : one[u"steps"_s].toArray()) {
                view = view.within(pane, aspect);
                view = step[0].toString() == u"zoom"_s
                    ? view.zoomed(pane, aspect, step[1].toDouble(), {step[2].toDouble(), step[3].toDouble()})
                    : view.moved(pane, aspect, {step[1].toDouble(), step[2].toDouble()});
            }
            const QJsonValue expected = one[u"view"_s];
            QVERIFY2(isNear(view.scale, expected[0].toDouble()) && isNear(view.centre.x(), expected[1].toDouble())
                         && isNear(view.centre.y(), expected[2].toDouble()),
                     name.constData());
            for (const QJsonValue &shown : one[u"places"_s].toArray()) {
                const QRectF place = view.placed(size(shown[u"pane"_s]), shown[u"pane"_s][2].toDouble());
                const std::array<qreal, 4> sides{place.x(), place.y(), place.width(), place.height()};
                for (int side = 0; side < 4; ++side)
                    QVERIFY2(isNear(sides[size_t(side)], shown[u"place"_s][side].toDouble()), name.constData());
            }
        }
    }

    void whatCannotBeShownHasNoSize()
    {
        QCOMPARE(fitted({0, 300}, 1.5), QSizeF(0, 0));
        QCOMPARE(fitted({400, 300}, 0), QSizeF(0, 0));
        const ComparedView view{3, {0.2, 0.7}};
        QCOMPARE(view.zoomed({0, 0}, 1.5, 2, {1, 1}), view);
        QCOMPARE(view.zoomed({400, 300}, 1.5, 0, {1, 1}), view);
        QCOMPARE(view.moved({0, 0}, 1.5, {5, 5}), view);
        const ComparedView odd{std::nan(""), {std::nan(""), 0.5}};
        QCOMPARE(odd.within({400, 300}, 1.5), ComparedView());
        QCOMPARE(Arrangement::of({0, 0}, {}, 4).columns, 1);
    }

    void takingOutAndBringingBackFollowsTheSharedCases()
    {
        for (const QJsonValue &one : cases(u"steps"_s)) {
            const QByteArray name = one[u"name"_s].toString().toUtf8();
            const auto key = [](const QJsonValue &letter) { return qint64(letter.toString().at(0).unicode()); };
            const auto keys = [&](const QJsonValue &letters) {
                QList<qint64> keys;
                for (const QJsonValue &letter : letters.toArray())
                    keys.append(key(letter));
                return keys;
            };
            QList<qint64> there = keys(one[u"photos"_s]);
            Assets view;
            view.setRows(rows(there));
            Comparison comparison;
            comparison.start(&view, there);
            for (const QJsonValue &step : one[u"steps"_s].toArray()) {
                const QString what = step[0].toString();
                const qint64 photo = key(step[1]);
                if (what == u"focus"_s) {
                    comparison.focusOn(photo);
                } else if (what == u"takeOut"_s) {
                    comparison.takeOut(photo);
                } else if (what == u"bringBack"_s) {
                    comparison.bringBack(photo);
                } else {
                    there.removeOne(photo);
                    comparison.setRows(rows(there));
                }
            }
            QVERIFY2(comparison.shown() == keys(one[u"shown"_s]), name.constData());
            if (!one[u"out"_s].isUndefined())
                QVERIFY2(comparison.out() == keys(one[u"out"_s]), name.constData());
            const QJsonValue focus = one[u"focus"_s];
            QVERIFY2(comparison.focused() == (focus.isNull() ? -1 : key(focus)), name.constData());
        }
    }

    void theArrowsFollowTheSharedCases()
    {
        static const QHash<QString, std::pair<int, int>> steps{
            {u"left"_s, {-1, 0}}, {u"right"_s, {1, 0}}, {u"up"_s, {0, -1}}, {u"down"_s, {0, 1}}};
        for (const QJsonValue &one : cases(u"arrows"_s)) {
            const auto [across, down] = steps.value(one[u"towards"_s].toString());
            QCOMPARE(Comparison::indexAfter(one[u"index"_s].toInt(), one[u"count"_s].toInt(), one[u"columns"_s].toInt(),
                                            across, down),
                     one[u"result"_s].toInt());
        }
    }

    void beginsWithThePhotosOfAView()
    {
        View view;
        Comparison comparison;
        QVERIFY(comparison.start(&view, {2, 3, 4}));
        QCOMPARE(comparison.keys(), QList<qint64>({2, 3, 4}));
        QCOMPARE(comparison.shown(), comparison.keys());
        QCOMPARE(comparison.focused(), 2);
        QCOMPARE(comparison.longDateText(0), view.longDateText(view.indexOfKey(2)));
        QVERIFY(comparison.start(&view, {2, 3, 4}, 3));
        QCOMPARE(comparison.focused(), 3);
        QVERIFY(comparison.start(&view, {2, 3, 4}, 99));
        QCOMPARE(comparison.focused(), 2);
    }

    void fewerThanTwoPhotosAreNotEnough()
    {
        Assets view;
        rust::Vec<elea::bridge::AssetRow> given = rows({1, 2, 3});
        given[1].flags = kVideo;
        view.setRows(given);
        Comparison comparison;
        QVERIFY(!comparison.start(&view, {1, 2}));
        QCOMPARE(comparison.keys(), QList<qint64>({1}));
        QVERIFY(comparison.start(&view, {1, 2, 3}));
        QCOMPARE(comparison.shown(), QList<qint64>({1, 3}));
        QVERIFY(!comparison.start(&view, {}));
        QCOMPARE(comparison.focused(), -1);
    }

    void startsAnewWithoutWhatWasBefore()
    {
        View view;
        Comparison comparison;
        comparison.setRoom({1600, 900});
        comparison.start(&view, {1, 2, 3});
        comparison.takeOut(1);
        comparison.zoomBy(4, {10, 10}, 1.5);
        QSignalSpy lost(&comparison, &Comparison::lost);
        comparison.start(&view, {3, 4});
        QCOMPARE(comparison.shown(), QList<qint64>({3, 4}));
        QCOMPARE(comparison.out(), QList<qint64>());
        QCOMPARE(comparison.zoom(), 1.0);
        QCOMPARE(comparison.columns(), 2);
        QCOMPARE(lost.count(), 0);
    }

    void tellsHowManyWereLostButNotOfThoseTakenOut()
    {
        View view;
        Comparison comparison;
        comparison.start(&view, {1, 2, 3, 4});
        comparison.takeOut(4);
        QSignalSpy lost(&comparison, &Comparison::lost);
        comparison.setRows(rows({1, 2, 3}));
        QCOMPARE(lost.count(), 0);
        QCOMPARE(comparison.out(), QList<qint64>());
        comparison.setRows(rows({1}));
        QCOMPARE(lost.count(), 1);
        QCOMPARE(lost.takeFirst().at(0).toInt(), 2);
        // Restored elsewhere, it is back.
        comparison.setRows(rows({1, 2}));
        QCOMPARE(comparison.shown(), QList<qint64>({1, 2}));
        QCOMPARE(lost.count(), 0);
    }

    void fullSizeGoesToWhatThereIsMemoryFor()
    {
        for (const QJsonValue &one : cases(u"fullSize"_s)) {
            QList<qint64> needs;
            for (const QJsonValue &pixels : one[u"pixels"_s].toArray())
                needs.append(pixels.toInteger());
            const auto places = [](const QJsonValue &values) {
                QList<qsizetype> places;
                for (const QJsonValue &value : values.toArray())
                    places.append(value.toInt());
                return places;
            };
            QList<qsizetype> full = Comparison::atFullSize(needs, places(one[u"recent"_s]), one[u"most"_s].toInteger());
            std::ranges::sort(full);
            QVERIFY2(full == places(one[u"result"_s]), qPrintable(one[u"name"_s].toString()));
        }
    }

    void takesAnEighthOfTheMemoryButNeverMoreThanItsMost()
    {
        QCOMPARE(Comparison::memoryOf(4'000'000'000), 500'000'000);
        QCOMPARE(Comparison::memoryOf(64'000'000'000), 800'000'000);
        QCOMPARE(Comparison::memoryOf(-1), 0);
        QVERIFY(Comparison().memory() > 0);
    }

    void thePhotoWithTheFocusIsInFullSize()
    {
        Assets view;
        rust::Vec<elea::bridge::AssetRow> given = rows({1, 2, 3, 4});
        given[3].flags = kAlbumOnly;
        view.setRows(given);
        Comparison comparison;
        comparison.start(&view, {1, 2, 3, 4});
        // Nothing tells how large they are, so each may take 267 MB, and 15 MB go to each preview.
        comparison.setMemory(620'000'000);
        QCOMPARE(comparison.full(), QList<qint64>({1, 2}));
        comparison.focusOn(3);
        QCOMPARE(comparison.full(), QList<qint64>({3, 1}));
        comparison.takeOut(1);
        QCOMPARE(comparison.full(), QList<qint64>({3, 2}));
        comparison.setMemory(0);
        QCOMPARE(comparison.full(), QList<qint64>({3}));
        // Its picture is only had in the size of the album.
        comparison.focusOn(4);
        QCOMPARE(comparison.full(), QList<qint64>({3}));
        QVERIFY(comparison.pixels(0).isEmpty());
    }

    void remembersWhatHadTheFocus()
    {
        View view;
        Comparison comparison;
        comparison.start(&view, {1, 2, 3, 4});
        comparison.focusOn(3);
        comparison.focusOn(2);
        comparison.focusOn(3);
        comparison.focusOn(99);
        QCOMPARE(comparison.focused(), 3);
        QCOMPARE(comparison.recent(), QList<qint64>({2, 3, 1}));
    }

private:
    QJsonArray cases(const QString &name) const
    {
        const QJsonArray cases = m_cases[name].toArray();
        if (cases.isEmpty())
            qFatal("no cases for %s", qPrintable(name));
        return cases;
    }

    QJsonObject m_cases;
};

QTEST_MAIN(TestComparison)
#include "tst_comparison.moc"
