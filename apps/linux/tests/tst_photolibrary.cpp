#include "photolibrary.h"

#include <QJSEngine>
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
};

QTEST_GUILESS_MAIN(TestPhotoLibrary)
#include "tst_photolibrary.moc"
