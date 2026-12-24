#include "albummembers.h"

#include <QSignalSpy>
#include <QTemporaryDir>
#include <QTest>

using namespace Qt::StringLiterals;

namespace {

const QString id = u"0199c2a4-0000-7000-8000-000000000001"_s;

elea::bridge::AlbumSharing lake()
{
    elea::bridge::AlbumSharing sharing{};
    sharing.owner = {rust::String("Anna"), true};
    sharing.members.push_back({rust::String("b"), rust::String("Ben"), false, true, 3});
    sharing.members.push_back({rust::String("c"), rust::String("Clara"), false, false, 0});
    sharing.allows_downloads = true;
    sharing.shareable = true;
    return sharing;
}

} // namespace

class TestAlbumMembers : public QObject
{
    Q_OBJECT

private slots:
    void showsWhomTheAlbumIsSharedWith()
    {
        AlbumMembers members;
        QCOMPARE(members.status(), AlbumMembers::Status::None);
        members.setSharing(lake());
        QCOMPARE(members.status(), AlbumMembers::Status::Ready);
        QCOMPARE(members.owner(), (QVariantMap{{u"name"_s, u"Anna"_s}, {u"isUser"_s, true}}));
        QCOMPARE(members.members().size(), 2);
        const QVariantMap ben = members.members().constFirst().toMap();
        QCOMPARE(ben[u"id"_s], u"b"_s);
        QCOMPARE(ben[u"name"_s], u"Ben"_s);
        QCOMPARE(ben[u"isUser"_s], false);
        QCOMPARE(ben[u"canAdd"_s], true);
        QCOMPARE(ben[u"count"_s], 3);
        QVERIFY(members.allowsDownloads());
        QVERIFY(members.shareable());
    }

    void showsNobodyOnceTheServerSaysNo()
    {
        AlbumMembers members;
        members.setSharing(lake());
        elea::bridge::AlbumSharing gone{};
        gone.error = elea::bridge::ErrorKind::AlbumGone;
        members.setSharing(gone);
        QCOMPARE(members.status(), AlbumMembers::Status::Failed);
        QCOMPARE(members.problem(), PhotoLibrary::Problem::AlbumGone);
        QCOMPARE(members.members(), QVariantList{});
        QVERIFY(!members.shareable());
        QVERIFY(!members.allowsDownloads());
    }

    void forgetsWhatAnotherAlbumWas()
    {
        AlbumMembers members;
        members.setAlbum(u"lake"_s);
        members.setSharing(lake());
        elea::bridge::PeopleResult people{};
        people.people.push_back({rust::String("d"), rust::String("Dora")});
        members.setCandidates(people);
        QCOMPARE(members.candidates(), (QVariantList{QVariantMap{{u"value"_s, u"d"_s}, {u"label"_s, u"Dora"_s}}}));
        QCOMPARE(members.candidatesStatus(), AlbumMembers::Status::Ready);

        members.setAlbum(u"garden"_s);
        QCOMPARE(members.status(), AlbumMembers::Status::None);
        QCOMPARE(members.candidatesStatus(), AlbumMembers::Status::None);
        QCOMPARE(members.candidates(), QVariantList{});
    }

    void ignoresAnswersAboutTheAlbumBefore()
    {
        QTemporaryDir directory;
        PhotoLibrary library(directory.filePath(u"data"_s), directory.filePath(u"cache"_s));
        AlbumMembers members;
        members.setLibrary(&library);
        members.setAlbum(u"lake"_s);
        members.load();
        members.loadCandidates();
        members.setAlbum(u"garden"_s);
        QVERIFY(library.workers().waitForDone(10'000));
        QCoreApplication::processEvents();
        QCOMPARE(members.status(), AlbumMembers::Status::None);
        QCOMPARE(members.candidatesStatus(), AlbumMembers::Status::None);
    }

    void makesOneChangeAtATimeAndSaysWhyItFailed()
    {
        QTemporaryDir directory;
        PhotoLibrary library(directory.filePath(u"data"_s), directory.filePath(u"cache"_s));
        AlbumMembers members;
        members.setLibrary(&library);
        members.setAlbum(id);
        members.setSharing(lake());
        QSignalSpy busy(&members, &AlbumMembers::busyChanged);
        QSignalSpy done(&members, &AlbumMembers::done);
        QSignalSpy failed(&members, &AlbumMembers::failed);

        members.unshare(id);
        QVERIFY(members.busy());
        members.allowDownloads(false);
        QVERIFY(failed.wait());
        QCOMPARE(failed.count(), 1);
        QVERIFY(failed.first().last().toString().contains(u"signed in"_s));
        QCOMPARE(done.count(), 0);
        QVERIFY(!members.busy());
        QCOMPARE(busy.count(), 2);
        // What was shown may be out of date, so it was read again.
        QCOMPARE(members.status(), AlbumMembers::Status::Failed);
    }

    void outlivesNoAnswerThatComesTooLate()
    {
        QTemporaryDir directory;
        PhotoLibrary library(directory.filePath(u"data"_s), directory.filePath(u"cache"_s));
        {
            AlbumMembers members;
            members.setLibrary(&library);
            members.setAlbum(id);
            members.load();
            members.leave();
        }
        QVERIFY(library.workers().waitForDone(10'000));
        QCoreApplication::processEvents();
    }
};

QTEST_GUILESS_MAIN(TestAlbumMembers)
#include "tst_albummembers.moc"
