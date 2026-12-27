#include "contentsearch.h"

#include <QSignalSpy>
#include <QTest>

using namespace Qt::StringLiterals;

namespace {

using elea::bridge::ErrorKind;
using elea::bridge::FoundIn;
using elea::bridge::FoundPart;
using elea::bridge::FoundRow;
using elea::bridge::PictureSearch;
using elea::bridge::SearchResult;

SearchResult answer(ErrorKind error, PictureSearch pictures = PictureSearch::Searched)
{
    return {error, rust::String(error == ErrorKind::None ? "" : "connection refused"), {}, pictures};
}

FoundRow row(FoundIn source, std::initializer_list<FoundPart> parts)
{
    FoundRow row{source, {}};
    for (const FoundPart &part : parts)
        row.parts.push_back(part);
    return row;
}

QString written(const QList<FoundPiece> &pieces)
{
    QString text;
    for (const FoundPiece &piece : pieces)
        text += piece.found ? u"[%1]"_s.arg(piece.text) : piece.text;
    return text;
}

} // namespace

class TestContentSearch : public QObject
{
    Q_OBJECT

private slots:
    void reportsResults()
    {
        ContentSearch search;
        QSignalSpy found(&search, &ContentSearch::found);
        search.setResult(answer(ErrorKind::None));
        QCOMPARE(search.status(), ContentSearch::Status::Ready);
        QCOMPARE(search.problem(), PhotoLibrary::Problem::None);
        QCOMPARE(found.count(), 1);
    }

    void reportsWhyItFailed()
    {
        ContentSearch search;
        QSignalSpy found(&search, &ContentSearch::found);
        search.setResult(answer(ErrorKind::Offline));
        QCOMPARE(search.status(), ContentSearch::Status::Failed);
        QCOMPARE(search.problem(), PhotoLibrary::Problem::Offline);
        QCOMPARE(found.count(), 0);
    }

    void tellsByWhichTextAPhotoWasFound()
    {
        ContentSearch search;
        QVERIFY(!search.hasNotes());
        SearchResult result = answer(ErrorKind::None);
        elea::bridge::FoundText text{7, {}};
        text.rows.push_back(row(FoundIn::Photo, {{"open on ", false}, {"Monday", true}, {" only", false}}));
        text.rows.push_back(row(FoundIn::FileName, {{"monday", true}, {".jpg", false}}));
        result.texts.push_back(text);
        search.setResult(result);
        QVERIFY(search.hasNotes());
        QCOMPARE(written(search.noteOf(7)), u"Text: open on [Monday] only  ·  File: [monday].jpg"_s);
        QVERIFY2(search.noteOf(8).isEmpty(), "found by what it shows");

        search.setResult(answer(ErrorKind::None));
        QVERIFY(!search.hasNotes());
    }

    void namesEverySource()
    {
        ContentSearch search;
        SearchResult result = answer(ErrorKind::None);
        elea::bridge::FoundText text{1, {}};
        text.rows.push_back(row(FoundIn::Caption, {{"a", true}}));
        text.rows.push_back(row(FoundIn::Camera, {{"b", true}}));
        text.rows.push_back(row(FoundIn::Keyword, {{"c", true}}));
        result.texts.push_back(text);
        search.setResult(result);
        QCOMPARE(written(search.noteOf(1)), u"Caption: [a]  ·  Camera: [b]  ·  Keyword: [c]"_s);
    }

    void saysWhyOnlyTextsWereSearched()
    {
        ContentSearch search;
        search.setResult(answer(ErrorKind::None, PictureSearch::Disabled));
        QCOMPARE(search.pictures(), ContentSearch::Pictures::Disabled);
        search.setResult(answer(ErrorKind::None, PictureSearch::NotReady));
        QCOMPARE(search.pictures(), ContentSearch::Pictures::NotReady);
        search.setResult(answer(ErrorKind::None, PictureSearch::Unavailable));
        QCOMPARE(search.pictures(), ContentSearch::Pictures::Unavailable);
        // Another query has another answer.
        search.setQuery(u"beach"_s);
        QCOMPARE(search.pictures(), ContentSearch::Pictures::Searched);
    }

    void withoutALibraryNothingIsSearched()
    {
        ContentSearch search;
        QSignalSpy queryChanged(&search, &ContentSearch::queryChanged);
        search.setQuery(u"beach"_s);
        QCOMPARE(queryChanged.count(), 1);
        QCOMPARE(search.status(), ContentSearch::Status::None);
    }

    void tellsWhatItLooksForAndWhere()
    {
        ContentSearch search;
        search.setQuery(ContentSearch::id(u"100 %1 beach"_s, {}));
        QCOMPARE(search.query(), u"100 %1 beach"_s);
        QCOMPARE(search.text(), u"100 %1 beach"_s);
        QCOMPARE(search.within(), QString());

        const QString query = ContentSearch::id(u"beach"_s, u"selfies"_s);
        QVERIFY2(query != ContentSearch::id(u"beach"_s, u"videos"_s), "each has its own results");
        search.setQuery(query);
        QCOMPARE(search.text(), u"beach"_s);
        QCOMPARE(search.within(), u"Selfies"_s);
        QCOMPARE(ContentSearch::id(u"beach"_s, u"pets"_s), u"beach"_s);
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
