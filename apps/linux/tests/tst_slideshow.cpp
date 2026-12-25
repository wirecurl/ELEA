#include "assets.h"
#include "photolibrary.h"
#include "slideshow.h"

#include <QSignalSpy>
#include <QTemporaryDir>
#include <QTest>

using namespace Qt::StringLiterals;

namespace {

constexpr quint32 kVideo = 1 << 1;

rust::Vec<elea::bridge::AssetRow> rows(const QList<qint64> &keys, quint32 version = 0)
{
    rust::Vec<elea::bridge::AssetRow> rows;
    for (const qint64 key : keys) {
        const qint64 taken = 1'797'681'600 - key * 60;
        rows.push_back({key, taken, taken, 1.5F, 0x808080, key == 3 ? kVideo : 0, 0, version, 0});
    }
    return rows;
}

} // namespace

class TestSlideshow : public QObject
{
    Q_OBJECT

private slots:
    void init()
    {
        m_assets = std::make_unique<Assets>();
        m_assets->setRows(rows({1, 2, 3, 4, 5}));
        m_show = std::make_unique<Slideshow>();
    }

    void cleanup()
    {
        m_show.reset();
        m_assets.reset();
    }

    void showsOneOnceItsPictureIsThere()
    {
        start(1);
        QCOMPARE(m_show->shown(), -1);
        QVERIFY(m_show->waiting());
        QCOMPARE(wanted(), (QList<qint64>{2, 3, 4}));
        give(3);
        QCOMPARE(m_show->shown(), -1);
        give(2);
        QCOMPARE(m_show->shown(), 2);
        QCOMPARE(m_show->shownIndex(), 1);
        QCOMPARE(m_show->under(), -1);
        QCOMPARE(m_show->upcoming(), 3);
        QVERIFY(!m_show->waiting());

        m_show->next();
        QCOMPARE(m_show->shown(), 3);
        QCOMPARE(m_show->under(), 2);
        m_show->next();
        QVERIFY(m_show->waiting());
        QCOMPARE(m_show->shown(), 3);
        give(4);
        QCOMPARE(m_show->shown(), 4);
    }

    void holdsOnlyAFewPictures()
    {
        QList<qint64> many;
        for (qint64 key = 1; key <= 100; ++key)
            many.append(key);
        m_assets->setRows(rows(many));
        start(0);
        for (int step = 0; step < 60; ++step) {
            giveAll();
            QVERIFY(m_show->rowCount() <= 5);
            m_show->next();
        }
        giveAll();
        QCOMPARE(m_show->shown(), 61);
        m_show->covered(m_show->shown());
        QCOMPARE(wanted(), (QList<qint64>{61, 62, 63}));
    }

    void loadsNothingAheadWhileOneFadesIn()
    {
        start(0);
        giveAll();
        m_show->next();
        QCOMPARE(wanted(), (QList<qint64>{1, 2, 3}));
        QCOMPARE(m_show->upcoming(), -1);
        // Unless it is asked for.
        m_show->next();
        m_show->next();
        QCOMPARE(wanted(), (QList<qint64>{2, 3, 4}));
        give(4);
        m_show->covered(m_show->shown());
        QCOMPARE(wanted(), (QList<qint64>{4, 5, 1}));
        QCOMPARE(m_show->upcoming(), 5);
    }

    void whatComesInKeepsTheOneBelow()
    {
        start(0);
        giveAll();
        m_show->next();
        QCOMPARE(m_show->shown(), 2);
        m_show->covered(1);
        QCOMPARE(m_show->under(), 1);
        m_show->covered(2);
        QCOMPARE(m_show->under(), -1);
    }

    void startsOverWhereItBegan()
    {
        start(3);
        giveAll();
        QCOMPARE(m_show->shown(), 4);
        m_show->next();
        QCOMPARE(m_show->shown(), 5);
        m_show->covered(m_show->shown());
        QCOMPARE(m_show->upcoming(), 4);
        m_show->next();
        QCOMPARE(m_show->shown(), 4);
        // Back beyond the beginning, down to the first of the view.
        for (const qint64 key : {3, 2, 1}) {
            QVERIFY(m_show->canGoBack());
            m_show->previous();
            giveAll();
            QCOMPARE(m_show->shown(), key);
        }
        QVERIFY(!m_show->canGoBack());
        m_show->previous();
        QCOMPARE(m_show->shown(), 1);
    }

    void showsOnlyThePickedInTheOrderOfTheView()
    {
        start(4, {5, 2, 4});
        QCOMPARE(wanted(), (QList<qint64>{2, 4, 5}));
        giveAll();
        QCOMPARE(m_show->shown(), 2);
        m_show->next();
        QCOMPARE(m_show->shown(), 4);
        m_show->next();
        QCOMPARE(m_show->shown(), 5);
        m_show->next();
        QCOMPARE(m_show->shown(), 2);
    }

    void aSingleOneTakesItsTurnAgain()
    {
        start(0, {3});
        give(3);
        QCOMPARE(m_show->shown(), 3);
        QVERIFY(!m_show->canGoOn());
        const int turn = m_show->turn();
        m_show->next();
        QCOMPARE(m_show->shown(), 3);
        QCOMPARE(m_show->under(), -1);
        QCOMPARE(m_show->turn(), turn + 1);
    }

    void takesWhatIsKeptBeforeItPassesOneOver()
    {
        start(0);
        give(1);
        QVERIFY(source(2).contains(u"/full/"_s));
        refuse(2);
        QVERIFY(source(2).contains(u"/kept/"_s));
        refuse(2);
        QVERIFY(!m_show->offline());
        give(3);
        m_show->next();
        QCOMPARE(m_show->shown(), 3);
        // On the way back it is passed over as well.
        m_show->previous();
        lose(2);
        QCOMPARE(m_show->shown(), 1);
    }

    void goesForwardsWhereNothingIsLeftBefore()
    {
        start(2);
        giveAll();
        m_show->previous();
        lose(2);
        lose(1);
        QCOMPARE(m_show->shown(), 3);
        QVERIFY(!m_show->waiting());
        QVERIFY(!m_show->stuck());
    }

    void asksOnlyTheCacheOnceTheServerIsGone()
    {
        start(0);
        giveAll();
        for (const qint64 key : {4, 5}) {
            m_show->next();
            m_show->covered(m_show->shown());
            refuse(key);
            QVERIFY(!m_show->offline());
        }
        m_show->next();
        QCOMPARE(m_show->shown(), 3);
        give(4);
        m_show->next();
        give(5);
        m_show->covered(m_show->shown());
        refuse(1);
        // From now on nobody waits for the server.
        QVERIFY(m_show->offline());
        give(1);
        m_show->next();
        QCOMPARE(m_show->shown(), 1);
        m_show->covered(m_show->shown());
        QVERIFY(source(3).contains(u"/kept/"_s));

        m_show->reached();
        QVERIFY(!m_show->offline());
        give(2);
        m_show->next();
        m_show->covered(m_show->shown());
        QVERIFY(source(4).contains(u"/full/"_s));
    }

    void startsWithWhatIsKeptWhenOffline()
    {
        start(0, {}, true);
        QVERIFY(m_show->offline());
        for (const qint64 key : wanted())
            QVERIFY(source(key).contains(u"/kept/"_s));
        lose(1);
        give(2);
        QCOMPARE(m_show->shown(), 2);
    }

    void whatShowsStaysWithWhatIsKeptWhenItsNewPictureCannotBeHad()
    {
        start(0, {}, true);
        give(1);
        QVERIFY(source(1).contains(u"/kept/"_s));
        // The server has drawn it by now.
        m_assets->setRows(rows({1, 2, 3, 4, 5}, 7));
        QCOMPARE(source(1), PhotoLibrary::imageAddress(1, u"full"_s, 7));
        refuse(1);
        QCOMPARE(source(1), PhotoLibrary::imageAddress(1, u"kept"_s, 7));
        refuse(1);
        QCOMPARE(m_show->shown(), 1);
        QCOMPARE(source(1), PhotoLibrary::imageAddress(1, u"kept"_s, 7));
    }

    void saysSoOnlyWhenNothingCanBeShown()
    {
        start(0, {}, true);
        for (const qint64 key : {1, 2, 3, 4}) {
            lose(key);
            QVERIFY(!m_show->stuck());
        }
        lose(5);
        QVERIFY(m_show->stuck());
        QVERIFY(!m_show->waiting());
        QVERIFY(!m_show->canGoOn());
        QVERIFY(wanted().isEmpty());

        m_show->retry();
        QVERIFY(!m_show->stuck());
        QVERIFY(!m_show->offline());
        QCOMPARE(wanted().size(), 3);
        giveAll();
        QVERIFY(m_show->shown() > 0);
    }

    void goesOnByItselfWhenTheServerIsBack()
    {
        start(0, {1, 2}, true);
        lose(1);
        lose(2);
        QVERIFY(m_show->stuck());
        m_show->reached();
        QVERIFY(!m_show->stuck());
        giveAll();
        QVERIFY(m_show->shown() > 0);
    }

    void staysWithTheOnlyOneThereIs()
    {
        start(0);
        give(1);
        for (const qint64 key : {2, 3})
            lose(key);
        m_show->next();
        for (const qint64 key : {4, 5})
            lose(key);
        QCOMPARE(m_show->shown(), 1);
        QVERIFY(!m_show->stuck());
        QVERIFY(!m_show->waiting());
    }

    void followsTheLibrary()
    {
        start(1);
        giveAll();
        QCOMPARE(m_show->shown(), 2);
        // Two came before it, and the next one went.
        m_assets->setRows(rows({8, 9, 1, 2, 4, 5}));
        QCOMPARE(m_show->shown(), 2);
        QCOMPARE(m_show->shownIndex(), 3);
        QCOMPARE(m_show->upcoming(), 4);
        // In place of one that is gone the next one shows.
        m_assets->setRows(rows({8, 9, 1, 4, 5}));
        QCOMPARE(m_show->shown(), 4);
        // Without its picture yet, the one that is gone stays that long.
        m_assets->setRows(rows({8, 9, 1}));
        QCOMPARE(m_show->shown(), 4);
        QCOMPARE(m_show->shownIndex(), -1);
        QVERIFY(m_show->waiting());
        give(1);
        QCOMPARE(m_show->shown(), 1);
    }

    void leavesAtOnceWhatTheUserMayNotSeeAnyMore()
    {
        const QTemporaryDir directory;
        QVERIFY(directory.isValid());
        // It has none of them, so whatever goes from the view is out of the user's sight.
        PhotoLibrary library(directory.filePath(u"data"_s), directory.filePath(u"cache"_s));
        m_assets->setLibrary(&library);
        m_assets->setRows(rows({1, 2, 3, 4, 5}));
        start(0);
        giveAll();
        m_show->next();
        QCOMPARE(m_show->shown(), 2);
        QCOMPARE(m_show->under(), 1);
        m_assets->setRows(rows({2, 3, 4, 5}));
        QCOMPARE(m_show->under(), -1);
        QCOMPARE(m_show->shown(), 2);
        m_assets->setRows(rows({4, 5}));
        QCOMPARE(m_show->shown(), -1);
        QCOMPARE(wanted(), (QList<qint64>{4, 5}));
        QVERIFY(m_show->waiting());
        give(4);
        QCOMPARE(m_show->shown(), 4);
        QCOMPARE(m_show->under(), -1);
        m_show.reset();
        m_assets.reset();
    }

    void takesTheNewPictureOfAnEditedPhoto()
    {
        start(0);
        giveAll();
        QSignalSpy changed(m_show.get(), &Slideshow::dataChanged);
        m_assets->setRows(rows({1, 2, 3, 4, 5}, 7));
        QCOMPARE(changed.size(), 3);
        QVERIFY(source(1).endsWith(u"/7"_s));
        QCOMPARE(m_show->shown(), 1);
    }

    void endsWithNothingWhenAllAreGone()
    {
        start(0);
        giveAll();
        m_assets->setRows({});
        QVERIFY(m_show->empty());
        QCOMPARE(m_show->shown(), -1);
        QVERIFY(wanted().isEmpty());
        m_show->next();
        m_show->previous();
        QCOMPARE(m_show->shown(), -1);
    }

    void outlivesTheView()
    {
        start(0);
        giveAll();
        m_assets.reset();
        m_show->next();
        m_show->previous();
        QCOMPARE(m_show->shownIndex(), -1);
    }

    void tellsVideosFromPhotos()
    {
        start(1);
        QVERIFY(!m_show->data(m_show->index(0), Slideshow::VideoRole).toBool());
        QVERIFY(m_show->data(m_show->index(1), Slideshow::VideoRole).toBool());
    }

    void aSlideStaysForItsTime()
    {
        m_show->setSeconds(1);
        start(0);
        m_show->setRunning(true);
        QTest::qWait(300);
        giveAll();
        QElapsedTimer since;
        since.start();
        QTRY_COMPARE_WITH_TIMEOUT(m_show->shown(), 2, 3000);
        // From when it showed, not from when it was asked for.
        QVERIFY2(since.elapsed() >= 950, qPrintable(QString::number(since.elapsed())));
    }

    void aPauseKeepsTheTimeThatIsLeft()
    {
        m_show->setSeconds(2);
        start(0);
        giveAll();
        m_show->setRunning(true);
        QTest::qWait(700);
        m_show->setRunning(false);
        QTest::qWait(1500);
        QCOMPARE(m_show->shown(), 1);
        QElapsedTimer since;
        since.start();
        m_show->setRunning(true);
        QTRY_COMPARE_WITH_TIMEOUT(m_show->shown(), 2, 3000);
        QVERIFY2(since.elapsed() < 1800, qPrintable(QString::number(since.elapsed())));
    }

    void whatMovesIsSeenToItsEnd()
    {
        m_show->setSeconds(1);
        start(0);
        giveAll();
        m_show->setRunning(true);
        m_show->setMoving(true);
        QTest::qWait(1300);
        QCOMPARE(m_show->shown(), 1);
        m_show->setMoving(false);
        QCOMPARE(m_show->shown(), 2);
        // The next one has all of its time.
        QTest::qWait(300);
        QCOMPARE(m_show->shown(), 2);
    }

    void aShorterTimeAppliesAtOnce()
    {
        m_show->setSeconds(30);
        start(0);
        giveAll();
        m_show->setRunning(true);
        QTest::qWait(1100);
        m_show->setSeconds(1);
        QCOMPARE(m_show->shown(), 2);
    }

private:
    void start(int from, const QList<qint64> &only = {}, bool offline = false)
    {
        m_show->start(m_assets.get(), from, only, offline);
    }

    QList<qint64> wanted() const
    {
        QList<qint64> keys;
        for (int row = 0; row < m_show->rowCount(); ++row)
            keys.append(m_show->data(m_show->index(row), Slideshow::PhotoRole).toLongLong());
        return keys;
    }

    QString source(qint64 key) const
    {
        const qsizetype row = wanted().indexOf(key);
        return row < 0 ? QString() : m_show->data(m_show->index(int(row)), Slideshow::SourceRole).toString();
    }

    void tell(qint64 key, bool there)
    {
        m_show->arrived(key, there);
        QCoreApplication::sendPostedEvents(m_show.get());
    }

    void give(qint64 key) { tell(key, true); }

    void giveAll()
    {
        for (const qint64 key : wanted())
            give(key);
    }

    void refuse(qint64 key) { tell(key, false); }

    // Neither the server nor the cache has it.
    void lose(qint64 key)
    {
        if (source(key).contains(u"/full/"_s))
            refuse(key);
        refuse(key);
    }

    std::unique_ptr<Assets> m_assets;
    std::unique_ptr<Slideshow> m_show;
};

QTEST_GUILESS_MAIN(TestSlideshow)
#include "tst_slideshow.moc"
