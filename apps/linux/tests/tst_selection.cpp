#include "assets.h"
#include "selection.h"

#include <QSignalSpy>
#include <QTest>

namespace {

constexpr qint64 kStart = 1'797'681'600;
constexpr quint32 kFavorite = 1;
constexpr quint32 kTrashed = 1 << 4;
constexpr quint32 kAlbumOnly = 1 << 7;
constexpr quint32 kRemovable = 1 << 8;

// Keys firstKey, firstKey + 1, … newest first; favourites as given.
rust::Vec<elea::bridge::AssetRow> rows(const QList<qint64> &keys, const QSet<qint64> &favorites = {})
{
    rust::Vec<elea::bridge::AssetRow> result;
    for (qsizetype i = 0; i < keys.size(); ++i) {
        const qint64 key = keys[i];
        const qint64 taken = kStart - i * 60;
        result.push_back({key, taken, taken, 1.5F, 0x808080, favorites.contains(key) ? kFavorite : 0U, 0, 0, 0});
    }
    return result;
}

} // namespace

class TestSelection : public QObject
{
    Q_OBJECT

private slots:
    void init()
    {
        m_assets = std::make_unique<Assets>();
        m_assets->setRows(rows({10, 11, 12, 13, 14, 15}, {11, 12}));
        m_selection = std::make_unique<Selection>();
        m_selection->setAssets(m_assets.get());
    }

    void toggleActivatesAndPicksOrDrops()
    {
        QSignalSpy active(m_selection.get(), &Selection::activeChanged);
        m_selection->toggle(2);
        QVERIFY(m_selection->active());
        QCOMPARE(active.count(), 1);
        QCOMPARE(m_selection->keys(), (QList<qint64>{12}));
        m_selection->toggle(2);
        QCOMPARE(m_selection->count(), 0);
        QVERIFY(m_selection->active());
    }

    void aGroupIsPickedWholeOrDropped()
    {
        m_selection->toggle(1);
        m_selection->toggle(4);
        m_selection->toggleAll(1, 2);
        QCOMPARE(m_selection->keys(), (QList<qint64>{11, 12, 14}));
        m_selection->toggleAll(1, 2);
        QCOMPARE(m_selection->keys(), (QList<qint64>{14}));
        // As far as there are any.
        m_selection->toggleAll(5, 9);
        QCOMPARE(m_selection->keys(), (QList<qint64>{14, 15}));
        m_selection->toggleAll(6, 2);
        QCOMPARE(m_selection->count(), 2);
    }

    void toggleOutsideTheAssetsDoesNothing()
    {
        m_selection->toggle(-1);
        m_selection->toggle(6);
        QVERIFY(!m_selection->active());
        QCOMPARE(m_selection->count(), 0);
    }

    void keysComeInDisplayOrder()
    {
        m_selection->toggle(4);
        m_selection->toggle(0);
        m_selection->toggle(2);
        QCOMPARE(m_selection->keys(), (QList<qint64>{10, 12, 14}));
    }

    void extendPicksTheRangeFromTheLastToggle()
    {
        m_selection->toggle(1);
        m_selection->extend(4);
        QCOMPARE(m_selection->keys(), (QList<qint64>{11, 12, 13, 14}));
        m_selection->toggle(5);
        m_selection->extend(3);
        QCOMPARE(m_selection->keys(), (QList<qint64>{11, 12, 13, 14, 15}));
    }

    void extendStartsFromTheGivenAssetWithoutAnAnchor()
    {
        m_selection->extend(3, 1);
        QCOMPARE(m_selection->keys(), (QList<qint64>{11, 12, 13}));
        // The asset it started from stays the anchor.
        m_selection->extend(0, 5);
        QCOMPARE(m_selection->keys(), (QList<qint64>{10, 11, 12, 13}));
        m_selection->clear();
        m_selection->extend(2, 9);
        QCOMPARE(m_selection->keys(), (QList<qint64>{12}));
    }

    void extendWithoutAnAnchorToggles()
    {
        m_selection->extend(3);
        QCOMPARE(m_selection->keys(), (QList<qint64>{13}));
    }

    void extendFromAnAnchorThatLeftToggles()
    {
        m_selection->toggle(0);
        m_assets->setRows(rows({11, 12, 13, 14, 15}));
        m_selection->extend(3);
        QCOMPARE(m_selection->keys(), (QList<qint64>{14}));
    }

    void selectAllPicksEverything()
    {
        m_selection->selectAll();
        QVERIFY(m_selection->active());
        QCOMPARE(m_selection->count(), 6);
    }

    void aSweepPicksWhatLiesBetween()
    {
        m_selection->beginSweep(1);
        QVERIFY(m_selection->active());
        QCOMPARE(m_selection->keys(), (QList<qint64>{11}));
        m_selection->sweepTo(4);
        QCOMPARE(m_selection->keys(), (QList<qint64>{11, 12, 13, 14}));
        // Sweeping back gives up what it passed.
        m_selection->sweepTo(0);
        QCOMPARE(m_selection->keys(), (QList<qint64>{10, 11}));
    }

    void aSweepKeepsWhatLiesOutside()
    {
        m_selection->toggle(5);
        m_selection->beginSweep(0);
        m_selection->sweepTo(2);
        QCOMPARE(m_selection->keys(), (QList<qint64>{10, 11, 12, 15}));
    }

    void aSweepFromAPickedPhotoDrops()
    {
        m_selection->selectAll();
        m_selection->beginSweep(2);
        QCOMPARE(m_selection->keys(), (QList<qint64>{10, 11, 13, 14, 15}));
        m_selection->sweepTo(4);
        QCOMPARE(m_selection->keys(), (QList<qint64>{10, 11, 15}));
        m_selection->sweepTo(1);
        QCOMPARE(m_selection->keys(), (QList<qint64>{10, 13, 14, 15}));
        QVERIFY(m_selection->active());
    }

    void aSweepStartsWhereShiftExtends()
    {
        m_selection->beginSweep(1);
        m_selection->sweepTo(2);
        m_selection->extend(4);
        QCOMPARE(m_selection->keys(), (QList<qint64>{11, 12, 13, 14}));
    }

    void aSweepIgnoresWhatIsNotThere()
    {
        m_selection->beginSweep(99);
        QVERIFY(!m_selection->active());
        m_selection->beginSweep(1);
        m_selection->sweepTo(99);
        QCOMPARE(m_selection->keys(), (QList<qint64>{11}));
        // The photo it began on leaves.
        m_assets->setRows(rows({10, 12, 13, 14, 15}));
        m_selection->sweepTo(3);
        QCOMPARE(m_selection->count(), 0);
    }

    void allFavoriteNeedsEveryPickedAsset()
    {
        QVERIFY(!m_selection->allFavorite());
        m_selection->toggle(1);
        m_selection->toggle(2);
        QVERIFY(m_selection->allFavorite());
        m_selection->toggle(3);
        QVERIFY(!m_selection->allFavorite());
    }

    void tellsWhatMayBeDoneWithAllThatIsPicked()
    {
        QVERIFY(!m_selection->anyAlbumOnly() && !m_selection->allRemovable());
        auto shown = rows({10, 11, 12});
        shown[0].flags = kRemovable;
        shown[1].flags = kRemovable | kAlbumOnly;
        shown[2].flags = kAlbumOnly;
        m_assets->setRows(shown);
        m_selection->toggle(0);
        QVERIFY(!m_selection->anyAlbumOnly() && m_selection->allRemovable());
        m_selection->toggle(1);
        QVERIFY(m_selection->anyAlbumOnly() && m_selection->allRemovable());
        m_selection->toggle(2);
        QVERIFY(m_selection->anyAlbumOnly() && !m_selection->allRemovable());
        QVERIFY(!m_selection->allAlbumOnly());
        m_selection->toggle(0);
        QVERIFY(m_selection->allAlbumOnly());
        m_selection->clear();
        QVERIFY(!m_selection->allAlbumOnly());
    }

    void tellsWhetherAllThatIsPickedIsInTheTrash()
    {
        QVERIFY(!m_selection->allTrashed());
        auto shown = rows({10, 11});
        shown[0].flags = kTrashed;
        m_assets->setRows(shown);
        m_selection->toggle(0);
        QVERIFY(m_selection->allTrashed());
        m_selection->toggle(1);
        QVERIFY(!m_selection->allTrashed());
    }

    void assetsThatLeaveDropOut()
    {
        m_selection->selectAll();
        QSignalSpy changed(m_selection.get(), &Selection::changed);
        m_assets->setRows(rows({11, 13, 20}));
        QCOMPARE(changed.count(), 1);
        QCOMPARE(m_selection->keys(), (QList<qint64>{11, 13}));
    }

    void aReloadThatKeepsTheKeysStillTellsWhatChanged()
    {
        m_selection->toggle(3);
        QVERIFY(!m_selection->allFavorite());
        QSignalSpy changed(m_selection.get(), &Selection::changed);
        m_assets->setRows(rows({10, 11, 12, 13, 14, 15}, {13}));
        QCOMPARE(changed.count(), 1);
        QVERIFY(m_selection->allFavorite());
    }

    void leavingDropsWhatWasPicked()
    {
        m_selection->toggle(1);
        m_selection->setActive(false);
        QCOMPARE(m_selection->count(), 0);
        m_selection->extend(3);
        QCOMPARE(m_selection->keys(), (QList<qint64>{13}));
    }

    void withoutAssetsNothingIsPicked()
    {
        Selection selection;
        selection.toggle(0);
        selection.selectAll();
        QVERIFY(!selection.active());
        QCOMPARE(selection.count(), 0);
        QCOMPARE(selection.keys(), QList<qint64>());
    }

    void assetsThatGoAwayEmptyTheSelection()
    {
        m_selection->selectAll();
        m_assets.reset();
        QCOMPARE(m_selection->keys(), QList<qint64>());
    }

private:
    std::unique_ptr<Assets> m_assets;
    std::unique_ptr<Selection> m_selection;
};

QTEST_GUILESS_MAIN(TestSelection)
#include "tst_selection.moc"
