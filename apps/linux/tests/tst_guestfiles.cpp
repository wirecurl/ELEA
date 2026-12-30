#include "guestdesk.h"
#include "guestfiles.h"
#include "guestlists.h"

#include <QSignalSpy>
#include <QTemporaryDir>
#include <QTest>

using namespace Qt::StringLiterals;
using elea::bridge::GuestDuplicate;
using elea::bridge::GuestFileState;

namespace {

constexpr GuestSample kChecking{.state = GuestFileState::Checking, .durationMs = 0, .duplicate = GuestDuplicate::None, .seconds = 90};
constexpr GuestSample kUnreadable{.state = GuestFileState::Unreadable, .durationMs = 0, .duplicate = GuestDuplicate::None, .seconds = 90};
constexpr qint64 kKey = kFirstGuestKey;

QString note(const GuestFiles &files, qint64 key)
{
    const QList<FoundPiece> pieces = files.noteOf(key);
    return pieces.isEmpty() ? QString() : pieces.first().text;
}

} // namespace

class TestGuestFiles : public QObject
{
    Q_OBJECT

private slots:
    void saysWhoSentWhatAndWhereItGoes()
    {
        GuestFiles files;
        files.setList(guestList({{"Mia %1 <b>", "Lake %2", "Party", {{}, {}, {}}}, {"Ben", nullptr, "", {{}}}}));
        QCOMPARE(files.count(), 4);
        const QVariantMap lake = files.batchOf(kKey + 2);
        QCOMPARE(lake[u"name"_s].toString(), u"Mia %1 <b> (guest)"_s);
        QCOMPARE(lake[u"about"_s].toString(), u"For Lake %2  ·  through “Party”"_s);
        QVERIFY(lake[u"times"_s].toString().contains(u"Will be deleted on "_s));
        QCOMPARE(lake[u"first"_s].toInt(), 0);
        QCOMPARE(lake[u"count"_s].toInt(), 3);
        const QVariantMap gone = files.batchOf(kKey + 3);
        QCOMPARE(gone[u"about"_s].toString(), u"The album no longer exists"_s);
        QCOMPARE(gone[u"first"_s].toInt(), 3);

        QCOMPARE(files.albumsOf({kKey, kKey + 1, kKey + 3}), QStringList{u"Lake %2"_s});
        QCOMPARE(files.idsOf({kKey + 3, kKey}), (QStringList{u"file-3"_s, u"file-0"_s}));
        // It may have been decided about elsewhere.
        QVERIFY(files.batchOf(kKey + 4).isEmpty());
        QVERIFY(files.fileOf(-1).isEmpty());
        QCOMPARE(files.idsOf({kKey + 4}), QStringList());
        QVERIFY(files.noteOf(kKey + 4).isEmpty());
    }

    void notesWhatToKnowBeforeDeciding()
    {
        GuestFiles files;
        const QList<GuestSample> samples{
            {},
            {.state = GuestFileState::Ready, .durationMs = 62'000, .duplicate = GuestDuplicate::None, .seconds = 90},
            {.state = GuestFileState::Ready, .durationMs = 62'000, .duplicate = GuestDuplicate::Same, .seconds = 90},
            {.state = GuestFileState::Ready, .durationMs = 0, .duplicate = GuestDuplicate::Similar, .seconds = 90},
            {.state = GuestFileState::Ready, .durationMs = 0, .duplicate = GuestDuplicate::SameInTrash, .seconds = 90},
            {.state = GuestFileState::Ready, .durationMs = 0, .duplicate = GuestDuplicate::SimilarInTrash, .seconds = 90},
            kChecking,
            kUnreadable,
        };
        files.setList(guestList({{"Mia", "Lake", "", samples}}));
        const QStringList wanted{QString(),
                                 u"1:02"_s,
                                 u"1:02  ·  You already have this"_s,
                                 u"You have a similar one"_s,
                                 u"Already in your trash"_s,
                                 u"A similar one is in your trash"_s,
                                 u"Being checked"_s,
                                 u"Can’t be read"_s};
        for (qsizetype i = 0; i < wanted.size(); ++i)
            QCOMPARE(note(files, kKey + i), wanted[i]);
        QCOMPARE(files.fileOf(kKey + 2)[u"called"_s].toString(), u"Video, 1:02, Mia (guest), You already have this"_s);
        QCOMPARE(files.fileOf(kKey)[u"called"_s].toString(), u"Photo, Mia (guest)"_s);
    }

    void refusedOnesSayHowLongTheyStay()
    {
        GuestFiles files;
        files.setFilter(GuestFiles::Filter::Refused);
        constexpr qint64 day = 24 * 60 * 60;
        const auto of = [](qint64 seconds) {
            return GuestSample{.state = GuestFileState::Ready, .durationMs = 0, .duplicate = GuestDuplicate::None, .seconds = seconds};
        };
        files.setList(guestList({{"Mia", "Lake", "", {of(-5), of(60), of(day + 60)}}}));
        QCOMPARE(note(files, kKey), u"Deleted soon"_s);
        QCOMPARE(note(files, kKey + 1), u"1 day(s) left"_s);
        QCOMPARE(note(files, kKey + 2), u"2 day(s) left"_s);
        QVERIFY(!files.batchOf(kKey)[u"times"_s].toString().contains(u"deleted"_s));
        QCOMPARE(files.scopeId(), u"refused"_s);
    }

    void saysWhatStays()
    {
        GuestFiles files;
        files.setList(guestList({{"Mia", "Lake", "", {{}, kChecking, kChecking, kUnreadable}}}));
        QCOMPARE(files.obstacleOf({kKey}), QString());
        QCOMPARE(files.obstacleOf({}), QString());
        QCOMPARE(files.obstacleOf({kKey, kKey + 1, kKey + 2}), u"Stays here: 2 still being checked"_s);
        QCOMPARE(files.obstacleOf({kKey, kKey + 1, kKey + 3}),
                 u"Stays here: 1 still being checked, 1 that can’t be read"_s);
        QCOMPARE(files.obstacleOf({kKey + 1, kKey + 3}), u"Still being checked. You can accept it in a moment."_s);
        QCOMPARE(files.obstacleOf({kKey + 3}), u"The server can’t read this file, so it can only be declined."_s);
        QCOMPARE(files.acceptable({kKey + 3, kKey, kKey + 1, kKey + 9}), QList<qint64>{kKey});
    }

    void cutsNamesWhereASentenceIsStillReadAsOne_data()
    {
        QTest::addColumn<QString>("name");
        QTest::addColumn<QString>("cut");
        QTest::newRow("short") << u"Mia"_s << u"Mia"_s;
        QTest::newRow("empty") << QString() << QString();
        QTest::newRow("fits") << QString(40, u'a') << QString(40, u'a');
        QTest::newRow("long") << QString(100, u'a') << QString(39, u'a') + u'…';
        QTest::newRow("at a space") << QString(38, u'a') + u" and more"_s << QString(38, u'a') + u'…';
        // Half of a letter would be none.
        QTest::newRow("at an emoji") << QString(38, u'a') + u"🌊🌊"_s << QString(38, u'a') + u'…';
    }

    void cutsNamesWhereASentenceIsStillReadAsOne()
    {
        QFETCH(const QString, name);
        QFETCH(const QString, cut);
        QCOMPARE(GuestFiles::withinSentence(name), cut);
    }

    void isThereOnceTheServerHasOrTakesAny_data()
    {
        QTest::addColumn<bool>("known");
        QTest::addColumn<bool>("enabled");
        QTest::addColumn<int>("waiting");
        QTest::addColumn<int>("refused");
        QTest::addColumn<bool>("offered");
        QTest::newRow("an old server, or not asked yet") << false << false << 0 << 0 << false;
        QTest::newRow("guests may send") << true << true << 0 << 0 << true;
        QTest::newRow("guests may not") << true << false << 0 << 0 << false;
        QTest::newRow("no more guests, but some wait") << true << false << 2 << 0 << true;
        QTest::newRow("no more guests, but some can be put back") << true << false << 0 << 1 << true;
    }

    void isThereOnceTheServerHasOrTakesAny()
    {
        QFETCH(const bool, known);
        QFETCH(const bool, enabled);
        QFETCH(const int, waiting);
        QFETCH(const int, refused);
        QFETCH(const bool, offered);
        GuestDesk desk;
        desk.setSummary({known, enabled, quint32(waiting), quint32(refused)});
        QCOMPARE(desk.offered(), offered);
        // Nobody is told that guests may not before the server said so.
        QCOMPARE(desk.enabled(), !known || enabled);
        QCOMPARE(desk.waiting(), waiting);
    }

    void tellsWhenADecisionFails()
    {
        const QTemporaryDir directory;
        // Nobody is signed in, so it refuses everything.
        PhotoLibrary library(directory.filePath(u"data"_s), directory.filePath(u"cache"_s));
        GuestDesk desk;
        desk.setLibrary(&library);
        GuestFiles files;
        files.setList(guestList({{"Mia", "Lake", "", {{}, kChecking}}}));
        QSignalSpy failed(&desk, &GuestDesk::failed);
        QSignalSpy done(&desk, &GuestDesk::done);

        // Nothing that can be taken in is among them.
        desk.decide(GuestDesk::Decision::Accept, &files, {kKey + 1, kKey + 9});
        QVERIFY(!desk.busy());
        desk.decide(GuestDesk::Decision::Refuse, &files, {kKey, kKey + 1});
        QVERIFY(desk.busy());
        // The next decision waits; what takes one back has its turn.
        desk.decide(GuestDesk::Decision::Refuse, &files, {kKey});
        desk.undoRefusal({u"file-0"_s});
        QTRY_VERIFY(!desk.busy());
        QCOMPARE(failed.size(), 2);
        QCOMPARE(failed.first().first().value<PhotoLibrary::Problem>(), PhotoLibrary::Problem::Other);
        QCOMPARE(failed.first().last().toBool(), false);
        QCOMPARE(done.size(), 0);
    }

    void endsWithARequestOnItsWay()
    {
        const QTemporaryDir directory;
        PhotoLibrary library(directory.filePath(u"data"_s), directory.filePath(u"cache"_s));
        {
            GuestDesk desk;
            desk.setLibrary(&library);
            GuestFiles files;
            files.setLibrary(&library);
            files.load();
            files.setList(guestList({{"Mia", "Lake", "", {{}}}}));
            desk.decide(GuestDesk::Decision::Refuse, &files, {kKey});
            QVERIFY(desk.busy() && files.loading());
        }
        library.workers().waitForDone();
        QCoreApplication::processEvents();
    }

    void saysWhyTheyAreNotThere()
    {
        const QTemporaryDir directory;
        PhotoLibrary library(directory.filePath(u"data"_s), directory.filePath(u"cache"_s));
        GuestFiles files;
        files.setLibrary(&library);
        QVERIFY(!files.known() && !files.current());
        files.load();
        // The answer to the question before is not for this list.
        files.setFilter(GuestFiles::Filter::Refused);
        files.load();
        QVERIFY(files.loading());
        QTRY_VERIFY(!files.loading());
        QCOMPARE(files.problem(), PhotoLibrary::Problem::Other);
        files.setFilter(GuestFiles::Filter::Waiting);
        QCOMPARE(files.problem(), PhotoLibrary::Problem::None);
    }
};

QTEST_GUILESS_MAIN(TestGuestFiles)
#include "tst_guestfiles.moc"
