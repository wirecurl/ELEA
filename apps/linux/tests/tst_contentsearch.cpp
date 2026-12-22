#include "contentsearch.h"

#include <QSignalSpy>
#include <QTest>

using namespace Qt::StringLiterals;

class TestContentSearch : public QObject
{
    Q_OBJECT

private slots:
    void reportsResults()
    {
        ContentSearch search;
        QSignalSpy found(&search, &ContentSearch::found);
        search.setResult({elea::bridge::ErrorKind::None, rust::String()});
        QCOMPARE(search.status(), ContentSearch::Status::Ready);
        QCOMPARE(search.problem(), PhotoLibrary::Problem::None);
        QCOMPARE(found.count(), 1);
    }

    void reportsWhyItFailed()
    {
        ContentSearch search;
        QSignalSpy found(&search, &ContentSearch::found);
        search.setResult({elea::bridge::ErrorKind::Offline, rust::String("connection refused")});
        QCOMPARE(search.status(), ContentSearch::Status::Failed);
        QCOMPARE(search.problem(), PhotoLibrary::Problem::Offline);
        QCOMPARE(found.count(), 0);
    }

    void withoutALibraryNothingIsSearched()
    {
        ContentSearch search;
        QSignalSpy queryChanged(&search, &ContentSearch::queryChanged);
        search.setQuery(u"beach"_s);
        QCOMPARE(queryChanged.count(), 1);
        QCOMPARE(search.status(), ContentSearch::Status::None);
    }

    void asksInTheLanguageOfTheInterface()
    {
        QLocale::setDefault(QLocale(QLocale::German, QLocale::Switzerland));
        QCOMPARE(ContentSearch::language(), u"de"_s);
        QLocale::setDefault(QLocale::c());
        QCOMPARE(ContentSearch::language(), u"en"_s);
    }
};

QTEST_GUILESS_MAIN(TestContentSearch)
#include "tst_contentsearch.moc"
