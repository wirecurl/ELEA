#include "photolibrary.h"

#include <QJSEngine>
#include <QMetaEnum>
#include <QSignalSpy>
#include <QTemporaryDir>
#include <QTest>

using namespace Qt::StringLiterals;

class TestPhotoLibrary : public QObject
{
    Q_OBJECT

private slots:
    void reportsChangesItCannotMake()
    {
        QTemporaryDir directory;
        PhotoLibrary library(directory.filePath(u"data"_s), directory.filePath(u"cache"_s));
        QCOMPARE(library.pendingChanges(), 0);
        QCOMPARE(library.queueProblem(), PhotoLibrary::Problem::None);
        QSignalSpy failed(&library, &PhotoLibrary::changeFailed);

        library.setFavorite({1, 2}, true);
        library.emptyTrash();
        library.setDescription(1, u"Snow"_s);
        QCOMPARE(failed.count(), 3);
        QCOMPARE(failed.first().first().value<PhotoLibrary::Problem>(), PhotoLibrary::Problem::Other);
        QVERIFY(failed.first().last().toString().contains(u"signed in"_s));
        QCOMPARE(library.pendingChanges(), 0);
    }

    void takesKeysFromScripts()
    {
        QTemporaryDir directory;
        PhotoLibrary library(directory.filePath(u"data"_s), directory.filePath(u"cache"_s));
        QSignalSpy failed(&library, &PhotoLibrary::changeFailed);
        QJSEngine engine;
        engine.globalObject().setProperty(u"library"_s, engine.newQObject(&library));
        QJSEngine::setObjectOwnership(&library, QJSEngine::CppOwnership);

        const QJSValue result = engine.evaluate(u"library.trash([1, 2, 3]); library.addToAlbum('album', [4])"_s);
        QVERIFY2(!result.isError(), qPrintable(result.toString()));
        QCOMPARE(failed.count(), 2);
    }

    void movesNothingWithoutAnAccount()
    {
        QTemporaryDir directory;
        PhotoLibrary library(directory.filePath(u"data"_s), directory.filePath(u"cache"_s));
        QSignalSpy failed(&library, &PhotoLibrary::changeFailed);
        QSignalSpy moved(&library, &PhotoLibrary::moved);

        library.moveToLibrary({1, 2}, true);
        QCOMPARE(failed.count(), 1);
        QVERIFY(failed.first().last().toString().contains(u"signed in"_s));
        QCOMPARE(moved.count(), 0);
        QCOMPARE(library.whereabouts({1, 2}),
                 (QVariantMap{{u"personal"_s, false}, {u"shared"_s, false}, {u"others"_s, false}}));
    }

    void editsNothingWithoutAnAccount()
    {
        QTemporaryDir directory;
        PhotoLibrary library(directory.filePath(u"data"_s), directory.filePath(u"cache"_s));
        QSignalSpy failed(&library, &PhotoLibrary::changeFailed);

        QVERIFY(!library.turn({1, 2}, 1).isValid());
        QVERIFY(!library.resetEdits({1}).isValid());
        QVERIFY(!library.copyColour(1).isValid());
        QCOMPARE(failed.takeLast().first().value<PhotoLibrary::Problem>(), PhotoLibrary::Problem::Other);
        QVERIFY(!library.hasCopiedColour());
        // There is nothing to paste, so there is nobody to ask.
        QCOMPARE(library.pasteColour({1, 2}).toMap(), (QVariantMap{{u"count"_s, 0U}, {u"undo"_s, QString()}}));
        library.undoEdits(u"[]"_s);
        QVERIFY(!library.denyContent({1}, PhotoLibrary::Content::Receipt).isValid());
        QVERIFY(!library.recognise(1, {int(PhotoLibrary::Content::Document)}).isValid());
        library.undoContents(u"[]"_s);
        QCOMPARE(failed.count(), 6);
        for (const QList<QVariant> &signal : failed)
            QVERIFY(signal.last().toString().contains(u"signed in"_s));
        QVERIFY(library.originals(1).isEmpty());
        QVERIFY(!library.contents(1).isValid());
        QCOMPARE(library.pendingChanges(), 0);
    }

    void filesNothingInAnAlbumWithoutAnAccount()
    {
        QTemporaryDir directory;
        PhotoLibrary library(directory.filePath(u"data"_s), directory.filePath(u"cache"_s));
        QSignalSpy failed(&library, &PhotoLibrary::changeFailed);
        QSignalSpy filed(&library, &PhotoLibrary::filed);

        library.addToAlbum(u"album"_s, {1});
        library.removeFromAlbum(u"album"_s, {1});
        library.undoInAlbum(u"[]"_s);
        QVERIFY(!library.setAlbumCover(u"album"_s, 1));
        QCOMPARE(failed.count(), 4);
        QCOMPARE(filed.count(), 0);
    }

    void namesWherePicturesAre()
    {
        QTemporaryDir directory;
        const PhotoLibrary library(directory.filePath(u"data"_s), directory.filePath(u"cache"_s));
        QCOMPARE(library.imageSource(7, u"large"_s), u"image://asset/7/large/0"_s);
        QCOMPARE(library.imageSource(-1, u"large"_s), QString());
        QCOMPARE(library.faceSource(u"a-face"_s), u"image://asset/face/a-face/0"_s);
        QCOMPARE(library.faceSource({}), QString());
    }

    void choosesWhichLibrariesTimelinesShow()
    {
        QTemporaryDir directory;
        PhotoLibrary library(directory.filePath(u"data"_s), directory.filePath(u"cache"_s));
        QSignalSpy changed(&library, &PhotoLibrary::libraryFilterChanged);
        QCOMPARE(library.libraryFilter(), PhotoLibrary::LibraryFilter::All);
        QVERIFY(!library.hasSharedLibrary());

        library.setLibraryFilter(PhotoLibrary::LibraryFilter::Shared);
        library.setLibraryFilter(PhotoLibrary::LibraryFilter::Shared);
        QCOMPARE(library.libraryFilter(), PhotoLibrary::LibraryFilter::Shared);
        QCOMPARE(changed.count(), 1);
        library.setLibraryFilter(PhotoLibrary::LibraryFilter::Personal);
        QCOMPARE(library.libraryFilter(), PhotoLibrary::LibraryFilter::Personal);
        QCOMPARE(changed.count(), 2);

        // As after leaving the shared library: without one nothing stays left out.
        QTRY_COMPARE(library.libraryFilter(), PhotoLibrary::LibraryFilter::All);
        QCOMPARE(changed.count(), 3);
    }

    void reportsWhySigningInFailed()
    {
        QTemporaryDir directory;
        PhotoLibrary library(directory.filePath(u"data"_s), directory.filePath(u"cache"_s));
        QSignalSpy failed(&library, &PhotoLibrary::signInFailed);
        QSignalSpy succeeded(&library, &PhotoLibrary::signInSucceeded);

        library.signInElea(u"not a server"_s, u"ada"_s, u"a long enough password"_s);
        QVERIFY(library.signingIn());
        QVERIFY(failed.wait());
        QCOMPARE(failed.first().first().value<PhotoLibrary::Problem>(), PhotoLibrary::Problem::InvalidAddress);
        QVERIFY(!library.signingIn());
        QVERIFY(!library.signedIn());
        QCOMPARE(succeeded.count(), 0);
    }

    void signsOutInTheBackground()
    {
        QTemporaryDir directory;
        PhotoLibrary library(directory.filePath(u"data"_s), directory.filePath(u"cache"_s));
        QSignalSpy signingOut(&library, &PhotoLibrary::signingOutChanged);
        QSignalSpy failed(&library, &PhotoLibrary::signOutFailed);

        library.signOut();
        QVERIFY(library.signingOut());
        QTRY_VERIFY(!library.signingOut());
        QCOMPARE(signingOut.count(), 2);
        QCOMPARE(failed.count(), 0);
        QVERIFY(!library.signedIn());
    }

    void hasNoNoticesSignedOutAndSaysWhyNoneCanBeChanged()
    {
        QTemporaryDir directory;
        PhotoLibrary library(directory.filePath(u"data"_s), directory.filePath(u"cache"_s));
        QSignalSpy saving(&library, &PhotoLibrary::savingNoticesChanged);
        QSignalSpy failed(&library, &PhotoLibrary::changeFailed);
        QSignalSpy changed(&library, &PhotoLibrary::noticesChanged);
        QCOMPARE(library.notices(), QVariantList());
        QCOMPARE(library.unseenNotices(), 0);
        QVERIFY(!library.noticeSettingsKnown());

        library.markNoticeSeen(u"01a29d1d-c1f0-77f3-921e-35c81bc51624"_s);
        QSignalSpy retired(&library, &PhotoLibrary::deviceRetired);
        library.retireDevice(u"01a29d1d-c1f0-77f3-921e-35c81bc51624"_s, u"Pixel"_s);
        library.setTrashNotices(false);
        QVERIFY(library.savingNotices());
        QTRY_COMPARE(failed.count(), 3);
        QCOMPARE(retired.count(), 0);
        QVERIFY(!library.savingNotices());
        QCOMPARE(saving.count(), 2);
        QVERIFY(failed.first().last().toString().contains(u"signed in"_s));
        QCOMPARE(changed.count(), 0);
        QVERIFY(!library.noticeSettingsKnown());
    }

    void saysWhatIsSpecialAboutAnAlbum()
    {
        elea::bridge::AlbumSummary album{};
        album.role = elea::bridge::AlbumRole::Owner;
        QCOMPARE(PhotoLibrary::aboutAlbum(album), QStringList());
        // All that Immich tells.
        album.shared = true;
        QCOMPARE(PhotoLibrary::aboutAlbum(album), QStringList{u"Shared"_s});
        album.members = 2;
        album.lacks_criteria = true;
        QCOMPARE(PhotoLibrary::aboutAlbum(album),
                 (QStringList{u"Check the criteria"_s, u"Shared with 2 person(s)"_s}));
        album.role = elea::bridge::AlbumRole::Viewer;
        album.owner = "Ben %1";
        album.lacks_criteria = false;
        QCOMPARE(PhotoLibrary::aboutAlbum(album), QStringList{u"Shared by Ben %1"_s});
    }

    void describesEveryProblem()
    {
        const QMetaEnum problems = QMetaEnum::fromType<PhotoLibrary::Problem>();
        for (int i = 0; i < problems.keyCount(); ++i) {
            const auto problem = PhotoLibrary::Problem(problems.value(i));
            QCOMPARE(PhotoLibrary::describe(problem).isEmpty(), problem == PhotoLibrary::Problem::None);
        }
        QVERIFY(PhotoLibrary::describe(PhotoLibrary::Problem::SignedOut)
                != PhotoLibrary::describe(PhotoLibrary::Problem::Unauthorized));
        QVERIFY(PhotoLibrary::describe(PhotoLibrary::Problem::AssetTrashed)
                != PhotoLibrary::describe(PhotoLibrary::Problem::Other));
    }
};

QTEST_GUILESS_MAIN(TestPhotoLibrary)
#include "tst_photolibrary.moc"
