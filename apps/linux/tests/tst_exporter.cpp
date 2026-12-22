#include "exporter.h"

#include <QSignalSpy>
#include <QTest>

using namespace Qt::StringLiterals;

class TestExporter : public QObject
{
    Q_OBJECT

private slots:
    void tellsWhereTheFileWent()
    {
        Exporter exporter;
        QSignalSpy changed(&exporter, &Exporter::statusChanged);
        exporter.setResult({elea::bridge::ErrorKind::None, rust::String(), rust::String("/tmp/export/IMG_0001 (2).HEIC")});
        QCOMPARE(exporter.status(), Exporter::Status::Done);
        QCOMPARE(exporter.fileName(), u"IMG_0001 (2).HEIC"_s);
        QCOMPARE(exporter.folder(), QUrl::fromLocalFile(u"/tmp/export"_s));
        QCOMPARE(changed.count(), 1);
    }

    void reportsWhyItFailed()
    {
        Exporter exporter;
        exporter.setResult({elea::bridge::ErrorKind::Offline, rust::String("connection refused"), rust::String()});
        QCOMPARE(exporter.status(), Exporter::Status::Failed);
        QCOMPARE(exporter.problem(), PhotoLibrary::Problem::Offline);
        QVERIFY(exporter.fileName().isEmpty());
        QVERIFY(exporter.folder().isEmpty());
    }

    void needsALibraryAndALocalFolder()
    {
        Exporter exporter;
        exporter.exportOriginal(1, QUrl::fromLocalFile(u"/tmp"_s));
        QCOMPARE(exporter.status(), Exporter::Status::Failed);
        exporter.exportOriginal(1, QUrl(u"https://example.com/"_s));
        QCOMPARE(exporter.status(), Exporter::Status::Failed);
    }
};

QTEST_GUILESS_MAIN(TestExporter)
#include "tst_exporter.moc"
